//! Tracked changes written by edits: a session, its author and date, and the
//! edits it records as revisions (spec of 2026-11-27, writing revisions and
//! comments).

use super::*;
use crate::comments::RevisionDate;
use oxoffice_docx_oxml::table::CellContent;

/// Who and when the edits of a tracked session are recorded as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedChanges {
    author: String,
    timestamp: Option<String>,
}

impl TrackedChanges {
    /// The changes of `author`, dated as `date` says. [`RevisionDate::Now`]
    /// is the time of this call, which every revision of the session takes.
    /// An empty author, a character XML 1.0 cannot carry or a date that is
    /// not RFC 3339 is refused.
    pub fn new(author: &str, date: RevisionDate<'_>) -> Result<Self> {
        if author.is_empty() {
            return Err(Error::Other("a tracked change needs an author".to_owned()));
        }
        oxoffice_core::xml::reject_non_xml_characters("revision author", author)?;
        let timestamp = match date {
            RevisionDate::Now => Some(crate::revision::rfc3339_now()?),
            RevisionDate::At(value) => {
                crate::revision::validate_revision_timestamp(value)?;
                Some(value.to_owned())
            }
            RevisionDate::Undated => None,
        };
        Ok(Self {
            author: author.to_owned(),
            timestamp,
        })
    }

    pub fn author(&self) -> &str {
        &self.author
    }

    /// The `w:date` of each revision, `None` when they are undated.
    pub fn timestamp(&self) -> Option<&str> {
        self.timestamp.as_deref()
    }
}

/// The session a tracked edit runs in: its changes and the ids of every
/// revision it wrote, shared by the staged copies of the document an edit
/// makes.
#[derive(Debug, Clone)]
pub(crate) struct Tracking {
    pub(crate) changes: TrackedChanges,
    ids: Arc<Mutex<Vec<i64>>>,
    /// What the replacement under way searches and writes: Word deletes each
    /// whole match and inserts the whole replacement (Word check W12).
    pub(crate) pattern: Option<Arc<ReplacePattern>>,
    /// Whether the edit under way creates the note its new reference shows,
    /// written as inserted with it: only then does a note reference go into
    /// an insertion.
    pub(crate) note_reference: bool,
}

impl Tracking {
    /// The ids of the revisions the session wrote so far.
    pub(crate) fn held_ids(&self) -> Vec<i64> {
        self.ids.lock().expect("tracking ids").clone()
    }
}

/// The pair of a replacement made under tracked changes.
#[derive(Debug)]
pub(crate) enum ReplacePattern {
    /// A literal text and the text written for it, line endings read as
    /// replacement writes them.
    Literal {
        placeholder: String,
        written: String,
    },
    /// A regular expression and its replacement, capture groups included.
    Regex {
        regex: regex::Regex,
        replacement: String,
    },
}

impl ReplacePattern {
    /// A literal pair, its value's line endings read as replacement writes
    /// them: each one line break.
    pub(crate) fn literal(placeholder: &str, replacement: &str) -> Self {
        ReplacePattern::Literal {
            placeholder: placeholder.to_owned(),
            written: replacement.replace("\r\n", "\n").replace('\r', "\n"),
        }
    }
}

impl Document {
    /// Run `replace` with the session under way, if any, told the pattern it
    /// replaces.
    pub(crate) fn with_replace_pattern<T>(
        &mut self,
        pattern: impl FnOnce() -> ReplacePattern,
        replace: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let Some(tracking) = &mut self.tracking else {
            return replace(self);
        };
        tracking.pattern = Some(Arc::new(pattern()));
        let result = replace(self);
        if let Some(tracking) = &mut self.tracking {
            tracking.pattern = None;
        }
        result
    }
}

impl Document {
    /// [`Self::set_story_text`] under a session: the untracked edit made on a
    /// copy, its paragraph then written as tracked changes, so that it keeps
    /// what the untracked call keeps (the first run's formatting).
    pub(crate) fn set_story_text_tracked(
        &mut self,
        location: &ContentLocation,
        value: &str,
    ) -> Result<()> {
        let mut untracked = self.clone_for_staging();
        untracked.tracking = None;
        untracked.set_story_text(location, value)?;
        // The edit changed the story, and so its fingerprint.
        let story = untracked
            .stories()?
            .into_iter()
            .find(|story| {
                story.kind == location.story.kind
                    && story.part_name == location.story.part_name
                    && story.owner_index == location.story.owner_index
            })
            .ok_or_else(|| Error::Other("the edited story is gone".to_owned()))?;
        let edited_location = ContentLocation {
            story,
            ..location.clone()
        };
        let snapshot = untracked.story_range_paragraph_snapshot(&edited_location)?;
        let edited = CT_P::from_xml_fragment(snapshot.xml())?;
        self.edit_story_paragraph(location, |paragraph| {
            *paragraph.inner = edited;
            Ok(())
        })
    }

