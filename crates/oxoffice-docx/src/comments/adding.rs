//! New comments on runs, on text and in any story.

use super::*;

impl Document {
    /// The number of paragraphs of comment `id`, `None` when there is no
    /// such comment. The binding asks it before an edit that adds a
    /// paragraph to an empty comment.
    #[doc(hidden)]
    pub fn comment_paragraph_count(&self, id: i32) -> Option<usize> {
        self.comments
            .as_ref()?
            .comments
            .iter()
            .find(|comment| comment.id == id)
            .map(|comment| comment.paragraphs.len())
    }

    /// Add a comment over a half-open range of body paragraph runs.
    ///
    /// Run indexes count the runs that `Paragraph::runs` lists, and the
    /// range markers are placed as [`Self::add_bookmark`] places its markers.
    /// The reference run follows the end marker. A range that cannot be
    /// anchored exactly is an error and leaves the document unchanged. Each
    /// line of `text` becomes one paragraph of the comment, dated now as
    /// [`CommentDate::Now`] dates it.
    pub fn add_comment(
        &mut self,
        range: RunRange,
        author: &str,
        initials: Option<&str>,
        text: &str,
    ) -> Result<i32> {
        self.add_comment_with_date(range, author, initials, text, CommentDate::Now)
    }

    /// Add a comment over a half-open range of body paragraph runs, dated as
    /// `date` says: now, at an RFC 3339 timestamp, or not at all. Each line
    /// of `text` becomes one paragraph of the comment.
    pub fn add_comment_with_date(
        &mut self,
        range: RunRange,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: CommentDate<'_>,
    ) -> Result<i32> {
        reject_non_xml_comment(author, initials, text)?;
        let date = date.resolve()?;
        let date = date.as_deref();
        // The paragraphs of the range, when they are in the body: the
        // comment is anchored on them in place; else the staged route
        // answers the refusal.
        let slots = range.start.body_index..range.end.body_index.saturating_add(1);
        if slots.is_empty() || slots.end > self.document.body.content.len() {
            return self.add_comment_with_date_staged(range, author, initials, text, date);
        }
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let savable_before = self.body_known_savable();
        let result = self.edit_in_place(
            // The flush of pending typed notes and comments writes their
            // parts; the first comment adds its parts, relationships and
            // overrides.
            &[
                crate::EditUnit::BodyBlocks {
                    slot: slots.start,
                    count: slots.len(),
                },
                crate::EditUnit::Comments,
                crate::EditUnit::Footnotes,
                crate::EditUnit::Styles,
                crate::EditUnit::Parts,
            ],
            |document| {
                let id = document.add_comment_staged(range, author, initials, text, date)?;
                document.flush_dirty_related_story_models()?;
                Ok(id)
            },
        );
        // The paragraphs took typed marks: a later edit need not check the
        // whole main part again.
        if result.is_ok() {
            self.keep_body_savable_after_typed_edits(slots.clone(), savable_before);
        }
        #[cfg(debug_assertions)]
        self.assert_in_place_matches_staged_declarations_aside(before, &result, |staged| {
            staged.add_comment_with_date_staged(range, author, initials, text, date)
        });
        result
    }

    /// The staged route of [`Self::add_comment_with_date`], its debug oracle.
    fn add_comment_with_date_staged(
        &mut self,
        range: RunRange,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: Option<&str>,
    ) -> Result<i32> {
        let mut candidate = self.clone_for_staging();
        let id = candidate.add_comment_staged(range, author, initials, text, date)?;
        candidate.flush_dirty_related_story_models()?;
        self.commit_staged_mutation(candidate);
        Ok(id)
    }

    /// Add a dated comment over a checked body, table-cell, header, footer, or note run range.
    ///
    /// A body location can also name a paragraph inside a block content
    /// control with the two-segment path that
    /// [`Document::paragraph_story_location`] returns. Run indexes count the
    /// runs that `Paragraph::runs` lists, as in [`Document::add_comment`].
    /// Each line of `text` becomes one paragraph of the comment, dated as
    /// `date` says.
    pub fn add_story_comment_with_date(
        &mut self,
        range: StoryRunRange,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: CommentDate<'_>,
    ) -> Result<i32> {
        let date = date.resolve()?;
        let date = date.as_deref();
        let mut candidate = self.clone_for_staging();
        let id = candidate.add_story_comment_staged(range, author, initials, text, date)?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        reopened.story_ranges()?;
        self.commit_staged_mutation(reopened);
        Ok(id)
    }

    /// Add a comment over a checked body, table-cell, header, footer, or note run range, as
    /// [`Self::add_story_comment_with_date`] does, dated now.
    pub fn add_story_comment(
        &mut self,
        range: StoryRunRange,
        author: &str,
        initials: Option<&str>,
        text: &str,
    ) -> Result<i32> {
        self.add_story_comment_with_date(range, author, initials, text, CommentDate::Now)
    }

