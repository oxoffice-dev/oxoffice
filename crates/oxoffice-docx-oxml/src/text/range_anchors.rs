//! Anchoring bookmarks, comments and other ranges on accepted runs.

use super::*;

/// A run with nothing but the reference to comment `id`.
pub(super) fn comment_reference_run(id: i32) -> CT_R {
    CT_R {
        properties: None,
        content: vec![RunContent::CommentReference { id, raw_before: 0 }],
        extra_xml: Vec::new(),
        extra_xml_positions: Vec::new(),
        alt_drawings: Vec::new(),
    }
}

#[allow(non_snake_case)]
impl CT_P {
    /// Insert a canonical bookmark start marker at a direct-run boundary.
    pub fn insert_bookmark_start(&mut self, run_index: usize, id: i32, name: &str) -> bool {
        let mut value = itoa::Buffer::new();
        self.insert_bookmark_marker(run_index, true, &[("id", value.format(id)), ("name", name)])
    }

    /// Insert a canonical bookmark end marker at a direct-run boundary.
    pub fn insert_bookmark_end(&mut self, run_index: usize, id: i32) -> bool {
        let mut value = itoa::Buffer::new();
        self.insert_bookmark_marker(run_index, false, &[("id", value.format(id))])
    }

    /// Insert a bookmark start or end marker at a direct-run boundary, with
    /// the given attributes in the WordprocessingML namespace, by local name
    /// and in order, such as `id`, `name`, `colFirst` or
    /// `displacedByCustomXml`.
    pub fn insert_bookmark_marker<N: AsRef<str>, V: AsRef<str>>(
        &mut self,
        run_index: usize,
        start: bool,
        attributes: &[(N, V)],
    ) -> bool {
        if run_index > self.runs.len() {
            return false;
        }
        let mut element = BytesStart::new(if start {
            "w:bookmarkStart"
        } else {
            "w:bookmarkEnd"
        });
        for (name, value) in attributes {
            element.push_attribute((format!("w:{}", name.as_ref()).as_str(), value.as_ref()));
        }
        let mut raw = Vec::new();
        if Writer::new(&mut raw)
            .write_event(Event::Empty(element))
            .is_err()
        {
            return false;
        }
        self.extra_xml.push((run_index, raw));
        let projected = self.refresh_bookmark_projection();
        if !projected {
            self.extra_xml.pop();
        }
        projected
    }

    /// Write range markers at accepted-view run boundaries, the run index
    /// space of [`Self::accepted_run_paths`].
    ///
    /// The markers go inside `w:sdtContent` when the range starts or ends
    /// between two runs of an inline content control, and around the whole
    /// control when the range covers it. A missing side means the range
    /// continues into another paragraph, so that side must not fall inside a
    /// control. An edge between two runs of a tracked insertion or move
    /// destination goes inside its wrapper. A comment reference run follows
    /// the comment end marker, or the wrapper when only the end is inside
    /// one. A range that cannot be written exactly is refused and the
    /// paragraph is unchanged.
    #[doc(hidden)]
    pub fn anchor_accepted_range(
        &mut self,
        start: Option<usize>,
        end: Option<usize>,
        anchor: RangeAnchor<'_>,
    ) -> std::result::Result<(), RangeAnchorError> {
        self.anchor_range_with_reference(start, end, anchor, true)
    }

    /// [`Self::anchor_accepted_range`], with or without the comment reference
    /// run after the end marker.
    fn anchor_range_with_reference(
        &mut self,
        start: Option<usize>,
        end: Option<usize>,
        anchor: RangeAnchor<'_>,
        reference: bool,
    ) -> std::result::Result<(), RangeAnchorError> {
        if let Some(anchored) = self.anchor_inside_revisions(start, end, anchor, reference) {
            return anchored;
        }
        let (start_site, end_site) = self.accepted_range_sites(start, end)?;
        let mut paragraph = self.clone();
        // The end goes first. A start site never follows it, so the end and
        // its reference run leave the start site where it was.
        if let Some(site) = end_site {
            paragraph.insert_range_marker(site, anchor, false, reference)?;
        }
        if let Some(site) = start_site {
            paragraph.insert_range_marker(site, anchor, true, reference)?;
        }
        if !paragraph.refresh_bookmark_projection() {
            return Err(RangeAnchorError::Write);
        }
        *self = paragraph;
        Ok(())
    }

