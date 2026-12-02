//! A paragraph read with its changes accepted, with its fields and bookmarks.

use super::*;

/// The bookmarks of a nested accepted view, at `offset` in the outer one.
pub(super) fn shifted_bookmarks(
    bookmarks: Vec<(usize, String)>,
    offset: usize,
) -> impl Iterator<Item = (usize, String)> {
    bookmarks
        .into_iter()
        .map(move |(at, name)| (offset + at, name))
}

/// The first start of each bookmark name. The paragraph's markers also list
/// those of its content controls and tracked insertions, at the owner's
/// place: the owner, read before them, gives the start its exact place.
fn first_of_each_name(starts: Vec<(usize, String)>) -> Vec<(usize, String)> {
    let mut seen = HashSet::new();
    starts
        .into_iter()
        .filter(|(_, name)| seen.insert(name.clone()))
        .collect()
}

/// One thing at a run boundary of the accepted view, in document order.
enum ViewStep<'a> {
    Owner(BoundaryOwner),
    Equation(usize, &'a OfficeMath),
    BookmarkStart(&'a str),
}

/// The equations of a nested accepted view, at `offset` in the outer one.
pub(super) fn shifted_equations(
    view: &CT_P,
    offset: usize,
) -> impl Iterator<Item = (usize, usize, OfficeMath)> + '_ {
    view.equations
        .iter()
        .map(move |(at, slot, equation)| (offset + at, *slot, equation.clone()))
}

/// The scope a smart tag or inline custom XML element is read in when its
/// own ancestors are not at hand: `w`, and `m` for the equations it holds,
/// which Word declares on the document root.
fn wrapper_scope() -> [String; 2] {
    [
        "w".to_owned(),
        crate::numbering::namespace_binding("m", crate::namespace::M_NS),
    ]
}

