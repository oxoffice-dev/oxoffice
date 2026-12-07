//! Edits of a direct body table and of its cells, in place: rows, columns
//! and merges, the text, paragraphs, nested tables and pictures of a cell,
//! and the element XML of a table or of a cell.
//!
//! See `specs/2026-11-24-staged-edits-in-place.md`. Each route changes the
//! one direct body block that holds the table, under a
//! `BodyBlocks { slot, count: 1 }` unit, and the parts and ids it reserves:
//! nothing is staged, saved or reopened. A table of a content control, of
//! another table or of another story, a body whose save is known to fail and
//! an edit that would remove a comment, note or bookmark marker answer
//! `Ok(None)` and change nothing: the caller keeps the staged route, which
//! debug builds also run as the oracle of every other answer.

use oxoffice_docx_oxml::table::CellContent;

use super::element_routes_in_place::same_element_identities;
use super::fragment_checks::{
    WordXmlOwner, physical_table_cell_owner, validate_element_owner_relationships_in_checked_story,
};
use super::story_text::bookmark_marker_spans;
use super::tables::{insert_checked_column, split_logical_cell, take_table_row};
use super::*;

/// What an edit of a direct body table came to.
enum TableEdit<T> {
    /// Made: the answer of the staged route.
    Made(T),
    /// The answer of the staged route, which changes nothing: what the edit
    /// changed is undone.
    Unchanged(T),
    /// Left to the staged route: what the edit changed is undone.
    Staged,
}

/// The direct body block that holds the edited table, as it was before the
/// edit.
struct EditedTable {
    slot: usize,
    /// The block written alone under the root of the main part.
    xml: Vec<u8>,
}

impl EditedTable {
    fn names(&self, word: &[u8]) -> bool {
        holds(&self.xml, word)
    }
}

fn holds(xml: &[u8], word: &[u8]) -> bool {
    xml.windows(word.len()).any(|window| window == word)
}

/// The markers of a block that something outside it can name: the comment
/// markers, the bookmark markers and the note references.
#[derive(Default)]
struct OwnedMarkers {
    comments: HashMap<(i32, usize), usize>,
    bookmarks: HashMap<(bool, String), usize>,
    notes: content::NoteReferenceIds,
}

impl OwnedMarkers {
    /// The markers of `xml`, a block written alone; `None` for XML these
    /// scans do not read.
    fn of(xml: &[u8]) -> Option<Self> {
        let mut markers = Self::default();
        if holds(xml, b"comment") {
            for marker in crate::comments::comment_source_markers(xml).ok()? {
                *markers
                    .comments
                    .entry((marker.id, marker.family))
                    .or_default() += 1;
            }
        }
        if holds(xml, b"bookmark") {
            for marker in bookmark_marker_spans(xml).ok()? {
                *markers
                    .bookmarks
                    .entry((marker.start, marker.id))
                    .or_default() += 1;
            }
        }
        if holds(xml, b"noteReference") {
            markers.notes = content::note_reference_ids_in(xml).ok()?;
        }
        Some(markers)
    }

    /// Whether `after` holds every marker of `self`, each at least as often.
    fn kept_in(&self, after: &Self) -> bool {
        fn counted<K: std::hash::Hash + Eq>(
            before: &HashMap<K, usize>,
            after: &HashMap<K, usize>,
        ) -> bool {
            before
                .iter()
                .all(|(marker, count)| after.get(marker).is_some_and(|after| after >= count))
        }
        counted(&self.comments, &after.comments)
            && counted(&self.bookmarks, &after.bookmarks)
            && self.notes.footnotes.is_subset(&after.notes.footnotes)
            && self.notes.endnotes.is_subset(&after.notes.endnotes)
    }
}

/// The cell `(row, cell)` of `table`, counted as [`TableRef::cell`] counts
/// cells.
fn checked_cell(table: &mut CT_Tbl, row: usize, cell: usize) -> Result<&mut CT_Tc> {
    crate::table::table_cell_mut(table, row, cell)
        .ok_or_else(|| Error::Other(format!("cell {row}:{cell} is out of range")))
}

impl Document {
    /// Run `edit` on body table `table`, counted as [`Self::table`] counts
    /// tables, when it is a direct body block. `None`, changing nothing, for
    /// any other table, a body whose save is known to fail, a block that
    /// holds an element declaring its own namespaces, a table that does not
    /// write after the edit, and an edit that leaves fewer comment, bookmark
    /// or note markers than it found: the staged route reads the rest of the
    /// package for those. Only the table is read and written.
    fn edit_direct_table<T>(
        &mut self,
        table: usize,
        edit: impl FnOnce(&mut Self, &EditedTable) -> Result<TableEdit<T>>,
    ) -> Result<Option<T>> {
        let Some(slot) = self.content_index_of_table(table) else {
            return Ok(None);
        };
        if self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let block = &self.document.body.content[slot];
        if self.block_holds_nested_namespace_owner(block)? {
            return Ok(None);
        }
        let Ok(xml) = self.document.standalone_body_item_xml(block) else {
            return Ok(None);
        };
        let Some(markers) = OwnedMarkers::of(&xml) else {
            return Ok(None);
        };
        let edited = EditedTable { slot, xml };
        let savable_before = self.body_known_savable();
        let mut undone = None;
        let made = self.edit_in_place(&[EditUnit::BodyBlocks { slot, count: 1 }], |document| {
            let value = match edit(document, &edited)? {
                TableEdit::Made(value) => value,
                TableEdit::Unchanged(value) => {
                    undone = Some(Some(value));
                    return Err(Error::Other("the table edit changes nothing".to_owned()));
                }
                TableEdit::Staged => {
                    undone = Some(None);
                    return Err(Error::Other("the table edit is staged".to_owned()));
                }
            };
            document.invalidate_layout();
            let kept = document
                .document
                .standalone_body_item_xml(&document.document.body.content[slot])
                .ok()
                .and_then(|xml| OwnedMarkers::of(&xml))
                .is_some_and(|after| markers.kept_in(&after));
            if !kept {
                undone = Some(None);
                return Err(Error::Other("the table edit is staged".to_owned()));
            }
            Ok(value)
        });
        if let Some(undone) = undone {
            return Ok(undone);
        }
        let value = made?;
        if self.take_last_edit_changed() {
            self.keep_body_savable_after_typed_insert(slot, savable_before);
        }
        Ok(Some(value))
    }