    /// Write range markers when an edge falls between two runs of one tracked
    /// insertion or move destination, as Word does: inside the wrapper, which
    /// keeps its identifier, author and date, with a comment reference run
    /// after the end marker. Each edge is placed on its own, so a range may
    /// start inside one insertion and end outside it. When only the end is
    /// inside, the reference run follows the wrapper instead: rejecting the
    /// insertion then keeps the comment mark of a range that survives.
    /// `None` when no edge falls inside a revision.
    fn anchor_inside_revisions(
        &mut self,
        start: Option<usize>,
        end: Option<usize>,
        anchor: RangeAnchor<'_>,
        reference: bool,
    ) -> Option<std::result::Result<(), RangeAnchorError>> {
        let paths = self.accepted_run_paths();
        let run_count = paths.len();
        // The revision holding the runs on both sides of a boundary, and the
        // boundary among the accepted runs of that revision.
        let inside = |boundary: usize| {
            let left = paths.get(boundary.checked_sub(1)?)?.segments()[0];
            let right = paths.get(boundary)?.segments()[0];
            match (left, right) {
                (AcceptedRunPathSegment::Revision(a), AcceptedRunPathSegment::Revision(b))
                    if a == b =>
                {
                    let first = paths.iter().position(|path| path.segments()[0] == left)?;
                    Some((a, first))
                }
                _ => None,
            }
        };
        let (start_inside, end_inside) = (start.and_then(inside), end.and_then(inside));
        if start_inside.is_none() && end_inside.is_none() {
            return None;
        }
        Some(
            (|| {
                for boundary in [start, end].into_iter().flatten() {
                    if boundary > run_count {
                        return Err(RangeAnchorError::OutOfRange {
                            boundary,
                            run_count,
                        });
                    }
                }
                if let (Some(start), Some(end)) = (start, end)
                    && start > end
                {
                    return Err(RangeAnchorError::Reversed { start, end });
                }
                let mut paragraph = self.clone();
                // The edge outside the insertion is placed alone, as if the
                // range continued into another paragraph; within this one, a
                // control it falls in is crossed by the range.
                let crossing = |error| match (error, start, end) {
                    (RangeAnchorError::InsideControl { .. }, Some(start), Some(end)) => {
                        RangeAnchorError::CrossesControl { start, end }
                    }
                    (error, _, _) => error,
                };
                match (start, end, start_inside, end_inside) {
                    (Some(start), Some(end), Some((revision, first)), Some((other, _)))
                        if revision == other =>
                    {
                        paragraph.anchor_in_revision(
                            revision,
                            first,
                            Some(start - first),
                            Some(end - first),
                            anchor,
                            reference,
                        )?;
                    }
                    _ => {
                        // The end goes first: its reference run comes after the
                        // start, which keeps its boundary.
                        if let Some(end) = end {
                            match end_inside {
                                Some((revision, first)) => {
                                    // Just after the wrapper, which the paths of
                                    // this unchanged paragraph give. A wrapper in
                                    // a hyperlink with runs of its own may have
                                    // no such place: the mark then stays inside.
                                    let after = match anchor {
                                        RangeAnchor::Comment(id) if reference => {
                                            match self.marker_site(&paths, &[], end, false) {
                                                Ok(MarkerSite::Paragraph {
                                                    boundary,
                                                    position,
                                                }) => Some((id, boundary, position)),
                                                _ => None,
                                            }
                                        }
                                        _ => None,
                                    };
                                    paragraph.anchor_in_revision(
                                        revision,
                                        first,
                                        None,
                                        Some(end - first),
                                        anchor,
                                        reference && after.is_none(),
                                    )?;
                                    if let Some((id, boundary, position)) = after
                                        && !paragraph.insert_run_after_boundary_items(
                                            boundary,
                                            position,
                                            comment_reference_run(id),
                                        )
                                    {
                                        return Err(RangeAnchorError::Write);
                                    }
                                }
                                None => paragraph
                                    .anchor_range_with_reference(None, Some(end), anchor, reference)
                                    .map_err(crossing)?,
                            }
                        }
                        if let Some(start) = start {
                            match start_inside {
                                Some((revision, first)) => paragraph.anchor_in_revision(
                                    revision,
                                    first,
                                    Some(start - first),
                                    None,
                                    anchor,
                                    reference,
                                )?,
                                None => paragraph
                                    .anchor_range_with_reference(
                                        Some(start),
                                        None,
                                        anchor,
                                        reference,
                                    )
                                    .map_err(crossing)?,
                            }
                        }
                    }
                }
                if !paragraph.refresh_bookmark_projection() {
                    return Err(RangeAnchorError::Write);
                }
                Ok(paragraph)
            })()
            .map(|paragraph| *self = paragraph),
        )
    }

    /// Anchor a range among the accepted runs of revision `revision`, whose
    /// first run is accepted run `first` of this paragraph.
    fn anchor_in_revision(
        &mut self,
        revision: usize,
        first: usize,
        start: Option<usize>,
        end: Option<usize>,
        anchor: RangeAnchor<'_>,
        reference: bool,
    ) -> std::result::Result<(), RangeAnchorError> {
        let (_, _, wrapper) = self
            .revisions
            .get_mut(revision)
            .ok_or(RangeAnchorError::Write)?;
        // A wrapper whose content cannot be written back keeps the refusal.
        let refused = RangeAnchorError::InsideRevision {
            boundary: start.or(end).unwrap_or_default() + first,
        };
        let mut anchored = Ok(());
        let edited = wrapper
            .edit_accepted_paragraph(|paragraph| {
                anchored = paragraph.anchor_range_with_reference(start, end, anchor, reference);
                Ok(anchored.is_ok())
            })
            .map_err(|_| refused)?;
        // Report the boundaries of this paragraph, not of the revision.
        anchored.map_err(|error| match error {
            RangeAnchorError::OutOfRange {
                boundary,
                run_count,
            } => RangeAnchorError::OutOfRange {
                boundary: boundary + first,
                run_count: run_count + first,
            },
            RangeAnchorError::Reversed { start, end } => RangeAnchorError::Reversed {
                start: start + first,
                end: end + first,
            },
            RangeAnchorError::CrossesControl { start, end } => RangeAnchorError::CrossesControl {
                start: start + first,
                end: end + first,
            },
            RangeAnchorError::InsideControl { boundary } => RangeAnchorError::InsideControl {
                boundary: boundary + first,
            },
            RangeAnchorError::InsideRevision { boundary } => RangeAnchorError::InsideRevision {
                boundary: boundary + first,
            },
            RangeAnchorError::HyperlinkRevision { boundary } => {
                RangeAnchorError::HyperlinkRevision {
                    boundary: boundary + first,
                }
            }
            RangeAnchorError::Write => RangeAnchorError::Write,
        })?;
        if !edited {
            return Err(refused);
        }
        Ok(())
    }