    /// [`Self::try_replace_text_at`] under a session, on a paragraph: each
    /// whole match deleted and its value inserted, as the replace calls
    /// write them. A table or a block control as the location, or a text
    /// box paragraph, is refused.
    pub(crate) fn replace_text_at_tracked(
        &mut self,
        location: &ContentLocation,
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<std::result::Result<usize, ReplacementCountMismatch>> {
        if location.item_kind() != StoryItemKind::Paragraph {
            return Err(super::redline::refused(
                "a replacement in a whole table or control",
            ));
        }
        if location.story().kind() == StoryKind::TextBox
            || location.story().kind() == StoryKind::TableCell
                && cell_in_text_box(self, location.story())?
        {
            return Err(super::redline::refused("a replacement in a text box"));
        }
        oxoffice_core::xml::reject_non_xml_characters("replacement text", replacement)?;
        self.refuse_scoped_match_across_deleted_mark(
            location,
            &super::mark_joins::literal(placeholder),
        )?;
        // The complex fields open where the paragraph starts.
        let mut open = {
            let (source, item) = self.story_item_source(location)?;
            oxoffice_docx_oxml::placeholder::open_fields_at(source.xml.as_ref(), item.full.start)
        };
        let mut mismatch = None;
        let result = self.with_replace_pattern(
            || ReplacePattern::literal(placeholder, replacement),
            |document| {
                document.edit_story_paragraph(location, |paragraph| {
                    let found = super::replace::scoped_paragraph_replacement(
                        paragraph.inner,
                        placeholder,
                        replacement,
                        &mut open,
                    )?;
                    match expected {
                        Some(expected) if expected != found => {
                            mismatch = Some(ReplacementCountMismatch {
                                index: 0,
                                placeholder: placeholder.to_owned(),
                                expected,
                                found,
                                unreached: 0,
                                near_misses: Vec::new(),
                            });
                            Err(Error::Other("replacement count mismatch".to_owned()))
                        }
                        _ => Ok(found),
                    }
                })
            },
        );
        match (result, mismatch) {
            (_, Some(mismatch)) => Ok(Err(mismatch)),
            (result, None) => result.map(Ok),
        }
    }

    /// [`Self::try_set_cell_text`] under a session: the untracked edit made
    /// on a copy of the cell, its paragraph then written as tracked changes.
    /// A cell of more than one paragraph, whose others the untracked edit
    /// removes, is refused.
    pub(crate) fn set_cell_text_tracked(
        &mut self,
        table: usize,
        row: usize,
        cell: usize,
        text: &str,
    ) -> Result<()> {
        let before = self.read_cell(table, row, cell, Clone::clone)?;
        let after = self.cell_text_redlined(&before, text)?;
        self.commit_redlined_cell((table, row, cell), &before, after)
    }

    /// Cell `before` with its text set to `text`, its one paragraph written
    /// as tracked changes.
    pub(super) fn cell_text_redlined(&mut self, before: &CT_Tc, text: &str) -> Result<CT_Tc> {
        let mut edited = before.clone();
        if edited.content.len() != 1 {
            return Err(super::redline::refused("a change of a cell's paragraphs"));
        }
        crate::table::Cell { inner: &mut edited }.try_set_text(text)?;
        let [CellContent::Paragraph(edited)] = edited.content.as_slice() else {
            return Err(super::redline::refused("a change of a cell's paragraphs"));
        };
        let edited = edited.clone();
        self.cell_paragraphs_redlined(before, 0..1, |paragraph| {
            *paragraph = edited.clone();
            Ok(0)
        })
        .map(|(_, after)| after)
    }

    /// [`Self::try_replace_text_in_cell`] under a session: each paragraph of
    /// the cell, or the one given, replaced as [`Self::replace_text_at_tracked`]
    /// replaces it. A cell that holds a table is refused.
    pub(crate) fn replace_in_cell_tracked(
        &mut self,
        (table, row, cell): (usize, usize, usize),
        paragraph: Option<usize>,
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<std::result::Result<usize, ReplacementCountMismatch>> {
        let (before, first) = self.read_cell(table, row, cell, |cell| {
            (cell.clone(), first_cell_paragraph(cell))
        })?;
        let open = self.open_fields_before_body_paragraph(first);
        let (found, after) =
            self.cell_replacement_redlined(&before, paragraph, placeholder, replacement, open)?;
        self.commit_redlined_cell((table, row, cell), &before, after)?;
        Ok(match expected {
            Some(expected) if expected != found => Err(ReplacementCountMismatch::in_item(
                placeholder,
                expected,
                found,
            )),
            _ => Ok(found),
        })
    }

    /// Cell `before` with each `placeholder` of its paragraphs, or of the one
    /// given, replaced as tracked changes, and how many were found. `open`
    /// holds the complex fields open where the cell starts, see
    /// [`Self::open_fields_before_body_paragraph`].
    pub(super) fn cell_replacement_redlined(
        &mut self,
        before: &CT_Tc,
        paragraph: Option<usize>,
        placeholder: &str,
        replacement: &str,
        mut open: oxoffice_docx_oxml::placeholder::OpenFields,
    ) -> Result<(usize, CT_Tc)> {
        if before
            .content
            .iter()
            .any(|content| !matches!(content, CellContent::Paragraph(_)))
        {
            return Err(super::redline::refused("a replacement in a nested table"));
        }
        let count = before.content.len();
        let paragraphs = match paragraph {
            Some(paragraph) if paragraph < count => paragraph..paragraph + 1,
            Some(paragraph) => {
                return Err(Error::Other(format!(
                    "cell paragraph {paragraph} is out of range"
                )));
            }
            None => 0..count,
        };
        oxoffice_core::xml::reject_non_xml_characters("replacement text", replacement)?;
        // The complex fields open where the first paragraph replaced starts:
        // `open` holds those open where the cell starts.
        for content in &before.content[..paragraphs.start] {
            if let CellContent::Paragraph(paragraph) = content {
                open.advance(paragraph);
            }
        }
        self.with_replace_pattern(
            || ReplacePattern::literal(placeholder, replacement),
            |document| {
                document.cell_paragraphs_redlined(before, paragraphs, |paragraph| {
                    super::replace::scoped_paragraph_replacement(
                        paragraph,
                        placeholder,
                        replacement,
                        &mut open,
                    )
                })
            },
        )
    }

    /// `edit` on each paragraph `paragraphs` of cell `before`, its result
    /// written as tracked changes of the paragraph before it. The sum of what
    /// `edit` returns, and the cell as it becomes.
    fn cell_paragraphs_redlined(
        &mut self,
        before: &CT_Tc,
        paragraphs: Range<usize>,
        mut edit: impl FnMut(&mut CT_P) -> Result<usize>,
    ) -> Result<(usize, CT_Tc)> {
        let mut after = before.clone();
        let mut sum = 0;
        for index in paragraphs {
            let (Some(CellContent::Paragraph(old)), Some(CellContent::Paragraph(new))) =
                (before.content.get(index), after.content.get_mut(index))
            else {
                return Err(Error::Other(format!(
                    "cell paragraph {index} is out of range"
                )));
            };
            sum += edit(new)?;
            self.localize_run_styles(new);
            if new != old {
                *new = self.redline_edited_paragraph(old, new.clone())?;
            }
        }
        Ok((sum, after))
    }

    /// Cell `after` in the place of `before`, published through one staged
    /// transaction as [`Self::try_set_cell_text`] publishes it; nothing when
    /// the two are equal.
    fn commit_redlined_cell(
        &mut self,
        (table, row, cell): (usize, usize, usize),
        before: &CT_Tc,
        after: CT_Tc,
    ) -> Result<()> {
        if after == *before {
            return Ok(());
        }
        let mut candidate = self.clone_for_staging();
        *nth_table_in_body(&mut candidate.document.body.content, &mut table.clone())
            .and_then(|table| crate::table::table_cell_mut(table, row, cell))
            .ok_or_else(|| Error::Other(format!("cell {row}:{cell} is out of range")))? = after;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(())
    }

    /// `read` on cell `cell` of row `row` of body table `table`.
    pub(super) fn read_cell<T>(
        &self,
        table: usize,
        row: usize,
        cell: usize,
        read: impl FnOnce(&oxoffice_docx_oxml::table::CT_Tc) -> T,
    ) -> Result<T> {
        // Counted as `table_mut` counts tables, which the edit takes.
        let table = nth_table_in_body_ref(&self.document.body.content, &mut table.clone())
            .ok_or_else(|| Error::Other(format!("table index {table} is out of range")))?;
        let cell = crate::table::table_cell(table, row, cell)
            .ok_or_else(|| Error::Other(format!("cell {row}:{cell} is out of range")))?;
        Ok(read(cell))
    }

    /// [`Self::replace_text_at_tracked`] on a document a caller owns: `None`
    /// when nothing matched.
    pub(crate) fn replace_text_at_tracked_owned(
        mut self,
        location: &ContentLocation,
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<std::result::Result<Option<(Self, usize)>, ReplacementCountMismatch>> {
        Ok(
            match self.replace_text_at_tracked(location, placeholder, replacement, expected)? {
                Err(mismatch) => Err(mismatch),
                Ok(0) => Ok(None),
                Ok(count) => Ok(Some((self, count))),
            },
        )
    }
}

impl Document {
    /// `after`, table `before` with its properties edited, written as tracked
    /// changes when a session runs.
    pub(crate) fn redline_edited_table(
        &mut self,
        before: &CT_Tbl,
        after: CT_Tbl,
    ) -> Result<CT_Tbl> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(after);
        };
        let xml = |table: &CT_Tbl| -> Result<String> {
            String::from_utf8(ContentFragment::table(table.clone())?.xml)
                .map_err(|error| Error::Other(error.to_string()))
        };
        let redlined = super::redline::redline_table_xml(
            &xml(before)?,
            &xml(&after)?,
            &tracking,
            &mut self.identifiers,
        )?;
        Ok(CT_Tbl::from_xml_fragment_checked(redlined.as_bytes())?)
    }

    /// Under a session, `block`, a body block placed (or about to be) at body
    /// index `slot`, written as inserted, as Word writes it: a paragraph's
    /// content and mark, each row of a table. With `last`, the block ends the
    /// body: a paragraph's mark becomes the story's final mark, which is
    /// never marked (Word check W12); the mark of the paragraph before it is
    /// the inserted one ([`Self::marked_paragraph_mark`]), and the
    /// new paragraph's properties, which that mark takes, are a change of
    /// that paragraph's.
    #[doc(hidden)]
    pub fn marked_inserted_block(
        &mut self,
        block: BodyContent,
        slot: usize,
        last: bool,
    ) -> Result<BodyContent> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(block);
        };
        let local = match &block {
            BodyContent::Paragraph(_) => "p",
            BodyContent::Table(_) => "tbl",
            _ => {
                return Err(super::redline::refused(
                    "the insertion of a content control",
                ));
            }
        };
        let xml = block_xml(&block)?;
        let previous = match slot
            .checked_sub(1)
            .map(|slot| &self.document.body.content[slot])
        {
            Some(paragraph @ BodyContent::Paragraph(_)) if last => Some(block_xml(paragraph)?),
            _ => None,
        };
        let marked = super::redline::inserted_block_xml(
            &xml,
            &tracking,
            last && local == "p",
            true,
            previous.as_deref(),
        )?;
        let marked =
            super::redline::give_ids(&marked, &tracking, &mut self.identifiers, |marked| {
                super::redline::check_inserted(marked, &xml)
            })?;
        Ok(match local {
            "p" => BodyContent::Paragraph(Box::new(CT_P::from_xml_fragment(marked.as_bytes())?)),
            _ => BodyContent::Table(Box::new(CT_Tbl::from_xml_fragment_checked(
                marked.as_bytes(),
            )?)),
        })
    }

    /// Under a session, body paragraph `slot` with its mark written as
    /// inserted, as a paragraph appended after it writes it (Word check
    /// W12), for [`Self::place_marked_mark`]; nothing is placed yet. The mark
    /// of a paragraph that ends a section is refused: rejecting it would
    /// drop the section break.
    #[doc(hidden)]
    pub fn marked_paragraph_mark(&mut self, slot: usize) -> Result<CT_P> {
        self.marked_paragraph_mark_as(slot, false)
    }

    /// [`Self::marked_paragraph_mark`], the mark written as inserted, or as
    /// deleted when the blocks after it are removed to the body's end.
    fn marked_paragraph_mark_as(&mut self, slot: usize, deleted: bool) -> Result<CT_P> {
        let (xml, marked) = self.paragraph_mark_xml(slot, deleted)?;
        self.marked_mark_with_ids(&xml, &marked, deleted)
    }

    /// Body paragraph `slot` as written, and with its mark written as
    /// inserted or deleted, its id to be given: every refusal comes here,
    /// before an id is taken.
    fn paragraph_mark_xml(&self, slot: usize, deleted: bool) -> Result<(String, String)> {
        let Some(tracking) = &self.tracking else {
            return Err(Error::Other("no tracked changes session is on".to_owned()));
        };
        let Some(block @ BodyContent::Paragraph(paragraph)) = self.document.body.content.get(slot)
        else {
            return Err(Error::Other("body paragraph index out of range".to_owned()));
        };
        if paragraph
            .properties
            .as_ref()
            .is_some_and(|properties| properties.sect_pr.is_some())
        {
            return Err(super::redline::refused(match deleted {
                true => "the removal of the paragraphs after a section break",
                false => "a paragraph added after a section break",
            }));
        }
        if self.block_holds_nested_namespace_owner(block)? {
            return Err(super::redline::refused(
                "a change of a paragraph that declares namespaces of its own",
            ));
        }
        let xml = block_xml(block)?;
        let marked = match deleted {
            true => super::redline::deleted_block_xml(&xml, tracking, false, false, None)?,
            false => super::redline::inserted_block_xml(&xml, tracking, false, false, None)?,
        };
        Ok((xml, marked))
    }

    /// `marked`, from [`Self::paragraph_mark_xml`], with its id given.
    fn marked_mark_with_ids(&mut self, xml: &str, marked: &str, deleted: bool) -> Result<CT_P> {
        let tracking = self.tracking.clone().expect("a session is on");
        let marked =
            super::redline::give_ids(marked, &tracking, &mut self.identifiers, |marked| {
                match deleted {
                    // The content stays: rejected, the paragraph is as it was.
                    true => super::redline::check_rejected(marked, xml),
                    false => super::redline::check_inserted(marked, xml),
                }
            })?;
        Ok(CT_P::from_xml_fragment(marked.as_bytes())?)
    }

    /// Put `paragraph`, which [`Self::marked_paragraph_mark`] wrote, at body
    /// slot `slot`; the body stays as savable as it was.
    #[doc(hidden)]
    pub fn place_marked_mark(&mut self, slot: usize, paragraph: CT_P) {
        let savable = matches!(self.unsavable_body_edit_cache.get(), Some(None));
        self.document.body.content[slot] = BodyContent::Paragraph(Box::new(paragraph));
        self.invalidate_layout();
        self.keep_body_savable_after_typed_edits(slot..slot + 1, savable);
    }

    /// Under a session, `block` written as inserted and placed at body
    /// `slot`, with the mark before it when it ends the body (Word check
    /// W12); a refusal places nothing.
    #[doc(hidden)]
    pub fn insert_tracked_block(&mut self, slot: usize, block: BodyContent) -> Result<()> {
        let paragraph = matches!(block, BodyContent::Paragraph(_));
        let last = slot == self.document.body.content.len();
        // The mark before first: its refusals come before any id is taken.
        let before = self.mark_before_placing(slot, paragraph);
        let mark = before
            .map(|before| self.marked_paragraph_mark(before))
            .transpose()?;
        let marked = self.marked_inserted_block(block, slot, last)?;
        self.insert_body_block(slot, marked);
        if let (Some(before), Some(mark)) = (before, mark) {
            self.place_marked_mark(before, mark);
        }
        Ok(())
    }

    /// Under a session, body blocks `start..end` written as removed, in
    /// place, as Word writes the deletion of whole blocks: each paragraph's
    /// content and mark, each row of a table. When they end the body with a
    /// paragraph, its mark, the story's final mark, stays and takes the
    /// properties of the paragraph before them, whose mark is the deleted one
    /// (Word check W12). Returns the blocks as they were, and that paragraph
    /// as it was.
    #[doc(hidden)]
    pub fn mark_removed_body_blocks(
        &mut self,
        start: usize,
        end: usize,
    ) -> Result<(Vec<BodyContent>, Option<CT_P>)> {
        let Some(tracking) = self.tracking.clone() else {
            return Err(Error::Other("no tracked changes session is on".to_owned()));
        };
        let content = &self.document.body.content;
        if start >= end || end > content.len() {
            return Err(Error::Other(
                "content range is reversed or out of range".to_owned(),
            ));
        }
        // A bookmark or another zero-width marker written between blocks
        // stays where it is, as no text of its own goes.
        let marker = |block: &BodyContent| match block {
            BodyContent::RawXml(raw) => raw_local_name(raw).is_some_and(|local| {
                local.ends_with("RangeStart")
                    || local.ends_with("RangeEnd")
                    || matches!(local, "bookmarkStart" | "bookmarkEnd" | "proofErr")
            }),
            _ => false,
        };
        // The paragraph whose mark is the story's final one, when the blocks
        // take it: its mark stays and the one before them is the deleted
        // one (Word check W12).
        let kept = content
            .iter()
            .rposition(|block| matches!(block, BodyContent::Paragraph(_) | BodyContent::Table(_)))
            .filter(|&slot| {
                (start..end).contains(&slot) && matches!(content[slot], BodyContent::Paragraph(_))
            });
        let before = match kept.map(|_| content[..start].iter().rposition(|block| !marker(block))) {
            None => None,
            Some(Some(slot)) if matches!(content[slot], BodyContent::Paragraph(_)) => Some(slot),
            Some(Some(_)) => {
                return Err(super::redline::refused(
                    "the removal of the body's last paragraphs after a table or a content control",
                ));
            }
            Some(None) => {
                return Err(super::redline::refused(
                    "the removal of every paragraph of the body",
                ));
            }
        };
        let previous = before.map(|slot| block_xml(&content[slot])).transpose()?;
        // Every refusal before any id is taken: each block's kind, then each
        // block written as removed.
        let mut written = Vec::with_capacity(end - start);
        for slot in start..end {
            let block = &self.document.body.content[slot];
            match block {
                _ if marker(block) => continue,
                BodyContent::RawXml(raw) => {
                    return Err(super::redline::refused(&format!(
                        "the removal of a {} between blocks",
                        raw_local_name(raw).unwrap_or("raw element")
                    )));
                }
                BodyContent::ContentControl(_) => {
                    return Err(super::redline::refused("the removal of a content control"));
                }
                BodyContent::Paragraph(paragraph)
                    if paragraph
                        .properties
                        .as_ref()
                        .is_some_and(|properties| properties.sect_pr.is_some()) =>
                {
                    return Err(super::redline::refused("the removal of a section break"));
                }
                BodyContent::Paragraph(_) | BodyContent::Table(_) => {}
            }
            if self.block_holds_nested_namespace_owner(block)? {
                return Err(super::redline::refused(
                    "the removal of a block that declares namespaces of its own",
                ));
            }
            let xml = block_xml(block)?;
            let keep = kept == Some(slot);
            let marked = super::redline::deleted_block_xml(
                &xml,
                &tracking,
                keep,
                true,
                previous.as_deref().filter(|_| keep),
            )?;
            written.push((slot, xml, marked));
        }
        let mark = before
            .map(|slot| self.paragraph_mark_xml(slot, true))
            .transpose()?;
        // The ids, once nothing is refused.
        let mark = mark
            .map(|(xml, marked)| self.marked_mark_with_ids(&xml, &marked, true))
            .transpose()?;
        let mut marked = Vec::with_capacity(written.len());
        for (slot, xml, written) in written {
            let written =
                super::redline::give_ids(&written, &tracking, &mut self.identifiers, |written| {
                    super::redline::check_removed(written, &xml)
                })?;
            marked.push((
                slot,
                match &self.document.body.content[slot] {
                    BodyContent::Paragraph(_) => BodyContent::Paragraph(Box::new(
                        CT_P::from_xml_fragment(written.as_bytes())?,
                    )),
                    _ => BodyContent::Table(Box::new(CT_Tbl::from_xml_fragment_checked(
                        written.as_bytes(),
                    )?)),
                },
            ));
        }
        let savable = matches!(self.unsavable_body_edit_cache.get(), Some(None));
        let mut old = self.document.body.content[start..end].to_vec();
        for (slot, block) in marked {
            old[slot - start] = std::mem::replace(&mut self.document.body.content[slot], block);
        }
        self.invalidate_layout();
        self.keep_body_savable_after_typed_edits(start..end, savable);
        let before = match (before, mark) {
            (Some(slot), Some(mark)) => {
                let Some(BodyContent::Paragraph(old)) = self.document.body.content.get(slot) else {
                    unreachable!("the paragraph before was read above");
                };
                let old = (**old).clone();
                self.place_marked_mark(slot, mark);
                Some(old)
            }
            _ => None,
        };
        Ok((old, before))
    }

    /// Under a session, row `row` of body table `index` written as inserted
    /// (a row added or copied) or as removed (it stays, marked), as Word
    /// writes them: `w:trPr/w:ins` or `w:trPr/w:del`, its cells' paragraphs
    /// marked too. Costs that row alone.
    #[doc(hidden)]
    pub fn mark_body_table_row(&mut self, index: usize, row: usize, deleted: bool) -> Result<()> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(());
        };
        let table = nth_table_in_body_ref(&self.document.body.content, &mut index.clone())
            .ok_or_else(|| Error::Other("table index out of range".to_owned()))?;
        if crate::table::table_holds_controls(table) {
            return Err(super::redline::refused(
                "a row of a table that holds a content control",
            ));
        }
        if self.block_holds_nested_namespace_owner(&BodyContent::Table(Box::new(table.clone())))? {
            return Err(super::redline::refused(
                "a row of a table that declares namespaces of its own",
            ));
        }
        let current = crate::table::table_row(table, row)
            .ok_or_else(|| Error::Other("row index out of range".to_owned()))?
            .clone();
        // The table's properties and grid with the row alone.
        let frame = CT_Tbl {
            properties: table.properties.clone(),
            grid: table.grid.clone(),
            rows: vec![current],
            extra_xml: Vec::new(),
            content_controls: Vec::new(),
        };
        let xml = block_xml(&BodyContent::Table(Box::new(frame)))?;
        let marked = match deleted {
            true => super::redline::deleted_block_xml(&xml, &tracking, false, true, None)?,
            false => super::redline::inserted_block_xml(&xml, &tracking, false, true, None)?,
        };
        let marked =
            super::redline::give_ids(&marked, &tracking, &mut self.identifiers, |marked| {
                match deleted {
                    true => super::redline::check_removed(marked, &xml),
                    false => super::redline::check_inserted(marked, &xml),
                }
            })?;
        let mut parsed = CT_Tbl::from_xml_fragment_checked(marked.as_bytes())?;
        let table = nth_table_in_body(&mut self.document.body.content, &mut index.clone())
            .expect("the table read above");
        *crate::table::table_row_mut(table, row).expect("the row read above") =
            parsed.rows.remove(0);
        self.invalidate_layout();
        Ok(())
    }

    /// Put back the blocks [`Self::mark_removed_body_blocks`] marked from
    /// `start`, and the paragraph before them.
    #[doc(hidden)]
    pub fn restore_removed_body_blocks(
        &mut self,
        start: usize,
        blocks: Vec<BodyContent>,
        before: Option<CT_P>,
    ) {
        for (offset, block) in blocks.into_iter().enumerate() {
            self.document.body.content[start + offset] = block;
        }
        if let Some(paragraph) = before {
            self.document.body.content[start - 1] = BodyContent::Paragraph(Box::new(paragraph));
        }
        self.invalidate_layout();
    }

    /// Under a session, the body blocks `self` holds that `before`, the
    /// document a staged insertion was made from, does not: written as
    /// inserted. An edit that also changes another body block or another
    /// story is refused.
    #[doc(hidden)]
    pub fn mark_body_insertion_since(&mut self, before: &Document) -> Result<()> {
        if self.tracking.is_none() {
            return Ok(());
        }
        // Blocks compared as written, as a staged edit may bind their
        // namespaces anew.
        let written = |document: &Document| -> Result<Vec<String>> {
            document
                .document
                .body
                .content
                .iter()
                .map(|block| {
                    let xml = document.standalone_body_item(block)?.1;
                    Ok(super::redline::without_declarations(
                        &String::from_utf8_lossy(&xml),
                    ))
                })
                .collect()
        };
        let (old, new) = (written(before)?, written(self)?);
        let prefix = old
            .iter()
            .zip(&new)
            .take_while(|(old, new)| old == new)
            .count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        if prefix + suffix != old.len() {
            return Err(super::redline::refused("a change of existing blocks"));
        }
        self.refuse_edits_outside_the_body(before)?;
        let count = new.len() - old.len();
        self.mark_inserted_body_blocks(prefix, count)
    }

    /// Under a session, the body paragraphs `self` changed from `before`,
    /// the document a staged edit was made from, written as tracked changes
    /// (a picture or a field added to a run). An edit that adds or removes
    /// a paragraph, or that changes another story, is refused.
    #[doc(hidden)]
    pub fn redline_body_since(&mut self, before: &Document) -> Result<()> {
        if self.tracking.is_none() {
            return Ok(());
        }
        self.refuse_edits_outside_the_body(before)?;
        self.redline_body(&before.document.body.content)
    }

    /// Refuse an edit that changed a story other than the body from
    /// `before`, as written.
    fn refuse_edits_outside_the_body(&self, before: &Document) -> Result<()> {
        let elsewhere = |document: &Document| -> Result<Vec<(ContentLocation, String)>> {
            Ok(document
                .story_item_snapshots()?
                .into_iter()
                .filter(|item| item.location.story().kind() != StoryKind::Body)
                .map(|item| {
                    let xml = String::from_utf8_lossy(&item.xml).into_owned();
                    (item.location, super::redline::without_declarations(&xml))
                })
                .collect())
        };
        match elsewhere(before)? == elsewhere(self)? {
            true => Ok(()),
            false => Err(super::redline::refused("an insertion outside the body")),
        }
    }

    /// Under a session, the `count` blocks from `location`, which an
    /// insertion just placed among the direct items of a story other than
    /// the body (a header, a footer, a note, a table cell), written as
    /// inserted, as in the body: when they end their story with a paragraph,
    /// its mark stays, takes the properties of the paragraph before them as a
    /// change, and that paragraph's mark is the inserted one (Word check
    /// W12). Every refusal comes before any id is taken.
    #[doc(hidden)]
    pub fn mark_story_insertion(&mut self, location: &ContentLocation, count: usize) -> Result<()> {
        if self.tracking.is_none() {
            return Ok(());
        }
        // The insertion may have given the story a new identity.
        let location = &self.refreshed_location(location)?;
        for (block, fragment) in self.story_insertion_marks(location, count)? {
            let block = self.refreshed_location(&block)?;
            self.replace_story_content(&block, fragment)?;
        }
        Ok(())
    }

    /// Whether [`Self::mark_story_insertion_in_place`] takes an insertion
    /// in `story`: a header, a footer or a note whose part holds no
    /// alternate content, whose copies a replacement would have to pair.
    #[doc(hidden)]
    pub fn marks_story_insertion_in_place(&self, story: &StoryId) -> bool {
        matches!(
            story.kind(),
            StoryKind::Header | StoryKind::Footer | StoryKind::Footnote | StoryKind::Endnote
        ) && self.package.get_part(story.part_name()).is_none_or(|xml| {
            !xml.windows(b"AlternateContent".len())
                .any(|window| window == b"AlternateContent")
        })
    }

    /// [`Self::mark_story_insertion`] on the live document, for a story
    /// [`Self::marks_story_insertion_in_place`] takes: its part is written
    /// again, at the cost of that part. A refusal, before or after the ids
    /// are taken, leaves the document and its free ids as they were.
    /// `location` names the story as it is after the insertion.
    #[doc(hidden)]
    pub fn mark_story_insertion_in_place(
        &mut self,
        location: &ContentLocation,
        count: usize,
    ) -> Result<()> {
        if self.tracking.is_none() {
            return Ok(());
        }
        if !self.marks_story_insertion_in_place(&location.story) {
            return Err(Error::Other(
                "this insertion is not marked in place: mark it on a staged copy".to_owned(),
            ));
        }
        let units: &[crate::EditUnit] = match location.story.kind() {
            StoryKind::Header | StoryKind::Footer => &[crate::EditUnit::Parts],
            _ => &[
                crate::EditUnit::Footnotes,
                crate::EditUnit::Endnotes,
                crate::EditUnit::Comments,
            ],
        };
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.edit_in_place(units, |document| {
            let marks = document.story_insertion_marks(location, count)?;
            document.write_story_marks(&location.story, marks)
        });
        #[cfg(debug_assertions)]
        self.assert_in_place_matches_staged(before, &result, |staged| {
            staged.mark_story_insertion(location, count)
        });
        result
    }

    /// Write each block of `marks`, in `story`, in place of the block it
    /// names, as [`Self::replace_story_content`] writes it, in one write of
    /// the story's part. It may refuse once the marks hold their ids: the
    /// in-place edit around it gives them back with the rest.
    fn write_story_marks(
        &mut self,
        story: &StoryId,
        marks: Vec<(ContentLocation, ContentFragment)>,
    ) -> Result<()> {
        let mut source = None;
        let mut edits = Vec::with_capacity(marks.len());
        for (block, fragment) in &marks {
            let (read, item) = self.story_item_source(block)?;
            let (part_name, xml) =
                source.get_or_insert_with(|| (read.part_name.clone(), read.xml.into_owned()));
            if *part_name != story.part_name() {
                return Err(Error::Other(
                    "a marked block is outside its story's part".to_owned(),
                ));
            }
            let replacement = content_fragment_for_insertion(self, story, fragment)?;
            let scope = story_namespace_scope_at(xml, item.full.start)?;
            let replacement = close_content_fragment_namespaces(&replacement, &scope)?;
            let replacement =
                without_inherited_root_declarations(&xml[item.full.clone()], replacement, &scope);
            edits.push((item.full, replacement));
        }
        let Some((part_name, mut xml)) = source else {
            return Ok(());
        };
        edits.sort_by_key(|(range, _)| range.start);
        for (range, replacement) in edits.into_iter().rev() {
            xml.splice(range, replacement);
        }
        set_story_source_xml(self, &part_name, xml)?;
        self.invalidate_layout();
        Ok(())
    }

    /// The last direct block of `story` before its item `index`.
    fn story_block_before(&self, story: &StoryId, index: usize) -> Result<Option<ContentLocation>> {
        let (source, owner, layout) = self.story_source_owner_and_layout(story, true)?;
        let items = story_owner_items(source.xml.as_ref(), &owner, layout.as_ref())?;
        Ok(items
            .iter()
            .take(index)
            .enumerate()
            .rfind(|(_, item)| item.direct_owner_child)
            .map(|(index, item)| ContentLocation::new(story.clone(), item.kind, vec![index])))
    }

    /// The blocks `count` from `location`, in a story other than the body,
    /// and the mark before them, each written as inserted with its ids, and
    /// where it goes: what [`Self::mark_story_insertion`] writes. Its
    /// refusals come before it takes an id.
    fn story_insertion_marks(
        &mut self,
        location: &ContentLocation,
        count: usize,
    ) -> Result<Vec<(ContentLocation, ContentFragment)>> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(Vec::new());
        };
        // A cell is a story of its own, also in a comment or a text box,
        // which a session does not write yet (a text box's two copies).
        let in_comment = self.comments_part_name.as_deref() == Some(location.story.part_name());
        match location.story.kind() {
            StoryKind::Body => {
                return Err(super::redline::refused(
                    "an insertion inside a content control",
                ));
            }
            StoryKind::TableCell if in_comment || cell_in_text_box(self, &location.story)? => {
                return Err(super::redline::refused(
                    "an insertion in a table of a comment or a text box",
                ));
            }
            StoryKind::Header
            | StoryKind::Footer
            | StoryKind::Footnote
            | StoryKind::Endnote
            | StoryKind::TableCell => {}
            _ => {
                return Err(super::redline::refused(
                    "an insertion in a comment or a text box",
                ));
            }
        }
        let [start] = location.index_path[..] else {
            return Err(super::redline::refused(
                "an insertion inside a block of a story",
            ));
        };
        let (blocks, last) = {
            let items = self.story_items(&location.story)?;
            let blocks = items
                .get(start..start + count)
                .ok_or_else(|| Error::Other("the inserted blocks are out of range".to_owned()))?
                .iter()
                .map(|item| item.location().clone())
                .collect::<Vec<_>>();
            let ends = start + count == items.len()
                && blocks
                    .last()
                    .is_some_and(|last| last.item_kind == StoryItemKind::Paragraph);
            (blocks, ends)
        };
        // The block before, past the fields, drawings and controls inside
        // it, which are story items of their own.
        let before = match last {
            true => self
                .story_block_before(&location.story, start)?
                .filter(|before| before.item_kind == StoryItemKind::Paragraph),
            false => None,
        };
        let previous = before
            .as_ref()
            .map(|before| self.standalone_story_item_xml(before))
            .transpose()?;
        let mut written = Vec::with_capacity(blocks.len());
        for (offset, block) in blocks.iter().enumerate() {
            let keep = last && offset + 1 == blocks.len();
            let xml = self.standalone_story_item_xml(block)?;
            let marked = super::redline::inserted_block_xml(
                &xml,
                &tracking,
                keep,
                true,
                previous.as_deref().filter(|_| keep),
            )?;
            written.push((block.clone(), xml, marked));
        }
        let mark = previous
            .as_deref()
            .map(|previous| {
                super::redline::inserted_block_xml(previous, &tracking, false, false, None)
            })
            .transpose()?;
        let fragment = |xml: &str, location: &ContentLocation| -> Result<ContentFragment> {
            let mut fragment = match location.item_kind {
                StoryItemKind::Paragraph => {
                    ContentFragment::paragraph(CT_P::from_xml_fragment(xml.as_bytes())?)?
                }
                _ => ContentFragment::table(CT_Tbl::from_xml_fragment_checked(xml.as_bytes())?)?,
            };
            fragment.source_part_name = Some(location.story.part_name.clone());
            fragment.source_story_kind = Some(location.story.kind);
            fragment.source_owner_index = Some(location.story.owner_index);
            Ok(fragment)
        };
        // The ids, then the replacements, each in the story as it is then.
        let mut replacements = Vec::new();
        if let (Some(before), Some(previous), Some(mark)) = (&before, &previous, mark) {
            let mark = super::redline::give_ids(&mark, &tracking, &mut self.identifiers, |mark| {
                super::redline::check_inserted(mark, previous)
            })?;
            replacements.push((before.clone(), fragment(&mark, before)?));
        }
        for (block, xml, marked) in written {
            let marked =
                super::redline::give_ids(&marked, &tracking, &mut self.identifiers, |marked| {
                    super::redline::check_inserted(marked, &xml)
                })?;
            replacements.push((block.clone(), fragment(&marked, &block)?));
        }
        Ok(replacements)
    }

    /// `location` in the story of the same kind, part and owner as it is
    /// now, after an edit gave that story a new identity.
    fn refreshed_location(&self, location: &ContentLocation) -> Result<ContentLocation> {
        let story = self
            .stories()?
            .into_iter()
            .find(|story| {
                story.kind() == location.story.kind()
                    && story.part_name() == location.story.part_name()
                    && story.owner_index() == location.story.owner_index()
            })
            .ok_or_else(|| Error::Other("the story of an insertion disappeared".to_owned()))?;
        Ok(ContentLocation::new(
            story,
            location.item_kind,
            location.index_path.clone(),
        ))
    }

    /// The item at `location` written alone, with the namespace
    /// declarations its story gives it.
    fn standalone_story_item_xml(&self, location: &ContentLocation) -> Result<String> {
        let (source, item) = self.story_item_source(location)?;
        let scope = story_namespace_scope_at(source.xml.as_ref(), item.full.start)?;
        let xml = close_content_fragment_namespaces(&source.xml.as_ref()[item.full], &scope)?;
        String::from_utf8(xml).map_err(|error| Error::Other(error.to_string()))
    }

    /// Under a session, `paragraph`, the only one of a new note, with its
    /// content written as inserted and its mark, the note's final one,
    /// kept as Word keeps a story's final mark (Word check W12).
    pub(crate) fn marked_inserted_note_paragraph(&mut self, paragraph: CT_P) -> Result<CT_P> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(paragraph);
        };
        let xml = block_xml(&BodyContent::Paragraph(Box::new(paragraph)))?;
        let marked = super::redline::inserted_block_xml(&xml, &tracking, true, true, None)?;
        let marked =
            super::redline::give_ids(&marked, &tracking, &mut self.identifiers, |marked| {
                super::redline::check_inserted(marked, &xml)
            })?;
        Ok(CT_P::from_xml_fragment(marked.as_bytes())?)
    }

    /// Under a session, direct body paragraph `source` moved before body
    /// item `destination`, in Word's shape (Word check W7): the paragraph
    /// stays, its content in `w:moveFrom` and its mark `w:moveFrom`; a copy
    /// goes before the destination as `w:moveTo`; each side is covered by a
    /// range, started after the paragraph's properties and ended at body
    /// level after it, the two ranges named alike. A move of a block holding
    /// a revision, a table, a content control, a section break or the body's
    /// last paragraph, or one to the body's end, is refused.
    #[doc(hidden)]
    pub fn move_content_tracked(
        &mut self,
        source: &ContentLocation,
        destination: &ContentLocation,
    ) -> Result<()> {
        let Some(tracking) = self.tracking.clone() else {
            return Err(Error::Other("no tracked changes session is on".to_owned()));
        };
        let slot = |document: &Document, location: &ContentLocation| -> Result<Option<usize>> {
            if location.story.part_name() != document.doc_part_name {
                return Err(super::redline::refused("a move outside the body"));
            }
            if location.story.kind() != StoryKind::Body {
                return Err(super::redline::refused("a move inside a block"));
            }
            if location.is_end {
                return Ok(None);
            }
            let [index] = location.index_path[..] else {
                return Err(super::redline::refused("a move inside a block"));
            };
            let items = document.story_items(&location.story)?;
            let item = items
                .get(index)
                .ok_or_else(|| Error::Other("move location out of range".to_owned()))?;
            item.direct_body_index()?
                .map(Some)
                .ok_or_else(|| super::redline::refused("a move of an item that is no body block"))
        };
        let from = slot(self, source)?
            .ok_or_else(|| Error::Other("a move needs a block to move".to_owned()))?;
        let Some(to) = slot(self, destination)? else {
            return Err(super::redline::refused("a move to the end of the body"));
        };
        let content = &self.document.body.content;
        let last = content
            .iter()
            .rposition(|block| matches!(block, BodyContent::Paragraph(_)));
        match &content[from] {
            BodyContent::Paragraph(paragraph)
                if paragraph
                    .properties
                    .as_ref()
                    .is_some_and(|properties| properties.sect_pr.is_some()) =>
            {
                return Err(super::redline::refused("the move of a section break"));
            }
            BodyContent::Paragraph(_) if Some(from) == last => {
                return Err(super::redline::refused(
                    "the move of the body's last paragraph",
                ));
            }
            BodyContent::Paragraph(_) => {}
            _ => {
                return Err(super::redline::refused(
                    "the move of a table or a content control",
                ));
            }
        }
        if to == from || to == from + 1 {
            return Ok(());
        }
        if self.block_holds_nested_namespace_owner(&content[from])? {
            return Err(super::redline::refused(
                "the move of a block that declares namespaces of its own",
            ));
        }
        // Each side written, then the ids, once nothing is refused.
        let xml = block_xml(&content[from])?;
        let sides = ["moveFrom", "moveTo"]
            .map(|marker| super::redline::moved_block_xml(&xml, &tracking, marker));
        let [moved_from, moved_to] = sides;
        let (moved_from, moved_to) = (moved_from?, moved_to?);
        let mut give = |written: &str| {
            super::redline::give_ids(written, &tracking, &mut self.identifiers, |_| Ok(()))
        };
        let (moved_from, moved_to) = (give(&moved_from)?, give(&moved_to)?);
        let ranges = self.identifiers.free_revision_ids(2)?;
        self.identifiers.hold_revision_ids(&ranges);
        tracking.record(&ranges);
        let author = quick_xml::escape::escape(tracking.changes.author()).into_owned();
        let date = tracking.changes.timestamp().map_or(String::new(), |date| {
            format!(r#" w:date="{}""#, quick_xml::escape::escape(date))
        });
        let name = format!("move{}", ranges[0]);
        let side = |written: &str, kind: &str, id: i64| -> Result<(BodyContent, BodyContent)> {
            let start = format!(
                r#"<w:{kind}RangeStart w:id="{id}" w:author="{author}"{date} w:name="{name}"/>"#
            );
            // After the paragraph's own properties, which the move's mark gave it.
            let at = super::redline::after_paragraph_properties(written)?;
            let paragraph = format!("{}{start}{}", &written[..at], &written[at..]);
            Ok((
                BodyContent::Paragraph(Box::new(CT_P::from_xml_fragment(paragraph.as_bytes())?)),
                BodyContent::RawXml(Box::new(
                    format!(r#"<w:{kind}RangeEnd xmlns:w="{}" w:id="{id}"/>"#, W_NS).into_bytes(),
                )),
            ))
        };
        let (from_paragraph, from_end) = side(&moved_from, "moveFrom", ranges[0])?;
        let (to_paragraph, to_end) = side(&moved_to, "moveTo", ranges[1])?;
        let content = &mut self.document.body.content;
        content[from] = from_paragraph;
        content.insert(from + 1, from_end);
        let to = if to > from { to + 1 } else { to };
        content.insert(to, to_paragraph);
        content.insert(to + 1, to_end);
        self.invalidate_layout();
        Ok(())
    }

    /// Place `block` at body index `slot`, a block
    /// [`Self::marked_inserted_block`] wrote, where a splice placed its plan.
    #[doc(hidden)]
    pub fn insert_body_block(&mut self, slot: usize, block: BodyContent) {
        self.invalidate_layout();
        self.document.body.content.insert(slot, block);
    }

    /// The body paragraph whose mark the blocks `slot..slot + count`, just
    /// placed, must write as inserted: under a session, the paragraph before
    /// blocks that end the body with a paragraph (Word check W12).
    #[doc(hidden)]
    pub fn mark_before_insertion(&self, slot: usize, count: usize) -> Option<usize> {
        let content = &self.document.body.content;
        (self.tracking.is_some()
            && slot > 0
            && slot + count == content.len()
            && matches!(content.last(), Some(BodyContent::Paragraph(_)))
            && matches!(content.get(slot - 1), Some(BodyContent::Paragraph(_))))
        .then(|| slot - 1)
    }

    /// [`Self::mark_before_insertion`] for a block, a paragraph or not, to
    /// be placed at `slot`.
    #[doc(hidden)]
    pub fn mark_before_placing(&self, slot: usize, paragraph: bool) -> Option<usize> {
        let content = &self.document.body.content;
        (self.tracking.is_some()
            && paragraph
            && slot > 0
            && slot == content.len()
            && matches!(content.get(slot - 1), Some(BodyContent::Paragraph(_))))
        .then(|| slot - 1)
    }

    /// Under a session, body blocks `slot..slot + count`, which a splice
    /// just put there, written as inserted (see
    /// [`Self::marked_inserted_block`]), with the mark before them when
    /// they follow the body's last paragraph.
    #[doc(hidden)]
    pub fn mark_inserted_body_blocks(&mut self, slot: usize, count: usize) -> Result<()> {
        let len = self.document.body.content.len();
        if self.tracking.is_none() || count == 0 || slot + count > len {
            return Ok(());
        }
        let last = slot + count == len;
        for index in slot..slot + count {
            let block = std::mem::replace(
                &mut self.document.body.content[index],
                BodyContent::Paragraph(Box::default()),
            );
            let marked = self.marked_inserted_block(block.clone(), index, last && index == len - 1);
            self.document.body.content[index] = match marked {
                Ok(marked) => marked,
                Err(error) => {
                    self.document.body.content[index] = block;
                    return Err(error);
                }
            };
        }
        if let Some(before) = self.mark_before_insertion(slot, count) {
            let mark = self.marked_paragraph_mark(before)?;
            self.place_marked_mark(before, mark);
        }
        self.invalidate_layout();
        Ok(())
    }

    /// The properties of section `index`, to give
    /// [`Self::redline_section_edit`] once they are edited.
    #[doc(hidden)]
    pub fn section_properties_before_edit(&mut self, index: usize) -> Option<CT_SectPr> {
        self.tracking.as_ref()?;
        self.section_mut(index).map(|section| section.inner.clone())
    }

    /// Under a session, write the edit of section `index` from `before` as a
    /// tracked change, or put `before` back and refuse.
    #[doc(hidden)]
    pub fn redline_section_edit(&mut self, index: usize, before: CT_SectPr) -> Result<()> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(());
        };
        let missing = || Error::Other("section index out of range".to_owned());
        let after = self.section_mut(index).ok_or_else(missing)?.inner.clone();
        if after == before {
            return Ok(());
        }
        let xml = |properties: &CT_SectPr| -> Result<String> {
            let mut written = Vec::new();
            properties.to_xml(&mut quick_xml::Writer::new(&mut written))?;
            let written =
                String::from_utf8(written).map_err(|error| Error::Other(error.to_string()))?;
            // Declared on its root, as a fragment of its own.
            let at = written.find([' ', '>', '/']).unwrap_or(written.len());
            Ok(format!(
                "{} xmlns:w=\"{}\" xmlns:r=\"{}\"{}",
                &written[..at],
                WORD_NAMESPACE,
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
                &written[at..]
            ))
        };
        let tracked = xml(&before).and_then(|old| {
            let new = xml(&after)?;
            let redlined =
                super::redline::redline_section_xml(&old, &new, &tracking, &mut self.identifiers)?;
            Ok(CT_SectPr::from_xml_fragment_checked(redlined.as_bytes())?)
        });
        let section = self.section_mut(index).ok_or_else(missing)?;
        match tracked {
            Ok(tracked) => {
                *section.inner = tracked;
                Ok(())
            }
            Err(error) => {
                *section.inner = before;
                Err(error)
            }
        }
    }
}