    fn add_story_comment_staged(
        &mut self,
        range: StoryRunRange,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: Option<&str>,
    ) -> Result<i32> {
        validate_comment_date(date)?;
        if range.start.location.story() != range.end.location.story() {
            return Err(Error::Other(
                "comment story range must stay in one story owner".to_owned(),
            ));
        }
        if range.start.location != range.end.location
            || range.start.location.index_path().len() == 2
            || range.end.location.index_path().len() == 2
            || matches!(
                range.start.location.story().kind(),
                crate::StoryKind::Header
                    | crate::StoryKind::Footer
                    | crate::StoryKind::Footnote
                    | crate::StoryKind::Endnote
                    | crate::StoryKind::Comment
                    | crate::StoryKind::TextBox
            )
        {
            // Reserved in place: the comment parts, styles and their
            // relationships this adds reserve in the same registry.
            let id = self.identifiers.reserve_comment_id()?;
            self.anchor_story_range(&range, RangeAnchor::Comment(id), "comment", false)?;
            self.ensure_comment_models()?;
            let styles = self.prepare_comment_authoring()?;
            // Before the relationship to a comments part not written yet,
            // which the stories this reads would follow.
            self.style_written_comment_reference(range.end.location.story(), id, &styles.1)?;
            self.ensure_comment_relationships()?;
            self.push_comment_definition(id, author, initials, text, date, &styles)?;
            self.comments_dirty = true;
            self.invalidate_layout();
            return Ok(id);
        }
        let mut start = self.story_paragraph_mut(&range.start.location)?.clone();
        let mut end = self.story_paragraph_mut(&range.end.location)?.clone();
        for (label, position, paragraph) in
            [("start", &range.start, &start), ("end", &range.end, &end)]
        {
            let run_count = paragraph.accepted_run_paths().len();
            if position.run_index > run_count {
                return Err(Error::Other(format!(
                    "comment range {label} run index {} exceeds paragraph run count {run_count}",
                    position.run_index,
                )));
            }
        }
        if range.start.location == range.end.location && range.start.run_index > range.end.run_index
        {
            return Err(Error::Other(
                "comment story range start must not follow its end".to_owned(),
            ));
        }

        let id = self.identifiers.reserve_comment_id()?;
        self.ensure_comment_models()?;
        let styles = self.prepare_comment_authoring()?;
        if range.start.location == range.end.location {
            anchor_paragraph_range(
                &mut start,
                Some(range.start.run_index),
                Some(range.end.run_index),
                RangeAnchor::Comment(id),
                "comment",
            )?;
            style_comment_reference(&mut start, id, &styles.1)?;
            *self.story_paragraph_mut(&range.start.location)? = start;
        } else {
            anchor_paragraph_range(
                &mut start,
                Some(range.start.run_index),
                None,
                RangeAnchor::Comment(id),
                "comment",
            )?;
            anchor_paragraph_range(
                &mut end,
                None,
                Some(range.end.run_index),
                RangeAnchor::Comment(id),
                "comment",
            )?;
            style_comment_reference(&mut end, id, &styles.1)?;
            *self.story_paragraph_mut(&range.start.location)? = start;
            *self.story_paragraph_mut(&range.end.location)? = end;
        }

        // After the paragraphs are written back: finding them reads the
        // stories, which would follow the relationship to a comments part
        // not written yet.
        self.ensure_comment_relationships()?;
        self.push_comment_definition(id, author, initials, text, date, &styles)?;
        self.comments_dirty = true;
        self.invalidate_layout();
        Ok(id)
    }

    fn add_comment_staged(
        &mut self,
        range: RunRange,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: Option<&str>,
    ) -> Result<i32> {
        validate_comment_date(date)?;
        self.validate_run_range(range)?;
        self.ensure_comment_models()?;
        self.ensure_comment_relationships()?;
        let id = self.identifiers.reserve_comment_id()?;
        let styles = self.prepare_comment_authoring()?;
        self.push_comment_definition(id, author, initials, text, date, &styles)?;
        anchor_body_range(
            &mut self.document.body.content,
            range,
            RangeAnchor::Comment(id),
            "comment",
        )?;
        style_comment_reference(
            body_paragraph_mut(&mut self.document.body.content, range.end.body_index)
                .expect("range was validated"),
            id,
            &styles.1,
        )?;
        self.comments_dirty = true;
        self.invalidate_layout();
        Ok(id)
    }