    /// [`Self::edit_direct_table`], which `staged`, the staged route, proves
    /// in debug builds.
    fn edit_direct_table_as_staged<T: Clone + PartialEq + std::fmt::Debug>(
        &mut self,
        table: usize,
        edit: impl FnOnce(&mut Self, &EditedTable) -> Result<TableEdit<T>>,
        #[cfg_attr(not(debug_assertions), allow(unused_variables))] staged: impl FnOnce(
            &mut Self,
        )
            -> Result<T>,
    ) -> Result<Option<T>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.edit_direct_table(table, edit);
        #[cfg(debug_assertions)]
        self.assert_block_route_matches_staged(before, &result, true, Clone::clone, staged);
        result
    }

    /// Append an empty row to body table `table` in place, written as
    /// inserted under a session: `Some` holds the row's index.
    #[doc(hidden)]
    pub fn add_table_row_in_block(&mut self, table: usize) -> Result<Option<usize>> {
        self.edit_direct_table_as_staged(
            table,
            |document, _| {
                let mut edited = document.checked_table_mut(table)?;
                let row = edited.row_count();
                edited.add_row()?;
                document.mark_body_table_row(table, row, false)?;
                Ok(TableEdit::Made(row))
            },
            |staged| {
                let row = staged.add_empty_table_row(table)?;
                staged.mark_body_table_row(table, row, false)?;
                Ok(row)
            },
        )
    }

    /// [`Self::clone_table_row`] on body table `table` in place, the copy
    /// written as inserted under a session.
    #[doc(hidden)]
    pub fn clone_table_row_in_block(
        &mut self,
        table: usize,
        source: usize,
        insert_at: usize,
    ) -> Result<Option<usize>> {
        self.edit_direct_table_as_staged(
            table,
            |document, _| {
                document.copy_table_row(table, source, insert_at)?;
                document.mark_body_table_row(table, insert_at, false)?;
                Ok(TableEdit::Made(insert_at))
            },
            |staged| {
                let row = staged.clone_table_row(table, source, insert_at)?;
                staged.mark_body_table_row(table, row, false)?;
                Ok(row)
            },
        )
    }

    /// [`Self::remove_table_row`] on body table `table` in place. Under a
    /// session the row stays, written as removed.
    #[doc(hidden)]
    pub fn remove_table_row_in_block(&mut self, table: usize, row: usize) -> Result<Option<()>> {
        let tracked = self.tracking.is_some();
        self.edit_direct_table_as_staged(
            table,
            |document, _| {
                if tracked {
                    document.mark_body_table_row(table, row, true)?;
                } else {
                    take_table_row(document.checked_table_mut(table)?.inner, row)?;
                }
                Ok(TableEdit::Made(()))
            },
            |staged| match tracked {
                true => staged.mark_body_table_row(table, row, true),
                false => staged.remove_table_row(table, row).map(|_| ()),
            },
        )
    }

    /// [`Self::insert_table_column`] on body table `table` in place. `None`
    /// under a session.
    #[doc(hidden)]
    pub fn insert_table_column_in_block(
        &mut self,
        table: usize,
        index: usize,
        before: bool,
    ) -> Result<Option<()>> {
        if self.tracking.is_some() {
            return Ok(None);
        }
        self.edit_direct_table_as_staged(
            table,
            |document, _| {
                insert_checked_column(&mut document.checked_table_mut(table)?, index, before)?;
                Ok(TableEdit::Made(()))
            },
            |staged| staged.insert_table_column(table, index, before),
        )
    }

    /// [`Self::delete_table_column`] on body table `table` in place. `None`
    /// under a session, and for a table that holds a bookmark marker, whose
    /// column range or other end the staged route settles.
    #[doc(hidden)]
    pub fn delete_table_column_in_block(
        &mut self,
        table: usize,
        index: usize,
    ) -> Result<Option<()>> {
        if self.tracking.is_some() {
            return Ok(None);
        }
        self.edit_direct_table_as_staged(
            table,
            |document, edited| {
                if edited.names(b"bookmark") {
                    return Ok(TableEdit::Staged);
                }
                crate::table::remove_grid_column(document.checked_table_mut(table)?.inner, index)?;
                Ok(TableEdit::Made(()))
            },
            |staged| staged.delete_table_column(table, index),
        )
    }

    /// Set the grid span of cell `(row, cell)` of body table `table` in
    /// place, as [`crate::Table::set_cell_grid_span_checked`] sets it.
    /// `None` under a session.
    #[doc(hidden)]
    pub fn set_table_cell_grid_span_in_block(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        span: Option<u32>,
    ) -> Result<Option<()>> {
        if self.tracking.is_some() {
            return Ok(None);
        }
        let set = |document: &mut Self| {
            document
                .checked_table_mut(table)?
                .set_cell_grid_span_checked(row, cell, span)
        };
        self.edit_direct_table_as_staged(
            table,
            |document, _| set(document).map(TableEdit::Made),
            set,
        )
    }

    /// Merge the cells `from` to `to` of body table `table` in place, as
    /// [`crate::Table::merge_cells`] merges them: `Some` holds the merged
    /// cell's row and cell. `None` under a session and for a table that
    /// holds section properties, which the staged route answers.
    #[doc(hidden)]
    pub fn merge_table_cells_in_block(
        &mut self,
        table: usize,
        from: (usize, usize),
        to: (usize, usize),
    ) -> Result<Option<(usize, usize)>> {
        if self.tracking.is_some() {
            return Ok(None);
        }
        self.edit_direct_table_as_staged(
            table,
            |document, edited| {
                if edited.names(b"sectPr") {
                    return Ok(TableEdit::Staged);
                }
                let merged = document.checked_table_mut(table)?.merge_cells(from, to)?;
                Ok(TableEdit::Made(merged))
            },
            |staged| {
                // `edit_story_table` refuses a table that names a
                // relationship (a link, a picture), which stays in its part.
                let mut candidate = staged.clone_for_staging();
                let merged = candidate.checked_table_mut(table)?.merge_cells(from, to)?;
                let reopened = candidate.prepare_and_reopen_staged()?;
                staged.commit_staged_mutation(reopened);
                Ok(merged)
            },
        )
    }

    /// [`Self::split_table_cell`] on body table `table` in place. `None`
    /// under a session.
    #[doc(hidden)]
    pub fn split_table_cell_in_block(
        &mut self,
        table: usize,
        row: usize,
        logical_column: usize,
    ) -> Result<Option<bool>> {
        if self.tracking.is_some() {
            return Ok(None);
        }
        self.edit_direct_table_as_staged(
            table,
            |document, _| {
                Ok(
                    match split_logical_cell(
                        &mut document.checked_table_mut(table)?,
                        row,
                        logical_column,
                    )? {
                        true => TableEdit::Made(true),
                        false => TableEdit::Unchanged(false),
                    },
                )
            },
            |staged| staged.split_table_cell(table, row, logical_column),
        )
    }

    /// [`Self::try_set_cell_text`] on body table `table` in place, written
    /// as tracked changes under a session.
    #[doc(hidden)]
    pub fn set_cell_text_in_block(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        text: &str,
    ) -> Result<Option<()>> {
        self.edit_direct_table_as_staged(
            table,
            |document, _| {
                if document.tracking.is_none() {
                    let cell = checked_cell(document.checked_table_mut(table)?.inner, row, cell)?;
                    crate::table::Cell { inner: cell }.try_set_text(text)?;
                    return Ok(TableEdit::Made(()));
                }
                let before =
                    checked_cell(document.checked_table_mut(table)?.inner, row, cell)?.clone();
                let after = document.cell_text_redlined(&before, text)?;
                *checked_cell(document.checked_table_mut(table)?.inner, row, cell)? = after;
                Ok(TableEdit::Made(()))
            },
            |staged| staged.try_set_cell_text(table, row, cell, text),
        )
    }

    /// Append a paragraph to cell `(row, cell)` of body table `table` in
    /// place, written as inserted under a session: `Some` holds the
    /// paragraph's index in the cell.
    #[doc(hidden)]
    pub fn add_cell_paragraph_in_block(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        text: &str,
    ) -> Result<Option<usize>> {
        self.add_cell_blocks_in_block(table, (row, cell), 1, |mut cell| {
            let paragraph = cell.paragraph_count();
            cell.add_paragraph(text);
            Ok(paragraph)
        })
    }

    /// Append a nested table, and the paragraph that ends the cell after it,
    /// to cell `(row, cell)` of body table `table` in place, written as
    /// inserted under a session.
    #[doc(hidden)]
    pub fn add_cell_table_in_block(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        rows: usize,
        cols: usize,
    ) -> Result<Option<()>> {
        self.add_cell_blocks_in_block(table, (row, cell), 2, |mut cell| {
            cell.add_table_checked(rows, cols).map(|_| ())
        })
    }

    /// Append `count` blocks to cell `(row, cell)` of body table `table`
    /// with `add`, written as inserted under a session.
    fn add_cell_blocks_in_block<T: Clone + PartialEq + std::fmt::Debug>(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        count: usize,
        add: impl Fn(crate::table::Cell<'_>) -> Result<T>,
    ) -> Result<Option<T>> {
        let added = |document: &mut Self| {
            let cell = checked_cell(document.checked_table_mut(table)?.inner, row, cell)?;
            add(crate::table::Cell { inner: cell })
        };
        self.edit_direct_table_as_staged(
            table,
            |document, _| {
                let value = added(document)?;
                if document.tracking.is_none() {
                    return Ok(TableEdit::Made(value));
                }
                let after =
                    checked_cell(document.checked_table_mut(table)?.inner, row, cell)?.clone();
                let Some(marked) = document.cell_insertion_marked(after, count)? else {
                    return Ok(TableEdit::Staged);
                };
                *checked_cell(document.checked_table_mut(table)?.inner, row, cell)? = marked;
                Ok(TableEdit::Made(value))
            },
            |staged| {
                let value = added(staged)?;
                if staged.tracks_changes() {
                    let enclosing = staged.direct_table_location(table)?;
                    let story = staged.story_table_cell(&enclosing, row, cell)?;
                    let start = staged
                        .story_items(&story)?
                        .len()
                        .checked_sub(count)
                        .ok_or_else(|| Error::Other("the cell lost its blocks".to_owned()))?;
                    staged.mark_story_insertion(
                        &ContentLocation::new(story, StoryItemKind::Paragraph, vec![start]),
                        count,
                    )?;
                }
                Ok(value)
            },
        )
    }

    /// [`Self::replace_table_xml`] on body table `table` in place:
    /// `Some(changed)`. `None` under a session, and when the replacement
    /// changes a comment or bookmark marker, drops a note reference, writes
    /// an id the table did not hold or does not read back as it writes.
    #[doc(hidden)]
    pub fn replace_table_xml_in_block(&mut self, table: usize, xml: &str) -> Result<Option<bool>> {
        self.replace_direct_table_xml(
            table,
            |document, slot, source| {
                let scope = story_namespace_scope_at(&source.xml, source.item.start)?;
                let current =
                    close_content_fragment_namespaces(&source.xml[source.item.clone()], &scope)?;
                if current == xml.as_bytes() {
                    return Ok(Some(false));
                }
                let replacement = CT_Tbl::from_xml_fragment_checked(xml.as_bytes())?;
                let story = StoryId::new(StoryKind::Body, document.doc_part_name.clone(), 0);
                validate_element_owner_relationships_in_checked_story(
                    document,
                    &story,
                    WordXmlOwner::Table(&replacement),
                )?;
                let fragment = ContentFragment {
                    kind: StoryItemKind::Table,
                    xml: xml.as_bytes().to_vec(),
                    namespace_scope: BTreeMap::new(),
                    source_part_name: Some(story.part_name.clone()),
                    source_story_kind: Some(story.kind),
                    source_owner_index: Some(story.owner_index),
                    relationships: Vec::new(),
                    markers: FragmentMarkers::default(),
                };
                document.swap_checked_item_in_block(&story, slot, source, &current, fragment)
            },
            |staged| {
                let location = staged.direct_table_location(table)?;
                staged.replace_table_xml(&location, xml)
            },
        )
    }

    /// [`Self::replace_cell_xml`] on cell `(row, cell)` of body table
    /// `table` in place, with the `None` cases of
    /// [`Self::replace_table_xml_in_block`], and `None` when either XML holds
    /// section properties.
    #[doc(hidden)]
    pub fn replace_cell_xml_in_block(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        xml: &str,
    ) -> Result<Option<bool>> {
        self.replace_direct_table_xml(
            table,
            |document, slot, source| {
                let owner = physical_table_cell_owner(
                    &source.xml,
                    StoryKind::Body,
                    &source.span,
                    row,
                    cell,
                )?;
                let scope = story_namespace_scope_at(&source.xml, owner.full.start)?;
                let original = &source.xml[owner.full.clone()];
                let current = close_content_fragment_namespaces(original, &scope)?;
                if current == xml.as_bytes() {
                    return Ok(Some(false));
                }
                let replacement = CT_Tc::from_xml_fragment_checked(xml.as_bytes())?;
                if replacement.content.is_empty() {
                    return Err(Error::Other(
                        "element XML cell requires modeled block content".into(),
                    ));
                }
                validate_element_owner_relationships_in_checked_story(
                    document,
                    &StoryId::new(
                        StoryKind::TableCell,
                        document.doc_part_name.clone(),
                        owner.owner_index,
                    ),
                    WordXmlOwner::Cell(&replacement),
                )?;
                if holds(original, b"sectPr")
                    || holds(xml.as_bytes(), b"sectPr")
                    || !same_element_identities(&current, xml.as_bytes())
                {
                    return Ok(None);
                }
                let written = close_content_fragment_namespaces(xml.as_bytes(), &scope)?;
                let written = without_inherited_root_declarations(original, written, &scope);
                let mut updated = source.xml.clone();
                updated.splice(owner.full, written);
                let Some(edited) = document.edited_block(source, &updated)? else {
                    return Ok(None);
                };
                if let BodyContent::Table(table) = &edited.block {
                    validate_table_topology(table)?;
                }
                document.swap_edited_block(slot, edited).map(Some)
            },
            |staged| {
                let location = staged.direct_table_location(table)?;
                staged.replace_cell_xml(&location, row, cell, xml)
            },
        )
    }

    /// Run `replace` on the direct body table `table` written alone, when it
    /// is one; the staged route, `staged`, proves it in debug builds. `None`
    /// under a session, as [`Self::edit_direct_table`] otherwise answers it.
    fn replace_direct_table_xml(
        &mut self,
        table: usize,
        replace: impl FnOnce(&mut Self, usize, &BodyBlockItem) -> Result<Option<bool>>,
        #[cfg_attr(not(debug_assertions), allow(unused_variables))] staged: impl FnOnce(
            &mut Self,
        )
            -> Result<()>,
    ) -> Result<Option<bool>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = match self.direct_table_item(table)? {
            Some((slot, source)) => replace(self, slot, &source),
            None => Ok(None),
        };
        #[cfg(debug_assertions)]
        self.assert_block_route_matches_staged(before, &result, true, |_| (), staged);
        result
    }

    /// The slot of body table `table` and the table written alone, outside a
    /// session, when it is a direct body block an edit in place can write.
    fn direct_table_item(&self, table: usize) -> Result<Option<(usize, BodyBlockItem)>> {
        if self.tracking.is_some() {
            return Ok(None);
        }
        let Some(slot) = self.content_index_of_table(table) else {
            return Ok(None);
        };
        if self.block_holds_nested_namespace_owner(&self.document.body.content[slot])? {
            return Ok(None);
        }
        let item = self.body_block_item(slot, (StoryKind::Body, 0), 0, StoryItemKind::Table)?;
        Ok(item.map(|item| (slot, item)))
    }

    /// The location of direct body table `table`, for the staged routes.
    fn direct_table_location(&self, table: usize) -> Result<ContentLocation> {
        self.content_index_of_table(table)
            .map(|slot| self.direct_body_item_location(slot))
            .transpose()?
            .flatten()
            .ok_or_else(|| Error::Other(format!("table index {table} is out of range")))
    }

    /// Replace `placeholder` in cell `(row, cell)` of body table `table` and
    /// its nested content in place, as [`Self::try_replace_text_in_cell`]
    /// replaces it, written as tracked changes under a session. `None` for a
    /// table that holds alternate content, whose copies the staged route
    /// pairs, and for a replacement that does not read back as it writes.
    #[doc(hidden)]
    pub fn replace_cell_text_in_block(
        &mut self,
        table: usize,
        cell: (usize, usize),
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<Option<std::result::Result<usize, ReplacementCountMismatch>>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = match self.tracking {
            Some(_) => {
                self.replace_cell_text_tracked(table, cell, placeholder, replacement, expected)
            }
            None => {
                self.replace_cell_text_untracked(table, cell, placeholder, replacement, expected)
            }
        };
        #[cfg(debug_assertions)]
        self.assert_block_route_matches_staged(before, &result, true, Clone::clone, |staged| {
            staged.try_replace_text_in_cell_staged(
                (table, cell.0, cell.1),
                None,
                placeholder,
                replacement,
                expected,
            )
        });
        result
    }

    fn replace_cell_text_tracked(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<Option<std::result::Result<usize, ReplacementCountMismatch>>> {
        self.edit_direct_table(table, |document, _| {
            let before = checked_cell(document.checked_table_mut(table)?.inner, row, cell)?;
            let first = tracked::first_cell_paragraph(before);
            let before = before.clone();
            let open = document.open_fields_before_body_paragraph(first);
            let (found, after) = document.cell_replacement_redlined(
                &before,
                None,
                placeholder,
                replacement,
                open,
            )?;
            Ok(match expected {
                Some(expected) if expected != found => TableEdit::Unchanged(Err(
                    ReplacementCountMismatch::in_item(placeholder, expected, found),
                )),
                _ if found == 0 => TableEdit::Unchanged(Ok(0)),
                _ => {
                    *checked_cell(document.checked_table_mut(table)?.inner, row, cell)? = after;
                    TableEdit::Made(Ok(found))
                }
            })
        })
    }

    fn replace_cell_text_untracked(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<Option<std::result::Result<usize, ReplacementCountMismatch>>> {
        oxoffice_core::xml::reject_non_xml_characters("replacement text", replacement)?;
        let Some((slot, source)) = self.direct_table_item(table)? else {
            return Ok(None);
        };
        if holds(&source.xml, b"AlternateContent") {
            return Ok(None);
        }
        let Ok(owner) =
            physical_table_cell_owner(&source.xml, StoryKind::Body, &source.span, row, cell)
        else {
            return Ok(None);
        };
        let span = owner.full;
        let scope = story_namespace_scope_at(&source.xml, span.start)?;
        let literal_input = Cell::new(false);
        let mut operation = oxoffice_docx_oxml::document::ScopedWordOperation::new(&source.xml);
        // The walk starts at the cell: the fields open there are those the
        // body paragraphs before its first leave open, the cells before it
        // included.
        let first = self.read_cell(table, row, cell, |cell| {
            let mut first: *const oxoffice_docx_oxml::text::CT_P = std::ptr::null();
            super::walkers::visit_cell(cell, false, &mut |paragraph| {
                if first.is_null() {
                    first = std::ptr::from_ref(paragraph);
                }
            });
            first
        })?;
        let (raw, count) = super::replace::scoped_block_replacement(
            &mut operation,
            span.clone(),
            &scope,
            None,
            (placeholder, replacement),
            &literal_input,
            self.open_fields_before_body_paragraph(first),
        )?;
        if let Some(expected) = expected
            && count != expected
        {
            return Ok(Some(Err(ReplacementCountMismatch::in_item(
                placeholder,
                expected,
                count,
            ))));
        }
        if count == 0 {
            return Ok(Some(Ok(0)));
        }
        let raw = without_inherited_root_declarations(&source.xml[span.clone()], raw, &scope);
        let mut updated = source.xml.clone();
        updated.splice(span, raw);
        Ok(self
            .swap_block_xml(slot, &source, &updated)?
            .map(|_| Ok(count)))
    }

    /// Append an inline picture paragraph to cell `(row, cell)` of body
    /// table `table` in place, as
    /// [`Self::insert_picture_to_story_with_options`] appends it to `story`,
    /// the cell's story: the media part, its content type, the image
    /// relationship and the drawing id are reserved at insert, and the
    /// picture is read from the table alone, its story unfingerprinted.
    /// `None` under a session, and for a body table that cannot be edited
    /// alone.
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)] // The operands of the staged route.
    pub fn insert_cell_picture_in_block(
        &mut self,
        table: usize,
        (row, cell): (usize, usize),
        story: &StoryId,
        image_data: &[u8],
        image_filename: &str,
        width: Option<Length>,
        height: Option<Length>,
        options: Option<PictureOptions>,
    ) -> Result<Option<PictureOccurrence>> {
        let story = StoryId::new(story.kind(), story.part_name(), story.owner_index());
        if self.tracking.is_some() || self.content_index_of_table(table).is_none() {
            return Ok(None);
        }
        // The staged route's checks, in its order.
        let checked = Self::checked_insertion_picture_options(
            image_data,
            image_filename,
            width,
            height,
            options,
        )?;
        self.edit_direct_table_as_staged(
            table,
            |document, edited| {
                let part = document.doc_part_name.clone();
                let relationship = document.add_image_relationship_checked(
                    &part,
                    image_data,
                    image_filename,
                    Some((checked.width.to_emu(), checked.height.to_emu())),
                )?;
                let drawing_id = document.identifiers.reserve_drawing_id()?;
                let drawing =
                    document.picture_drawing_in(&part, &relationship, drawing_id, &checked);
                let mut paragraph = CT_P::new();
                paragraph.runs.push(CT_R {
                    alt_drawings: Vec::new(),
                    properties: None,
                    content: vec![RunContent::Drawing(drawing)],
                    extra_xml: Vec::new(),
                    extra_xml_positions: Vec::new(),
                });
                close_typed_story_drawing_namespaces(&mut paragraph)?;
                checked_cell(document.checked_table_mut(table)?.inner, row, cell)?
                    .content
                    .push(CellContent::Paragraph(paragraph));
                document
                    .identifiers
                    .register_nested_story_relationship(&story, relationship);
                Ok(
                    match document.last_cell_picture(edited.slot, (row, cell), &story)? {
                        Some(picture) => TableEdit::Made(picture),
                        None => TableEdit::Staged,
                    },
                )
            },
            |staged| {
                let story = staged
                    .stories()?
                    .into_iter()
                    .find(|current| {
                        current.kind == story.kind
                            && current.part_name == story.part_name
                            && current.owner_index == story.owner_index
                    })
                    .ok_or_else(|| Error::Other("the cell has no story".to_owned()))?;
                let location = staged.insert_picture_to_story_with_options(
                    &story,
                    None,
                    image_data,
                    image_filename,
                    width,
                    height,
                    Some(checked.clone()),
                )?;
                staged
                    .pictures()?
                    .into_iter()
                    .find(|picture| picture.location == location)
                    .map(|picture| super::picture_edits_in_place::unfingerprinted_picture(&picture))
                    .ok_or_else(|| Error::Other("the cell picture was not inventoried".to_owned()))
            },
        )
    }

    /// The first picture of the last block of cell `(row, cell)` of the
    /// table at `slot`, a paragraph, read from the table written alone and
    /// located in `story`, the cell's story.
    fn last_cell_picture(
        &self,
        slot: usize,
        (row, cell): (usize, usize),
        story: &StoryId,
    ) -> Result<Option<PictureOccurrence>> {
        let Some(source) =
            self.framed_body_block_item(slot, (StoryKind::Body, 0), 0, StoryItemKind::Table)?
        else {
            return Ok(None);
        };
        let owner =
            physical_table_cell_owner(&source.xml, StoryKind::Body, &source.span, row, cell)?;
        let items = scan_story_items(&source.xml, &owner, None)?;
        let Some(last) = direct_story_content_items_in(&source.xml, &owner, &items)?.pop() else {
            return Ok(None);
        };
        let Some(index) = items.iter().position(|item| item.full == last.full) else {
            return Ok(None);
        };
        let location = ContentLocation::new(story.clone(), StoryItemKind::Paragraph, vec![index]);
        let scope = story_namespace_scope_at(&source.xml, last.full.start)?;
        Ok(self
            .paragraph_picture_occurrences(story, &location, &source.xml, last.full, &scope)?
            .into_iter()
            .map(|(_, picture)| picture)
            .next())
    }

    /// Under a session, `cell` with its last `count` blocks, which an edit
    /// just appended, written as inserted: what
    /// [`Self::mark_story_insertion`] writes in a cell's story. `None` when
    /// what comes before them is not a paragraph or a table it reads.
    fn cell_insertion_marked(&mut self, mut cell: CT_Tc, count: usize) -> Result<Option<CT_Tc>> {
        let Some(tracking) = self.tracking.clone() else {
            return Ok(Some(cell));
        };
        let Some(start) = cell.content.len().checked_sub(count) else {
            return Ok(None);
        };
        // Preserved XML at the boundary is an item of its own in the story.
        if cell
            .extra_xml
            .iter()
            .any(|(position, _)| *position >= start)
        {
            return Ok(None);
        }
        let written = |content: &CellContent| -> Result<Option<String>> {
            Ok(Some(match content {
                CellContent::Paragraph(paragraph) => {
                    tracked::block_xml(&BodyContent::Paragraph(Box::new(paragraph.clone())))?
                }
                CellContent::Table(table) => {
                    tracked::block_xml(&BodyContent::Table(Box::new(table.clone())))?
                }
                _ => return Ok(None),
            }))
        };
        let ends = matches!(cell.content.last(), Some(CellContent::Paragraph(_)));
        let previous = match start.checked_sub(1).map(|before| &cell.content[before]) {
            Some(before @ CellContent::Paragraph(_)) if ends => written(before)?,
            None | Some(CellContent::Paragraph(_) | CellContent::Table(_)) => None,
            Some(_) => return Ok(None),
        };
        let mut blocks = Vec::with_capacity(count);
        for (offset, content) in cell.content[start..].iter().enumerate() {
            let keep = ends && offset + 1 == count;
            let Some(xml) = written(content)? else {
                return Ok(None);
            };
            let marked = super::redline::inserted_block_xml(
                &xml,
                &tracking,
                keep,
                true,
                previous.as_deref().filter(|_| keep),
            )?;
            blocks.push((xml, marked));
        }
        if let Some(previous) = &previous {
            let mark = super::redline::inserted_block_xml(previous, &tracking, false, false, None)?;
            let mark = super::redline::give_ids(&mark, &tracking, &mut self.identifiers, |mark| {
                super::redline::check_inserted(mark, previous)
            })?;
            cell.content[start - 1] =
                CellContent::Paragraph(CT_P::from_xml_fragment(mark.as_bytes())?);
        }
        for (offset, (xml, marked)) in blocks.into_iter().enumerate() {
            let marked =
                super::redline::give_ids(&marked, &tracking, &mut self.identifiers, |marked| {
                    super::redline::check_inserted(marked, &xml)
                })?;
            let block = &mut cell.content[start + offset];
            *block = match block {
                CellContent::Table(_) => {
                    CellContent::Table(CT_Tbl::from_xml_fragment_checked(marked.as_bytes())?)
                }
                _ => CellContent::Paragraph(CT_P::from_xml_fragment(marked.as_bytes())?),
            };
        }
        Ok(Some(cell))
    }
}