/// `block` written alone, with its namespace declarations.
/// Where the first paragraph of `cell` sits, to find the complex fields open
/// where the cell starts; null when the cell opens with no paragraph.
pub(super) fn first_cell_paragraph(cell: &CT_Tc) -> *const oxoffice_docx_oxml::text::CT_P {
    cell.content
        .iter()
        .find_map(|content| match content {
            CellContent::Paragraph(paragraph) => Some(std::ptr::from_ref(paragraph)),
            _ => None,
        })
        .unwrap_or(std::ptr::null())
}

pub(super) fn block_xml(block: &BodyContent) -> Result<String> {
    let fragment = match block {
        BodyContent::Paragraph(paragraph) => ContentFragment::paragraph((**paragraph).clone())?,
        BodyContent::Table(table) => ContentFragment::table((**table).clone())?,
        _ => {
            return Err(super::redline::refused(
                "the insertion of a content control",
            ));
        }
    };
    String::from_utf8(fragment.xml).map_err(|error| Error::Other(error.to_string()))
}

impl Tracking {
    /// The ids the session wrote so far.
    pub(crate) fn ids(&self) -> Vec<i64> {
        self.ids.lock().expect("tracking ids").clone()
    }

    /// Record ids an edit wrote, once each: a debug cross-check that makes
    /// the same edit again on a copy writes the same ones.
    pub(crate) fn record(&self, written: &[i64]) {
        let mut ids = self.ids.lock().expect("tracking ids");
        for id in written {
            if !ids.contains(id) {
                ids.push(*id);
            }
        }
    }