    /// Give the reference run of comment `id` that
    /// [`Self::anchor_accepted_range`] wrote, a run with nothing but the
    /// reference, the character style `style_id`, as Word styles a comment
    /// mark. Returns whether such a run was found.
    #[doc(hidden)]
    pub fn style_comment_reference_run(&mut self, id: i32, style_id: &str) -> bool {
        // A run inside a tracked insertion is written back through its
        // wrapper, or the style would not reach the saved XML.
        for (_, _, revision) in &mut self.revisions {
            let mut styled = false;
            let edited = revision.edit_accepted_paragraph(|paragraph| {
                styled = paragraph.style_comment_reference_run(id, style_id);
                Ok(styled)
            });
            if styled {
                return edited.is_ok_and(|edited| edited);
            }
        }
        for path in self.accepted_run_paths() {
            let Some(run) = self.accepted_run_segments_mut(path.segments()) else {
                continue;
            };
            if run.properties.is_none()
                && run.extra_xml.is_empty()
                && matches!(
                    run.content.as_slice(),
                    [RunContent::CommentReference { id: found, .. }] if *found == id
                )
            {
                run.properties = Some(Box::new(CT_RPr {
                    style_id: Some(style_id.to_owned()),
                    ..Default::default()
                }));
                return true;
            }
        }
        false
    }

    /// Put the paragraph-level start marker of comment `id` just after the
    /// paragraph-level start marker of comment `after`, among the children
    /// at that marker's direct run boundary, as a reply's start follows its
    /// parent's. Returns whether both markers are direct children of this
    /// paragraph; the paragraph is unchanged otherwise.
    #[doc(hidden)]
    pub fn place_comment_start_after(&mut self, id: i32, after: i32) -> bool {
        let start_of = |paragraph: &Self, wanted: i32| {
            let mut found = paragraph
                .comment_ranges
                .iter()
                .enumerate()
                .filter(|(_, marker)| {
                    matches!(marker, CommentRangeMarker::Start { id, .. } if *id == wanted)
                })
                .map(|(index, _)| index);
            match (found.next(), found.next()) {
                (Some(index), None) => Some(index),
                _ => None,
            }
        };
        let (Some(moved), Some(parent)) = (start_of(self, id), start_of(self, after)) else {
            return false;
        };
        let (from, to) = (
            self.comment_ranges[moved].run_index(),
            self.comment_ranges[parent].run_index(),
        );
        let mut paragraph = self.clone();
        let mut source = paragraph.boundary_items(from);
        source.retain(|item| *item != BoundaryItem::Marker(moved));
        let mut target = if from == to {
            source.clone()
        } else {
            paragraph.boundary_items(to)
        };
        let Some(position) = target
            .iter()
            .position(|item| *item == BoundaryItem::Marker(parent))
        else {
            return false;
        };
        target.insert(position + 1, BoundaryItem::Marker(moved));
        if from == to {
            paragraph.place_boundary_items(&[(to, target)]);
        } else {
            paragraph.place_boundary_items(&[(from, source), (to, target)]);
        }
        if !paragraph.refresh_bookmark_projection() {
            return false;
        }
        *self = paragraph;
        true
    }

    /// Insert one run at a checked accepted-view boundary atomically.
    #[doc(hidden)]
    pub fn insert_accepted_run(
        &mut self,
        boundary: usize,
        run: CT_R,
    ) -> std::result::Result<(), RangeAnchorError> {
        let (site, _) = self.accepted_range_sites(Some(boundary), Some(boundary))?;
        let mut paragraph = self.clone();
        let inserted = match site.ok_or(RangeAnchorError::Write)? {
            MarkerSite::Control { controls, index } => paragraph
                .control_at_mut(&controls)
                .is_some_and(|control| control.insert_content(index, vec![SdtContent::Run(run)])),
            MarkerSite::Paragraph { boundary, position } => {
                paragraph.insert_run_after_boundary_items(boundary, position, run)
            }
        };
        if !inserted || !paragraph.refresh_bookmark_projection() {
            return Err(RangeAnchorError::Write);
        }
        *self = paragraph;
        Ok(())
    }
}