#[cfg(test)]
mod tests {
    use super::super::headers_footers::tests::PNG;
    use super::*;
    use crate::comments::RevisionDate;

    /// A paragraph, a table of 3 rows and 3 columns whose cells hold their
    /// coordinates, and a paragraph; a second cell paragraph in `(0, 0)`.
    fn with_table() -> Document {
        let mut document = Document::new();
        document.add_paragraph("Before");
        {
            let mut table = document.add_table(3, 3);
            for row in 0..3 {
                for cell in 0..3 {
                    table
                        .cell(row, cell)
                        .unwrap()
                        .set_text(&format!("r{row}c{cell}"));
                }
            }
            table.cell(0, 0).unwrap().add_paragraph("second r0c0");
        }
        document.add_paragraph("After");
        reopened(&document)
    }

    /// `document` as its saved file opens, which keeps its main part.
    fn reopened(document: &Document) -> Document {
        Document::from_bytes(&saved(document)).unwrap()
    }

    fn tracked() -> Document {
        let mut document = with_table();
        document
            .start_tracked_changes(&TrackedChanges::new("Reviewer", RevisionDate::Undated).unwrap())
            .unwrap();
        document
    }

    fn saved(document: &Document) -> Vec<u8> {
        document.clone_for_staging().to_bytes().unwrap()
    }