    /// Forget ids of the session's changes a later change of the same owner
    /// replaced, holding the old value they held.
    pub(crate) fn forget(&self, replaced: &[i64]) {
        self.ids
            .lock()
            .expect("tracking ids")
            .retain(|id| !replaced.contains(id));
    }
}

/// A document whose edits are written as tracked changes, made by
/// [`Document::track_changes`].
///
/// It holds the document mutably: while it lives, no call it does not offer,
/// and no handle that edits without marks (such as
/// [`Document::paragraph_mut`]), can reach the document. Each call has the
/// name and the arguments of the [`Document`] call it tracks, and makes the
/// same edit, written as tracked changes by the session's author at its
/// date. An edit the session cannot write as tracked changes yet (such as a
/// citation inserted, or an edit of a table outside the body) is refused and
/// leaves the document as it was.
pub struct TrackedDocument<'a> {
    document: &'a mut Document,
    tracking: Tracking,
}

impl Document {
    /// Write the edits made through the returned session as tracked changes
    /// by `changes`' author, at its date.
    pub fn track_changes(&mut self, changes: &TrackedChanges) -> TrackedDocument<'_> {
        TrackedDocument {
            document: self,
            tracking: Tracking {
                changes: changes.clone(),
                ids: Arc::default(),
                pattern: None,
                note_reference: false,
            },
        }
    }

    /// [`Self::redline_edited_paragraph`] for the paragraph that takes the
    /// reference of a note the edit creates, written as inserted with it.
    pub(crate) fn redline_note_reference(&mut self, before: &CT_P, after: CT_P) -> Result<CT_P> {
        match &self.tracking {
            Some(tracking) => {
                let tracking = Tracking {
                    note_reference: true,
                    ..tracking.clone()
                };
                super::redline::redline_paragraph(before, &after, &tracking, &mut self.identifiers)
            }
            None => Ok(after),
        }
    }

    /// `after`, an edit of paragraph `before`, written as the tracked
    /// changes of the session under way, if any.
    pub(crate) fn redline_edited_paragraph(&mut self, before: &CT_P, after: CT_P) -> Result<CT_P> {
        match &self.tracking {
            Some(tracking) => {
                super::redline::redline_paragraph(before, &after, tracking, &mut self.identifiers)
            }
            None => Ok(after),
        }
    }

    /// Write as tracked changes each body paragraph that differs from the
    /// same one of `before`, the body content before the edit under way.
    pub(crate) fn redline_body(&mut self, before: &[BodyContent]) -> Result<()> {
        let mut content = std::mem::take(&mut self.document.body.content);
        let result = self.redline_blocks(before, &mut content);
        self.document.body.content = content;
        result?;
        self.invalidate_layout();
        Ok(())
    }

    /// Write as tracked changes each paragraph of `after`, body blocks, that
    /// differs from the same one of `before`: the blocks before the edit.
    pub(crate) fn redline_blocks(
        &mut self,
        before: &[BodyContent],
        after: &mut [BodyContent],
    ) -> Result<()> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(());
        };
        let mut originals = Vec::new();
        visit_body_paragraphs(before, false, &mut |paragraph| originals.push(paragraph));
        let identifiers = &mut self.identifiers;
        let mut index = 0;
        let mut failure = None;
        visit_body_paragraphs_mut(after, &mut |paragraph| {
            if failure.is_some() {
                return;
            }
            let Some(original) = originals.get(index) else {
                failure = Some(super::redline::refused("an edit that adds a paragraph"));
                return;
            };
            index += 1;
            if *original != paragraph {
                match super::redline::redline_paragraph(original, paragraph, &tracking, identifiers)
                {
                    Ok(redlined) => *paragraph = redlined,
                    Err(error) => failure = Some(error),
                }
            }
        });
        match failure {
            Some(error) => Err(error),
            None if index != originals.len() => {
                Err(super::redline::refused("an edit that removes a paragraph"))
            }
            None => Ok(()),
        }
    }
}