#[allow(non_snake_case)]
impl CT_P {
    /// Return the accepted view as a paragraph of plain runs, for the
    /// exporters: the runs whose text [`Self::accepted_text`] reads, in
    /// document order. Those of content controls, tracked insertions and
    /// moves in, smart tags, inline custom XML elements and simple fields
    /// are included, deleted and moved-away runs are left out, and the
    /// hyperlink spans cover the same runs as in the source, and the
    /// equations of the paragraph, of its insertions and of its inline
    /// controls stay at their run boundary. Content
    /// controls, revisions, wrappers and markers are not kept. Borrowed when
    /// the paragraph holds none of them, since its runs are then the view.
    #[doc(hidden)]
    pub fn accepted_view(&self) -> Cow<'_, CT_P> {
        self.accepted_view_projection(false).paragraph
    }

    /// Read accepted content while retaining physical simple-field boundaries.
    /// Markdown uses these boundaries to keep independent formatting spans.
    #[doc(hidden)]
    pub fn accepted_view_with_field_owners(&self) -> (Cow<'_, CT_P>, Vec<usize>) {
        let view = self.accepted_view_projection(true);
        (view.paragraph, view.field_boundaries)
    }

    /// [`Self::accepted_view`] (or, with `preserve_field_owners`,
    /// [`Self::accepted_view_with_field_owners`]) with the bookmarks that
    /// start in it, each at its run boundary in the view: those of the
    /// paragraph, its content controls, tracked insertions, smart tags,
    /// custom XML elements and simple fields. The exports write their
    /// anchors there.
    #[doc(hidden)]
    pub fn accepted_view_with_bookmarks(&self, preserve_field_owners: bool) -> AcceptedView<'_> {
        self.accepted_view_projection(preserve_field_owners)
    }

    pub(super) fn accepted_view_projection(&self, preserve_field_owners: bool) -> AcceptedView<'_> {
        if self.content_controls.is_empty()
            && self.revisions.is_empty()
            && !self.extra_xml.iter().any(|(_, raw)| is_run_wrapper(raw))
            && !self
                .runs
                .iter()
                .any(|run| simple_field_source(run).is_some())
        {
            // The runs are the view, so a marker's run is its boundary.
            let bookmark_starts = self
                .bookmark_markers
                .iter()
                .filter(|marker| marker.is_start())
                .filter_map(|marker| Some((marker.run_index(), marker.name()?.to_owned())))
                .collect();
            return AcceptedView {
                paragraph: Cow::Borrowed(self),
                field_boundaries: Vec::new(),
                bookmark_starts,
            };
        }
        let mut runs = Vec::new();
        let mut inline_boundaries = Vec::new();
        // The index into `self.hyperlinks` of the hyperlink each run is in.
        let mut links = Vec::new();
        // Equations stay at their place among the projected runs.
        let mut equations = Vec::new();
        let mut bookmark_starts = Vec::new();
        for boundary in 0..=self.runs.len() {
            // An equation or a bookmark marker is the raw child of its slot,
            // after the owners that go before that child.
            let mut steps = ordered_boundary_owners(self, boundary)
                .into_iter()
                .map(|(order, owner)| {
                    let rank = usize::from(!matches!(owner, BoundaryOwner::ContentControl(_)));
                    ((order, rank), ViewStep::Owner(owner))
                })
                .chain(
                    self.equations
                        .iter()
                        .filter(|(at, _, _)| *at == boundary)
                        .map(|(_, slot, equation)| {
                            (
                                (AcceptedOwnerOrder::Raw(*slot), 2),
                                ViewStep::Equation(*slot, equation),
                            )
                        }),
                )
                .chain(
                    self.bookmark_markers
                        .iter()
                        .filter(|marker| marker.run_index() == boundary && marker.is_start())
                        .filter_map(|marker| {
                            Some((
                                (AcceptedOwnerOrder::Raw(marker.raw_before()), 1),
                                ViewStep::BookmarkStart(marker.name()?),
                            ))
                        }),
                )
                .collect::<Vec<_>>();
            steps.sort_by_key(|(order, _)| *order);
            for (_, step) in steps {
                let owner = match step {
                    ViewStep::Equation(slot, equation) => {
                        equations.push((runs.len(), slot, equation.clone()));
                        continue;
                    }
                    ViewStep::BookmarkStart(name) => {
                        bookmark_starts.push((runs.len(), name.to_owned()));
                        continue;
                    }
                    ViewStep::Owner(owner) => owner,
                };
                match owner {
                    BoundaryOwner::ContentControl(index) => {
                        let offset = runs.len();
                        let mut boundaries = Vec::new();
                        append_accepted_inline_control(
                            &self.content_controls[index].3,
                            &mut runs,
                            if preserve_field_owners {
                                &mut inline_boundaries
                            } else {
                                &mut boundaries
                            },
                            &mut equations,
                            &mut bookmark_starts,
                        );
                        links.extend(std::iter::repeat_n(None, runs.len() - offset));
                    }
                    BoundaryOwner::Revision(index) => {
                        let (_, slot, revision) = &self.revisions[index];
                        let offset = runs.len();
                        // The runs and equations of an insertion's own accepted
                        // view, wrappers and simple fields read as everywhere.
                        if let Some(content) = accepted_revision_content(revision) {
                            if preserve_field_owners {
                                equations.extend(append_accepted_inline_paragraph(
                                    content,
                                    &mut runs,
                                    &mut inline_boundaries,
                                    &mut bookmark_starts,
                                ));
                            } else {
                                let projection = content.accepted_view_projection(false);
                                bookmark_starts
                                    .extend(shifted_bookmarks(projection.bookmark_starts, offset));
                                let view = projection.paragraph.into_owned();
                                equations.extend(shifted_equations(&view, offset));
                                runs.extend(view.runs);
                            }
                        }
                        links.extend(std::iter::repeat_n(
                            hyperlink_revision_index(*slot),
                            runs.len() - offset,
                        ));
                    }
                    BoundaryOwner::Wrapper(index) => {
                        if let Some(content) =
                            run_wrapper_paragraph(&self.extra_xml[index].1, &wrapper_scope())
                        {
                            let projection =
                                content.accepted_view_projection(preserve_field_owners);
                            let offset = runs.len();
                            bookmark_starts
                                .extend(shifted_bookmarks(projection.bookmark_starts, offset));
                            let boundaries = projection.field_boundaries;
                            let view = projection.paragraph.into_owned();
                            if preserve_field_owners && !view.runs.is_empty() {
                                inline_boundaries.push(offset);
                                inline_boundaries
                                    .extend(boundaries.into_iter().map(|at| offset + at));
                                inline_boundaries.push(offset + view.runs.len());
                            }
                            links.extend(std::iter::repeat_n(None, view.runs.len()));
                            equations.extend(shifted_equations(&view, offset));
                            runs.extend(view.runs);
                        }
                    }
                }
            }
            if let Some(run) = self.runs.get(boundary) {
                let link = self.hyperlinks.iter().position(|hyperlink| {
                    hyperlink.run_start <= boundary && boundary < hyperlink.run_end
                });
                // A simple field reads as the runs of its result, as in
                // `Self::accepted_text`, so a revision inside it is resolved.
                let field = simple_field_source(run)
                    .and_then(|(raw, prefixes)| run_wrapper_paragraph(raw, prefixes));
                match field {
                    Some(content) => {
                        let projection = content.accepted_view_projection(preserve_field_owners);
                        let offset = runs.len();
                        bookmark_starts
                            .extend(shifted_bookmarks(projection.bookmark_starts, offset));
                        let boundaries = projection.field_boundaries;
                        let view = projection.paragraph.into_owned();
                        if preserve_field_owners && !view.runs.is_empty() {
                            inline_boundaries.push(offset);
                            inline_boundaries.extend(boundaries.into_iter().map(|at| offset + at));
                            inline_boundaries.push(offset + view.runs.len());
                        }
                        links.extend(std::iter::repeat_n(link, view.runs.len()));
                        equations.extend(shifted_equations(&view, offset));
                        runs.extend(view.runs);
                    }
                    None => {
                        runs.push(run.clone());
                        links.push(link);
                    }
                }
            }
        }
        let mut hyperlinks = Vec::new();
        let mut start = 0;
        while start < runs.len() {
            let mut end = start + 1;
            while end < runs.len() && links[end] == links[start] {
                end += 1;
            }
            if let Some(link) = links[start] {
                hyperlinks.push(HyperlinkSpan {
                    run_start: start,
                    run_end: end,
                    ..self.hyperlinks[link].clone()
                });
            }
            start = end;
        }
        AcceptedView {
            paragraph: Cow::Owned(CT_P {
                properties: self.properties.clone(),
                runs,
                hyperlinks,
                equations,
                ..CT_P::new()
            }),
            field_boundaries: inline_boundaries,
            bookmark_starts: first_of_each_name(bookmark_starts),
        }
    }

    /// Return the content of a preserved smart tag or inline custom XML
    /// element, which [`Self::accepted_view`] reads in place. None for any
    /// other raw paragraph child.
    #[doc(hidden)]
    pub fn raw_run_wrapper_content(raw: &[u8]) -> Option<CT_P> {
        if !is_run_wrapper(raw) {
            return None;
        }
        run_wrapper_paragraph(raw, &wrapper_scope())
    }

    /// Current accepted/tracked indexes for the retained physical marker occurrences.
    /// Original source slots and malformed marker evidence are unchanged.
    #[doc(hidden)]
    pub fn current_bookmark_projection(&self) -> Vec<BookmarkMarker> {
        if self.bookmark_markers.is_empty() {
            return Vec::new();
        }
        current_paragraph_bookmark_projection(self).markers
    }

    /// Return accepted-view runs in the same order as bookmark projections.
    #[doc(hidden)]
    pub fn accepted_bookmark_runs(&self) -> Vec<&CT_R> {
        accepted_paragraph_runs(self)
    }

    /// Return recursive addresses for every accepted-view run.
    #[doc(hidden)]
    pub fn accepted_run_paths(&self) -> Vec<AcceptedRunPath> {
        accepted_paragraph_run_paths(self)
    }
}