    /// Run `edit` holding its undo: its answer, and the document as the undo
    /// gives it back.
    fn held<T: std::fmt::Debug>(
        document: &mut Document,
        edit: impl FnOnce(&mut Document) -> Result<Option<T>>,
    ) -> T {
        let before = saved(document);
        document.hold_edit_undo();
        let value = edit(document)
            .expect("the edit is made")
            .expect("the edit is made in place");
        let undo = document
            .take_edit_undo()
            .expect("the edit changed the table");
        assert_eq!(
            undo.report().body,
            Some(BodyBlocksChange {
                slot: 1,
                removed: 1,
                inserted: 1
            })
        );
        assert!(document.body_known_savable());
        let after = saved(document);
        document.undo_edit(undo);
        assert!(
            saved(document) == before,
            "the undo gives the document back"
        );
        document.hold_edit_undo();
        document.take_edit_undo();
        assert_ne!(before, after);
        value
    }

    /// Every edit of a table or cell, made in place on its block alone, as
    /// the staged route makes it (the debug oracle of each) and undone.
    #[test]
    fn table_and_cell_edits_change_the_block_of_their_table_alone() {
        let mut document = with_table();
        let row = held(&mut document, |d| d.add_table_row_in_block(0));
        assert_eq!(row, 3);
        let row = held(&mut document, |d| d.clone_table_row_in_block(0, 0, 2));
        assert_eq!(row, 2);
        held(&mut document, |d| d.remove_table_row_in_block(0, 1));
        held(&mut document, |d| {
            d.insert_table_column_in_block(0, 1, true)
        });
        held(&mut document, |d| d.delete_table_column_in_block(0, 1));
        let merged = held(&mut document, |d| {
            d.merge_table_cells_in_block(0, (1, 2), (0, 1))
        });
        assert_eq!(merged, (0, 1));
        held(&mut document, |d| {
            d.set_cell_text_in_block(0, (0, 0), "one\ntwo")
        });
        let paragraph = held(&mut document, |d| {
            d.add_cell_paragraph_in_block(0, (0, 0), "third")
        });
        assert_eq!(paragraph, 2);
        held(&mut document, |d| {
            d.add_cell_table_in_block(0, (0, 1), 2, 2)
        });
        let found = held(&mut document, |d| {
            d.replace_cell_text_in_block(0, (0, 0), "r0c0", "x", Some(2))
        });
        assert_eq!(found, Ok(2));
    }