impl Document {
    /// Write as tracked changes each paragraph of header or footer `after`
    /// that differs from the same one of `before`, the part before the edit
    /// under way. A table or a control of the part that changed is refused.
    pub(crate) fn redline_header_footer(
        &mut self,
        before: &oxoffice_docx_oxml::header_footer::CT_HdrFtr,
        after: &mut oxoffice_docx_oxml::header_footer::CT_HdrFtr,
    ) -> Result<()> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(());
        };
        if before.extra_xml != after.extra_xml || before.paragraphs.len() != after.paragraphs.len()
        {
            return Err(super::redline::refused(
                "a replacement in a header or footer table or control",
            ));
        }
        for (original, paragraph) in before.paragraphs.iter().zip(&mut after.paragraphs) {
            if original != paragraph {
                *paragraph = super::redline::redline_paragraph(
                    original,
                    paragraph,
                    &tracking,
                    &mut self.identifiers,
                )?;
            }
        }
        Ok(())
    }
}

/// Whether the cell story `story` lies in a text box, as a table a text box
/// holds: its owner's ancestors read up to its start.
fn cell_in_text_box(document: &Document, story: &StoryId) -> Result<bool> {
    let (source, owner) = document.story_source_and_owner(story)?;
    let mut reader =
        oxoffice_core::xml_reader::Reader::from_reader(&source.xml[..owner.full.start]);
    let mut open = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => open.push(element.local_name().as_ref() == b"txbxContent"),
            Ok(Event::End(_)) => {
                open.pop();
            }
            Ok(Event::Eof) => return Ok(open.contains(&true)),
            Ok(_) => {}
            Err(error) => return Err(Error::Other(format!("cell story XML: {error}"))),
        }
    }
}