    /// Add a comment on a match of `anchor` in the main story, the
    /// `options.occurrence`-th counted from zero, among the matches in the
    /// paragraphs of table cells only with `options.tables_only`.
    ///
    /// Matches are case-sensitive and non-overlapping, in document order
    /// through body paragraphs, tables (nested ones included) and block
    /// content controls, and one match never spans two paragraphs. They are
    /// found in the literal run text that [`Document::split_run`] offsets
    /// count, so tabs and breaks have no width. The runs at both ends of the
    /// match are split and the comment is anchored on the runs between the
    /// splits as [`Self::add_comment`] anchors a run range, dated as
    /// `options.date` says, with `options.initials`. The anchor is read back
    /// on a copy before anything is published: a missing occurrence or a
    /// match that cannot be anchored exactly is an error and leaves the
    /// document unchanged. A match is not exact when its range would also
    /// show text that the literal text leaves out, such as the result of a
    /// field between two of its runs. Each line of `text` becomes one
    /// paragraph of the comment.
    pub fn add_comment_on_text(
        &mut self,
        anchor: &str,
        author: &str,
        text: &str,
        options: TextCommentOptions<'_>,
    ) -> Result<i32> {
        reject_non_xml_comment(author, options.initials, text)?;
        let date = options.date.resolve()?;
        let mut candidate = self.clone_for_staging();
        let id = candidate.add_comment_on_text_staged(
            anchor,
            &options,
            author,
            text,
            date.as_deref(),
        )?;
        candidate.flush_dirty_related_story_models()?;
        self.commit_staged_mutation(candidate);
        Ok(id)
    }

    fn add_comment_on_text_staged(
        &mut self,
        anchor: &str,
        options: &TextCommentOptions<'_>,
        author: &str,
        text: &str,
        date: Option<&str>,
    ) -> Result<i32> {
        validate_comment_date(date)?;
        if anchor.is_empty() {
            return Err(Error::Other(
                "comment anchor text must not be empty".to_owned(),
            ));
        }
        self.ensure_comment_models()?;
        self.ensure_comment_relationships()?;
        let id = self.identifiers.reserve_comment_id()?;
        let styles = self.prepare_comment_authoring()?;
        self.anchor_existing_comment_on_text(
            id,
            anchor,
            options.occurrence,
            options.tables_only,
            Some(&styles.1),
        )?;
        self.push_comment_definition(id, author, options.initials, text, date, &styles)?;
        self.comments_dirty = true;
        self.invalidate_layout();
        Ok(id)
    }

    // Shared existing literal finder and checked splitter. Moving a comment
    // supplies its identity directly and never allocates a temporary thread.
    // `tables_only` searches only the paragraphs of table cells. A new
    // comment names its `reference_style`; a moved one keeps its own run.
    pub(super) fn anchor_existing_comment_on_text(
        &mut self,
        id: i32,
        anchor: &str,
        occurrence: usize,
        tables_only: bool,
        reference_style: Option<&str>,
    ) -> Result<()> {
        if anchor.is_empty() {
            return Err(Error::Other("comment anchor text must not be empty".into()));
        }
        let mut remaining = occurrence;
        let mut anchored = None;
        let visit = if tables_only {
            visit_body_table_paragraphs_mut
        } else {
            visit_body_paragraphs_mut
        };
        visit(&mut self.document.body.content, &mut |paragraph| {
            if anchored.is_some() {
                return;
            }
            let literal = paragraph.accepted_literal_text();
            let matches = literal
                .match_indices(anchor)
                .map(|(byte, _)| byte)
                .collect::<Vec<_>>();
            let Some(byte) = matches.get(remaining) else {
                remaining -= matches.len();
                return;
            };
            let start = literal[..*byte].chars().count();
            let end = start + anchor.chars().count();
            anchored = Some(
                paragraph
                    .split_accepted_literal_span(start, end)
                    .map_err(|error| {
                        Error::Other(format!("comment anchor text cannot be split: {error}"))
                    })
                    .and_then(|(start, end)| {
                        anchor_paragraph_range(
                            paragraph,
                            Some(start),
                            Some(end),
                            RangeAnchor::Comment(id),
                            "comment",
                        )
                    })
                    .and_then(|()| match reference_style {
                        Some(style) => style_comment_reference(paragraph, id, style),
                        None => Ok(()),
                    }),
            );
        });
        anchored.ok_or_else(|| {
            // Every paragraph was searched, so `remaining` counts past them all.
            let found = occurrence - remaining;
            let times = if found == 1 { "time" } else { "times" };
            let scope = if tables_only {
                "the table cells of the main story"
            } else {
                "the main story"
            };
            Error::Other(format!(
                "comment anchor text {anchor:?} has no occurrence {occurrence}: it occurs {found} {times} in {scope}"
            ))
        })??;
        // Read actual namespace scopes after the mutable walk releases its borrow.
        // Preserved field results count, while tabs and breaks have zero width.
        let shown = self.comment_literal_range_text(id)?.unwrap_or_default();
        if shown != anchor {
            return Err(Error::Other(format!(
                "comment anchor text {anchor:?} occurrence {occurrence} cannot be anchored exactly: its range would show {shown:?}"
            )));
        }
        self.invalidate_layout();
        Ok(())
    }