    #[test]
    fn a_merged_cell_is_split_and_widened_in_place() {
        let mut document = with_table();
        for cell in 1..3 {
            document
                .set_cell_text_in_block(0, (0, cell), "")
                .unwrap()
                .unwrap();
        }
        held(&mut document, |d| {
            d.set_table_cell_grid_span_in_block(0, (0, 0), Some(2))
        });
        document
            .merge_table_cells_in_block(0, (0, 0), (1, 1))
            .unwrap()
            .unwrap();
        assert!(held(&mut document, |d| {
            d.split_table_cell_in_block(0, 0, 0)
        }));
        assert_eq!(
            document.split_table_cell_in_block(0, 2, 0).unwrap(),
            Some(false)
        );
    }

    #[test]
    fn tracked_table_and_cell_edits_are_written_as_revisions_in_place() {
        let mut document = tracked();
        held(&mut document, |d| d.add_table_row_in_block(0));
        held(&mut document, |d| d.clone_table_row_in_block(0, 0, 1));
        held(&mut document, |d| d.remove_table_row_in_block(0, 1));
        held(&mut document, |d| {
            d.set_cell_text_in_block(0, (1, 1), "changed")
        });
        held(&mut document, |d| {
            d.add_cell_paragraph_in_block(0, (0, 0), "third")
        });
        held(&mut document, |d| {
            d.add_cell_table_in_block(0, (0, 1), 2, 2)
        });
        // After a nested table and its paragraph too.
        document
            .add_cell_table_in_block(0, (0, 1), 1, 1)
            .unwrap()
            .unwrap();
        held(&mut document, |d| {
            d.add_cell_table_in_block(0, (0, 1), 1, 1)
        });
        let found = held(&mut document, |d| {
            d.replace_cell_text_in_block(0, (0, 0), "r0c0", "x", None)
        });
        assert_eq!(found, Ok(2));
    }