impl TrackedDocument<'_> {
    /// Who and when the session's revisions are by.
    pub fn changes(&self) -> &TrackedChanges {
        &self.tracking.changes
    }

    /// The ids of the revisions this session wrote, in the order it wrote
    /// them.
    pub fn revision_ids(&self) -> Vec<i64> {
        self.tracking.ids()
    }

    /// The document, to read.
    pub fn document(&self) -> &Document {
        self.document
    }

    fn run<T>(&mut self, call: impl FnOnce(&mut Document) -> Result<T>) -> Result<T> {
        /// Puts back the document's session when the call returns or
        /// unwinds, so that a panic leaves no session behind.
        struct Held<'a> {
            document: &'a mut Document,
            tracking: Option<Tracking>,
        }
        impl Drop for Held<'_> {
            fn drop(&mut self) {
                self.document.tracking = self.tracking.take();
            }
        }
        let written = self.tracking.ids().len();
        let tracking = self.document.tracking.replace(self.tracking.clone());
        let held = Held {
            document: self.document,
            tracking,
        };
        let result = call(held.document);
        drop(held);
        match &result {
            Err(_) => self.forget_since(written),
            Ok(_) => self.keep_since(written),
        }
        result
    }

    /// Note in the document the revisions a call wrote from the session's
    /// `written`-th id on, which a save dates in UTC and whose author it
    /// lists (see `finish_written_revisions`).
    fn keep_since(&mut self, written: usize) {
        let ids = self.tracking.ids();
        let author = self.tracking.changes.author().to_owned();
        self.document
            .written_revisions
            .extend(ids.iter().skip(written).map(|&id| (id, author.clone())));
    }

    /// [`Self::run`] for a call that refuses with `Ok(Err(_))`: that refusal
    /// too leaves the document as it was, and so the session's ids.
    fn run_refusable<T, E>(
        &mut self,
        call: impl FnOnce(&mut Document) -> Result<std::result::Result<T, E>>,
    ) -> Result<std::result::Result<T, E>> {
        let written = self.tracking.ids().len();
        let result = self.run(call);
        if matches!(result, Ok(Err(_))) {
            self.forget_since(written);
        }
        result
    }

    /// Forget the ids recorded after the first `written`: the revisions
    /// that took them were never kept.
    fn forget_since(&self, written: usize) {
        self.tracking
            .ids
            .lock()
            .expect("tracking ids")
            .truncate(written);
    }

    /// [`Document::edit_story_paragraph`]: `edit` on the paragraph at
    /// `location`, in any story, written as tracked changes.
    pub fn edit_paragraph<T>(
        &mut self,
        location: &ContentLocation,
        edit: impl FnOnce(&mut Paragraph<'_>) -> Result<T>,
    ) -> Result<T> {
        self.run(|document| document.edit_story_paragraph(location, edit))
    }

    /// `edit` on body paragraph `index`, counted as [`Document::paragraph`]
    /// counts it, written as tracked changes.
    pub fn edit_body_paragraph<T>(
        &mut self,
        index: usize,
        edit: impl FnOnce(&mut Paragraph<'_>) -> Result<T>,
    ) -> Result<T> {
        self.run(|document| {
            let before = document
                .paragraph(index)
                .ok_or_else(|| Error::Other("paragraph index out of range".to_owned()))?
                .inner
                .clone();
            let mut after = before.clone();
            let value = edit(&mut Paragraph { inner: &mut after })?;
            document.localize_run_styles(&mut after);
            let redlined = document.redline_edited_paragraph(&before, after)?;
            *document
                .paragraph_mut(index)
                .expect("the paragraph was just read")
                .inner = redlined;
            Ok(value)
        })
    }

    /// [`Document::edit_cell_paragraph`], written as tracked changes.
    pub fn edit_cell_paragraph<T>(
        &mut self,
        table: usize,
        row: usize,
        cell: usize,
        paragraph: usize,
        edit: impl FnOnce(&mut Paragraph<'_>) -> Result<T>,
    ) -> Result<T> {
        self.run(|document| document.edit_cell_paragraph(table, row, cell, paragraph, edit))
    }

    /// [`Document::set_story_text`], written as tracked changes: the same
    /// edit, the first run's formatting kept, then its redline.
    pub fn set_story_text(&mut self, location: &ContentLocation, value: &str) -> Result<()> {
        self.run(|document| document.set_story_text(location, value))
    }

    /// [`Document::insert_paragraph`] written as an insertion, as Word writes
    /// it: the body index of the new paragraph.
    pub fn insert_paragraph(&mut self, index: usize, text: &str) -> Result<usize> {
        self.run(|document| {
            if index > document.content_count() {
                return Err(Error::Other("body index out of range".to_owned()));
            }
            let slot = document.block_insertion_index(index);
            let paragraph = Document::detached_text_paragraph(text);
            document.insert_tracked_block(slot, BodyContent::Paragraph(Box::new(paragraph)))?;
            Ok(slot)
        })
    }

    /// [`Document::add_paragraph`] written as an insertion: the body index
    /// of the new paragraph.
    pub fn add_paragraph(&mut self, text: &str) -> Result<usize> {
        self.run(|document| {
            let slot = document.content_count();
            let paragraph = Document::detached_text_paragraph(text);
            document.insert_tracked_block(slot, BodyContent::Paragraph(Box::new(paragraph)))?;
            Ok(slot)
        })
    }

    /// [`Document::move_content`] written as a move, in Word's shape (Word
    /// check W7).
    pub fn move_content(
        &mut self,
        source: &ContentLocation,
        destination: &ContentLocation,
    ) -> Result<()> {
        self.run(|document| document.move_content_tracked(source, destination))
    }

    /// [`Document::remove_content_range`] written as a deletion, as Word
    /// writes it: the blocks stay, marked removed.
    pub fn remove_content_range(&mut self, start: usize, end: usize) -> Result<()> {
        self.run(|document| document.mark_removed_body_blocks(start, end).map(|_| ()))
    }

    /// [`Document::insert_table`] written as an insertion, each row marked:
    /// the body index of the new table.
    pub fn insert_table(&mut self, index: usize, rows: usize, cols: usize) -> Result<usize> {
        self.run(|document| {
            if index > document.content_count() {
                return Err(Error::Other("body index out of range".to_owned()));
            }
            let slot = document.block_insertion_index(index);
            let table = Document::detached_table(rows, cols);
            document.insert_tracked_block(slot, BodyContent::Table(Box::new(table)))?;
            Ok(slot)
        })
    }

    /// [`Document::try_replace_text`], written as tracked changes as Word's
    /// tracked Replace All writes them: each whole match deleted and its
    /// whole value inserted. A value equal to its match counts, as in the
    /// untracked call, and writes nothing. A match in a text box, in a
    /// header or footer table or control, or one with a bookmark edge inside
    /// it, refuses the call.
    pub fn try_replace_text(&mut self, placeholder: &str, replacement: &str) -> Result<usize> {
        self.run(|document| document.try_replace_text(placeholder, replacement))
    }

    /// [`Document::try_replace_text_at`] on a paragraph, written as tracked
    /// changes as [`Self::try_replace_text`] writes them. A table or a block
    /// control as the location, or a text box paragraph, is refused.
    pub fn try_replace_text_at(
        &mut self,
        location: &ContentLocation,
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<std::result::Result<usize, ReplacementCountMismatch>> {
        self.run_refusable(|document| {
            document.try_replace_text_at(location, placeholder, replacement, expected)
        })
    }

    /// [`Document::try_replace_all_checked`], written as tracked changes.
    pub fn try_replace_all_checked(
        &mut self,
        pairs: &[(&str, &str, Option<usize>)],
        options: ReplaceOptions,
    ) -> Result<std::result::Result<ReplacementReport, ReplacementRefusal>> {
        self.run_refusable(|document| document.try_replace_all_checked(pairs, options))
    }

    /// [`Document::try_replace_all_regex_checked`], written as tracked
    /// changes.
    pub fn try_replace_all_regex_checked(
        &mut self,
        pairs: &[(&str, &str, Option<usize>)],
        options: ReplaceOptions,
    ) -> Result<std::result::Result<ReplacementReport, ReplacementRefusal>> {
        self.run_refusable(|document| document.try_replace_all_regex_checked(pairs, options))
    }

    /// [`Document::try_replace_all_regex_expected`], written as tracked
    /// changes.
    pub fn try_replace_all_regex_expected(
        &mut self,
        pairs: &[(&str, &str, Option<usize>)],
    ) -> Result<std::result::Result<Vec<usize>, ReplacementCountMismatch>> {
        self.run_refusable(|document| document.try_replace_all_regex_expected(pairs))
    }
}

/// A tracked changes session held across calls, for the Python binding: a
/// handle on the session a document runs its edits in.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct TrackedSession(Tracking);

impl TrackedSession {
    pub fn changes(&self) -> &TrackedChanges {
        &self.0.changes
    }

    /// The ids of the revisions the session wrote that `document` holds, in
    /// the order the session wrote them, read from the document's parts: an
    /// edit refused after its revisions took ids, on a copy it dropped or in
    /// place before it put the paragraph back, leaves none.
    pub fn revision_ids(&self, document: &Document) -> Result<Vec<i64>> {
        let ids = self.0.ids();
        if ids.is_empty() {
            return Ok(ids);
        }
        let mut staged = document.clone_for_staging();
        staged.prepare_staged_package()?;
        let held = DocumentIdentifiers::scan(&staged.package)?.revision_ids;
        Ok(ids.into_iter().filter(|id| held.contains(id)).collect())
    }

    /// Whether `other` is a handle on the same session.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0.ids, &other.0.ids)
    }
}

impl Document {
    /// Run every later edit of the paragraph routes and of replacement in a
    /// tracked changes session by `changes`, until
    /// [`Self::stop_tracked_changes`]. Refused while one runs.
    #[doc(hidden)]
    pub fn start_tracked_changes(&mut self, changes: &TrackedChanges) -> Result<TrackedSession> {
        if self.tracking.is_some() {
            return Err(Error::Other(
                "tracked changes are already on: stop them before starting others".to_owned(),
            ));
        }
        let tracking = Tracking {
            changes: changes.clone(),
            ids: Arc::default(),
            pattern: None,
            note_reference: false,
        };
        self.tracking = Some(tracking.clone());
        Ok(TrackedSession(tracking))
    }

    /// End the session [`Self::start_tracked_changes`] started, if one runs.
    /// The session keeps the ids of the revisions the document holds: those
    /// a refused call took on a copy it dropped go, so that a later session
    /// that takes them again does not lend them to this one.
    #[doc(hidden)]
    pub fn stop_tracked_changes(&mut self) -> Option<TrackedSession> {
        let session = TrackedSession(self.tracking.clone()?);
        if let Ok(held) = session.revision_ids(self) {
            // A save dates them in UTC and lists their author (see
            // `finish_written_revisions`).
            let author = session.0.changes.author();
            self.written_revisions
                .extend(held.iter().map(|&id| (id, author.to_owned())));
            *session.0.ids.lock().expect("tracking ids") = held;
        }
        self.tracking = None;
        Some(session)
    }

    /// The session the document's edits run in, if one runs.
    #[doc(hidden)]
    pub fn tracked_session(&self) -> Option<TrackedSession> {
        self.tracking.clone().map(TrackedSession)
    }

    /// Whether a tracked changes session runs.
    #[doc(hidden)]
    pub fn tracks_changes(&self) -> bool {
        self.tracking.is_some()
    }

    /// Refuse `call`, an edit no tracked changes session records yet, while
    /// one runs: the error a session's refused call raises.
    #[doc(hidden)]
    pub fn refuse_under_tracked_changes(&self, call: &str) -> Result<()> {
        match self.tracking {
            Some(_) => Err(Error::Other(format!(
                "{call} is not recorded as a tracked change yet: end the tracked changes to make it"
            ))),
            None => Ok(()),
        }
    }

    /// `edit` on body paragraph `index`, as [`Self::paragraph_mut`] reaches
    /// it, written as tracked changes when a session runs.
    #[doc(hidden)]
    pub fn edit_paragraph_mut<T>(
        &mut self,
        index: usize,
        edit: impl FnOnce(&mut Paragraph<'_>) -> Result<T>,
    ) -> Result<T> {
        let missing = || Error::Other("paragraph index out of range".to_owned());
        if self.tracking.is_none() {
            return edit(&mut self.paragraph_mut(index).ok_or_else(missing)?);
        }
        let before = self.paragraph(index).ok_or_else(missing)?.inner.clone();
        let mut after = before.clone();
        let value = edit(&mut Paragraph { inner: &mut after })?;
        self.localize_run_styles(&mut after);
        let redlined = self.redline_edited_paragraph(&before, after)?;
        *self.paragraph_mut(index).ok_or_else(missing)?.inner = redlined;
        Ok(value)
    }
}

/// The local name of the element `raw` is written as.
fn raw_local_name(raw: &[u8]) -> Option<&str> {
    let tag = oxoffice_core::xml_element::start_tag(raw).ok()?;
    let name = std::str::from_utf8(raw.get(1..1 + tag.name.len())?).ok()?;
    name.rsplit(':').next()
}