    /// Append comment `id`, holding one paragraph per line of `text`, and its
    /// thread entry to the comment models, which must already exist. `styles`
    /// are those [`Self::prepare_comment_authoring`] returns.
    fn push_comment_definition(
        &mut self,
        id: i32,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: Option<&str>,
        styles: &(String, String),
    ) -> Result<()> {
        let mut occupied =
            occupied_para_ids(self.comments.as_ref(), self.comments_extended.as_ref());
        let (paragraphs, paragraph_ids, para_id) =
            comment_text_paragraphs(text, &mut occupied, styles)?;
        self.comments
            .as_mut()
            .expect("comment model was initialized")
            .comments
            .push(CT_Comment {
                id,
                author: Some(author.to_owned()),
                date: date.map(str::to_owned),
                initials: initials.map(str::to_owned),
                paragraphs,
                paragraph_ids,
                extra_attributes: Vec::new(),
                extra_xml: Vec::new(),
            });
        self.comments_extended
            .as_mut()
            .expect("comments-extended model was initialized")
            .comments
            .push(CT_CommentEx {
                para_id: para_id.clone(),
                para_id_parent: None,
                done: Some(false),
                extra_attributes: Vec::new(),
            });
        self.push_comment_companions(&para_id, author, date)
    }

    fn validate_run_range(&self, range: RunRange) -> Result<()> {
        if range.start > range.end {
            return Err(Error::Other(
                "comment range start must not follow its end".to_owned(),
            ));
        }
        for (label, position) in [("start", range.start), ("end", range.end)] {
            let paragraph = body_paragraph(&self.document.body.content, position.body_index)
                .ok_or_else(|| {
                    Error::Other(format!(
                        "comment range {label} body index {} is not a paragraph",
                        position.body_index
                    ))
                })?;
            let run_count = paragraph.accepted_run_paths().len();
            if position.run_index > run_count {
                return Err(Error::Other(format!(
                    "comment range {label} run index {} exceeds paragraph run count {run_count}",
                    position.run_index,
                )));
            }
        }
        Ok(())
    }
}

pub(super) fn validate_comment_date(date: Option<&str>) -> Result<()> {
    if let Some(value) = date
        && crate::revision::parse_rfc3339(value).is_none()
    {
        return Err(Error::Other(format!(
            "invalid RFC 3339 comment timestamp: {value}"
        )));
    }
    Ok(())
}

/// Write range markers over a validated body range. The paragraphs change
/// only when every marker can be placed exactly.
pub(super) fn anchor_body_range(
    content: &mut [BodyContent],
    range: RunRange,
    anchor: RangeAnchor<'_>,
    label: &str,
) -> Result<()> {
    let (start, end) = (range.start, range.end);
    let paragraph = |content: &[BodyContent], index| {
        body_paragraph(content, index)
            .cloned()
            .expect("range was validated")
    };
    let mut first = paragraph(content, start.body_index);
    if start.body_index == end.body_index {
        anchor_paragraph_range(
            &mut first,
            Some(start.run_index),
            Some(end.run_index),
            anchor,
            label,
        )?;
    } else {
        let mut last = paragraph(content, end.body_index);
        anchor_paragraph_range(&mut first, Some(start.run_index), None, anchor, label)?;
        anchor_paragraph_range(&mut last, None, Some(end.run_index), anchor, label)?;
        *body_paragraph_mut(content, end.body_index).expect("range was validated") = last;
    }
    *body_paragraph_mut(content, start.body_index).expect("range was validated") = first;
    Ok(())
}

/// Write range markers at accepted-view run boundaries, the run index space
/// that `Paragraph::runs` lists. A missing side continues in another
/// paragraph.
pub(super) fn anchor_paragraph_range(
    paragraph: &mut CT_P,
    start: Option<usize>,
    end: Option<usize>,
    anchor: RangeAnchor<'_>,
    label: &str,
) -> Result<()> {
    paragraph
        .anchor_accepted_range(start, end, anchor)
        .map_err(|error| Error::Other(format!("{label} range cannot be anchored: {error}")))
}

/// Give the reference run that anchoring wrote for comment `id` in
/// `paragraph` the comment reference style `style`, as Word styles a
/// comment mark.
pub(super) fn style_comment_reference(paragraph: &mut CT_P, id: i32, style: &str) -> Result<()> {
    if paragraph.style_comment_reference_run(id, style) {
        Ok(())
    } else {
        Err(Error::Other(format!(
            "comment {id} has no reference run to style"
        )))
    }
}