    #[test]
    fn a_tracked_structural_edit_is_left_to_the_staged_route() {
        let mut document = tracked();
        let before = saved(&document);
        assert_eq!(
            document.insert_table_column_in_block(0, 0, true).unwrap(),
            None
        );
        assert_eq!(document.delete_table_column_in_block(0, 0).unwrap(), None);
        assert_eq!(
            document
                .merge_table_cells_in_block(0, (0, 0), (0, 1))
                .unwrap(),
            None
        );
        assert_eq!(document.split_table_cell_in_block(0, 0, 0).unwrap(), None);
        assert_eq!(
            document
                .set_table_cell_grid_span_in_block(0, (0, 0), Some(2))
                .unwrap(),
            None
        );
        assert_eq!(
            document.replace_table_xml_in_block(0, "<w:tbl/>").unwrap(),
            None
        );
        assert!(saved(&document) == before);
    }

    #[test]
    fn a_refused_table_edit_changes_nothing() {
        let mut document = with_table();
        let before = saved(&document);
        let refusals = [
            document.clone_table_row_in_block(0, 9, 0).map(|_| ()),
            document.remove_table_row_in_block(0, 9).map(|_| ()),
            document
                .insert_table_column_in_block(0, 9, true)
                .map(|_| ()),
            document.delete_table_column_in_block(0, 9).map(|_| ()),
            document
                .merge_table_cells_in_block(0, (0, 0), (9, 0))
                .map(|_| ()),
            document
                .set_table_cell_grid_span_in_block(0, (0, 0), Some(9))
                .map(|_| ()),
            document.set_cell_text_in_block(0, (9, 0), "x").map(|_| ()),
            document
                .set_cell_text_in_block(0, (0, 0), "\u{1}")
                .map(|_| ()),
            document
                .add_cell_table_in_block(0, (0, 0), 0, 1)
                .map(|_| ()),
            document
                .replace_cell_xml_in_block(0, (0, 0), "<w:p/>")
                .map(|_| ()),
        ];
        for refusal in refusals {
            assert!(refusal.is_err(), "{refusal:?}");
        }
        assert_eq!(
            document
                .replace_cell_text_in_block(0, (0, 0), "r0c0", "x", Some(3))
                .unwrap(),
            Some(Err(ReplacementCountMismatch::in_item("r0c0", 3, 2)))
        );
        assert!(saved(&document) == before);
    }

    #[test]
    fn the_xml_of_a_table_and_of_a_cell_is_replaced_in_place() {
        let mut document = with_table();
        let table = String::from_utf8(document.direct_body_table_xml(1).unwrap().unwrap()).unwrap();
        assert_eq!(
            document.replace_table_xml_in_block(0, &table).unwrap(),
            Some(false)
        );
        assert!(held(&mut document, |d| {
            d.replace_table_xml_in_block(0, &table.replace("r1c1", "new"))
        }));
        let cell = format!(
            r#"<w:tc xmlns:w="{WORD_NAMESPACE}"><w:p><w:r><w:t>new</w:t></w:r></w:p></w:tc>"#
        );
        assert!(held(&mut document, |d| {
            d.replace_cell_xml_in_block(0, (1, 1), &cell)
        }));
        // A span the grid cannot take is the staged route's refusal.
        let wide = cell.replace("<w:p>", r#"<w:tcPr><w:gridSpan w:val="9"/></w:tcPr><w:p>"#);
        let before = saved(&document);
        assert!(
            document
                .replace_cell_xml_in_block(0, (1, 1), &wide)
                .is_err()
        );
        assert!(saved(&document) == before);
    }

    /// An edit that takes a comment, a note reference or a bookmark marker
    /// out of the table needs the rest of the package.
    #[test]
    fn an_edit_that_removes_a_marker_is_left_to_the_staged_route() {
        let note = {
            let mut document = with_table();
            let id = document.add_footnote("A note");
            document
                .table_mut(0)
                .unwrap()
                .cell(1, 1)
                .unwrap()
                .paragraph_mut(0)
                .unwrap()
                .add_footnote_ref(id);
            document
        };
        let bookmark = {
            let mut document = with_table();
            let table =
                String::from_utf8(document.direct_body_table_xml(1).unwrap().unwrap()).unwrap();
            let marked = table.replace(
                "r1c1</w:t></w:r>",
                r#"r1c1</w:t></w:r><w:bookmarkStart w:id="7" w:name="mark"/><w:bookmarkEnd w:id="7"/>"#,
            );
            assert_ne!(marked, table);
            let location = document.direct_table_location(0).unwrap();
            document.replace_table_xml(&location, &marked).unwrap();
            document
        };
        for mut document in [note, bookmark] {
            let before = saved(&document);
            assert_eq!(document.remove_table_row_in_block(0, 1).unwrap(), None);
            assert_eq!(document.delete_table_column_in_block(0, 1).unwrap(), None);
            assert!(saved(&document) == before);
            // What keeps the marker is made in place.
            held(&mut document, |d| d.remove_table_row_in_block(0, 0));
            held(&mut document, |d| d.add_table_row_in_block(0));
            held(&mut document, |d| {
                d.add_cell_paragraph_in_block(0, (1, 1), "x")
            });
        }
    }

    #[test]
    fn a_cell_picture_is_added_in_place_with_its_part() {
        let mut document = with_table();
        let location = document.direct_table_location(0).unwrap();
        let story = document.story_table_cell(&location, 1, 1).unwrap();
        let picture = held(&mut document, |d| {
            d.insert_cell_picture_in_block(
                0,
                (1, 1),
                &story,
                PNG,
                "dot.png",
                Some(Length::pt(10.0)),
                Some(Length::pt(10.0)),
                None,
            )
        });
        assert_eq!(picture.location.index_path, vec![1]);
        assert_eq!(picture.location.story.owner_index, story.owner_index);
    }

    /// The undo of a cell picture gives back the relationship id its cell's
    /// story authored: the next insertion takes it again.
    #[test]
    fn the_undo_of_a_cell_picture_frees_its_relationship() {
        let mut document = with_table();
        let owners = document
            .identifiers
            .authored_nested_story_relationship_ids
            .clone();
        let location = document.direct_table_location(0).unwrap();
        let story = document.story_table_cell(&location, 1, 1).unwrap();
        held(&mut document, |d| {
            d.insert_cell_picture_in_block(0, (1, 1), &story, PNG, "dot.png", None, None, None)
        });
        assert_eq!(
            document.identifiers.authored_nested_story_relationship_ids,
            owners
        );
    }

    /// A field is a story item of its own after its paragraph's: the mark of
    /// the paragraph before an inserted block is found past it, so that
    /// rejecting the insertion gives back the cell it was made in.
    #[test]
    fn a_tracked_block_added_after_a_field_is_rejected_whole() {
        let field = format!(
            r#"<w:tc xmlns:w="{WORD_NAMESPACE}"><w:p><w:r><w:t>page </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p></w:tc>"#
        );
        for nested in [false, true] {
            let mut document = with_table();
            document
                .replace_cell_xml_in_block(0, (1, 1), &field)
                .unwrap();
            let mut document = reopened(&document);
            document
                .start_tracked_changes(
                    &TrackedChanges::new("Reviewer", RevisionDate::Undated).unwrap(),
                )
                .unwrap();
            let paragraphs = |document: &Document| {
                let table = document.table(0).unwrap();
                table.cell(1, 1).unwrap().paragraph_count()
            };
            assert_eq!(paragraphs(&document), 1);
            let add = |d: &mut Document| match nested {
                true => d.add_cell_table_in_block(0, (1, 1), 1, 1),
                false => d
                    .add_cell_paragraph_in_block(0, (1, 1), "added")
                    .map(|added| added.map(|_| ())),
            };
            // `held` gives the document back, so the edit is made again.
            held(&mut document, add);
            add(&mut document).unwrap().unwrap();
            assert!(paragraphs(&document) > 1);
            let mut document = reopened(&document);
            document.reject_all().unwrap();
            assert_eq!(paragraphs(&document), 1, "nested table: {nested}");
        }
    }

    /// The save drops a picture only the removed row held, as it does for
    /// any other picture an edit in place removed since the file was opened.
    #[test]
    fn a_removed_row_takes_the_picture_only_it_held() {
        let media = |document: &Document| {
            oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(saved(document)))
                .unwrap()
                .parts
                .keys()
                .filter(|name| name.contains("/media/"))
                .count()
        };
        let mut document = with_table();
        let location = document.direct_table_location(0).unwrap();
        let story = document.story_table_cell(&location, 1, 1).unwrap();
        document
            .insert_cell_picture_in_block(0, (1, 1), &story, PNG, "dot.png", None, None, None)
            .unwrap();
        let mut document = reopened(&document);
        assert_eq!(media(&document), 1);
        // `held` gives the document back, so the edit is made again.
        held(&mut document, |d| d.remove_table_row_in_block(0, 1));
        assert_eq!(media(&document), 1);
        document.remove_table_row_in_block(0, 1).unwrap().unwrap();
        assert_eq!(media(&document), 0);
    }

    /// A table of a content control or of another table is not a direct body
    /// block.
    #[test]
    fn a_table_of_a_content_control_is_left_to_the_staged_route() {
        let mut document = with_table();
        let table = document.direct_body_table_xml(1).unwrap().unwrap();
        let table = String::from_utf8(table).unwrap();
        let wrapped = format!(
            r#"<w:document xmlns:w="{WORD_NAMESPACE}"><w:body><w:sdt><w:sdtPr/><w:sdtContent>{table}</w:sdtContent></w:sdt><w:p/></w:body></w:document>"#
        );
        *document.document = CT_Document::from_xml(wrapped.as_bytes()).unwrap();
        document.invalidate_layout();
        assert!(document.table(0).is_some());
        assert_eq!(document.add_table_row_in_block(0).unwrap(), None);
        assert_eq!(
            document.set_cell_text_in_block(0, (0, 0), "x").unwrap(),
            None
        );
    }
}
