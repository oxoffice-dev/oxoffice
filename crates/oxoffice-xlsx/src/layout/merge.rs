//! Merged cells: the rules of Excel's Merge Cells, without its dialog.

use oxoffice_xlsx_oxml::namespaces::rel_types;
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element, Node, qualified};

use crate::grid::MAX_ROWS_AT_ONCE;
use crate::read::{columns, holds_content, related_parts};
use crate::{Clear, Error, Result, WorksheetMut};

/// What `merge_cells` wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// The merges written, in order (those already there are not repeated).
    pub merges: Vec<CellRange>,
    /// The cells that held a value or a formula and lost it: the merge keeps
    /// the top-left cell's content only.
    pub cleared: Vec<CellRef>,
}

fn union(a: CellRange, b: CellRange) -> CellRange {
    CellRange::new(
        CellRef::new(
            a.first.row.min(b.first.row),
            a.first.column.min(b.first.column),
        ),
        CellRef::new(a.last.row.max(b.last.row), a.last.column.max(b.last.column)),
    )
}

impl WorksheetMut<'_> {
    /// The ranges of the parts of `rel_type` this sheet owns, by `read`:
    /// (name, range).
    fn part_ranges(
        &self,
        rel_type: &str,
        read: impl Fn(&Element) -> Option<(String, CellRange)>,
    ) -> Result<Vec<(String, CellRange)>> {
        let sheet = self.read();
        let workbook = &*self.workbook;
        let mut found = Vec::new();
        for part in related_parts(&workbook.package, &sheet.entry().part, rel_type) {
            let element = Element::parse(workbook.part_bytes(&part)?).map_err(|error| {
                Error::MalformedPart {
                    part: part.clone(),
                    message: error.to_string(),
                }
            })?;
            found.extend(read(&element));
        }
        Ok(found)
    }

    /// Refuses a range a merge may not cover: what Excel does not merge, or
    /// what this version does not move with the merge.
    fn check_mergeable(&self, whole: CellRange, candidates: &[CellRange]) -> Result<()> {
        let refused = |message: String| Err(Error::Refused(message));
        if self.child("customSheetViews")?.is_some() {
            return refused(
                "the sheet has custom views, which keep their own merges: remove them first"
                    .to_owned(),
            );
        }
        if let Some(entry) = self.read().range_lookup()?.meeting(whole).first() {
            let what = match entry.kind {
                crate::FormulaKind::DataTable => "a data table",
                _ => "an array formula",
            };
            return refused(format!(
                "{whole} meets {what} over {}: clear it first",
                entry.range
            ));
        }
        let ranged = |element: &Element| {
            Some((
                element
                    .tag
                    .get("displayName")
                    .or_else(|| element.tag.get("name"))
                    .unwrap_or_default(),
                CellRange::parse(&element.tag.get("ref")?)?,
            ))
        };
        for (name, range) in self.part_ranges(rel_types::TABLE, ranged)? {
            if range.intersects(&whole) {
                return refused(format!(
                    "{whole} meets table {name} ({range}): Excel does not merge cells of a table"
                ));
            }
        }
        let location = |element: &Element| {
            let range = CellRange::parse(&element.child("location")?.tag.get("ref")?)?;
            Some((element.tag.get("name").unwrap_or_default(), range))
        };
        for (name, range) in self.part_ranges(rel_types::PIVOT_TABLE, location)? {
            if range.intersects(&whole) {
                return refused(format!(
                    "{whole} meets pivot table {name} ({range}), whose cells Excel computes: edit its source instead"
                ));
            }
        }
        if let Some(filter) = self.child("autoFilter")?
            && let Some(range) = filter.tag.get("ref").as_deref().and_then(CellRange::parse)
        {
            for merge in candidates {
                let body = merge.first.row.max(range.first.row + 1)..=merge.last.row;
                let columns = merge.first.column <= range.last.column
                    && range.first.column <= merge.last.column;
                if columns && body.clone().count() > 1 && *body.end() <= range.last.row {
                    return refused(format!(
                        "{merge} spans rows of the filter on {range}, which would hide part of it: merge one row of it at a time"
                    ));
                }
            }
        }
        Ok(())
    }

    /// The cells with a note, a comment thread or a hyperlink, by what.
    fn attachments(&self) -> Result<Vec<(CellRange, &'static str)>> {
        let mut found: Vec<(CellRange, &'static str)> = self
            .read()
            .comments()?
            .into_iter()
            .map(|comment| {
                (
                    CellRange::new(comment.address, comment.address),
                    match comment.kind {
                        crate::CommentKind::Note => "a note",
                        _ => "a comment thread",
                    },
                )
            })
            .collect();
        if let Some(links) = self.child("hyperlinks")? {
            found.extend(links.elements_named("hyperlink").filter_map(|link| {
                Some((CellRange::parse(&link.tag.get("ref")?)?, "a hyperlink"))
            }));
        }
        Ok(found)
    }

    /// Merges the cells of `range` (`"A1:C2"`), as Excel's Merge Cells does:
    /// the top-left cell keeps its content, the other cells lose theirs
    /// (reported in [`Merged::cleared`]) and keep their styles. With
    /// `across`, one merge for each row of the range.
    ///
    /// A one-cell merge, a merge that cuts an existing one (merge the
    /// union, or unmerge first), a range that touches an array formula, a
    /// table, a pivot table or the body of the sheet's filter over more
    /// than one row, and a cell that would lose a note, a comment thread
    /// or a hyperlink along with its content are refused, with nothing
    /// changed. A merge that holds existing merges whole absorbs them; the
    /// same merge again writes nothing.
    pub fn merge_cells(&mut self, range: &str, across: bool) -> Result<Merged> {
        self.require_worksheet("merged cells")?;
        let whole = CellRange::parse(range).ok_or_else(|| {
            Error::InvalidArgument(format!("{range:?} is not a range of cells such as A1:C2"))
        })?;
        let rows = whole.last.row - whole.first.row + 1;
        if across && rows > MAX_ROWS_AT_ONCE {
            return Err(Error::Refused(format!(
                "{range:?} names {rows} rows, and at most {MAX_ROWS_AT_ONCE} are merged at once"
            )));
        }
        let candidates: Vec<CellRange> = if across {
            (whole.first.row..=whole.last.row)
                .map(|row| {
                    CellRange::new(
                        CellRef::new(row, whole.first.column),
                        CellRef::new(row, whole.last.column),
                    )
                })
                .collect()
        } else {
            vec![whole]
        };
        if candidates.iter().any(|merge| merge.first == merge.last) {
            return Err(Error::Refused(
                "a merge covers at least two cells".to_owned(),
            ));
        }
        self.check_mergeable(whole, &candidates)?;

        // Against the merges there.
        let existing = self.read().merged_ranges()?;
        let mut absorbed: Vec<CellRange> = Vec::new();
        let mut written: Vec<CellRange> = Vec::new();
        for merge in &candidates {
            if existing.contains(merge) {
                continue;
            }
            for other in existing.iter().filter(|other| other.intersects(merge)) {
                let whole_inside = merge.contains(other.first) && merge.contains(other.last);
                if !whole_inside {
                    return Err(Error::Refused(format!(
                        "{other} is merged and {merge} cuts it: merge {} or unmerge {other} first",
                        union(*merge, *other)
                    )));
                }
                absorbed.push(*other);
            }
            written.push(*merge);
        }

        // What the other cells lose.
        let mut cleared = Vec::new();
        if !written.is_empty() {
            let attachments = self.attachments()?;
            for (number, row) in self.rows_in(whole.first.row, whole.last.row)? {
                for (column, cell) in columns(&row) {
                    let at = CellRef::new(number, column);
                    let lost = written
                        .iter()
                        .any(|merge| merge.contains(at) && merge.first != at);
                    if !lost || !holds_content(cell) {
                        continue;
                    }
                    if let Some((_, what)) =
                        attachments.iter().find(|(range, _)| range.contains(at))
                    {
                        return Err(Error::Refused(format!(
                            "{at} holds {what} and would lose its content in the merge: remove the {} first, or merge the other cells",
                            &what[what.find(' ').map_or(0, |space| space + 1)..]
                        )));
                    }
                    cleared.push(at);
                }
            }
        }
        if written.is_empty() {
            return Ok(Merged::default());
        }
        for merge in &written {
            if !cleared.is_empty() {
                let (first, last) = (merge.first, merge.last);
                if last.column > first.column {
                    let top = CellRange::new(
                        CellRef::new(first.row, first.column + 1),
                        CellRef::new(first.row, last.column),
                    );
                    self.clear(&top.to_string(), Clear::Contents)?;
                }
                if last.row > first.row {
                    let rest = CellRange::new(CellRef::new(first.row + 1, first.column), last);
                    self.clear(&rest.to_string(), Clear::Contents)?;
                }
            }
        }
        cleared.sort();
        let merged: Vec<CellRange> = existing
            .into_iter()
            .filter(|other| !absorbed.contains(other))
            .chain(written.iter().copied())
            .collect();
        self.write_merges(&merged)?;
        Ok(Merged {
            merges: written,
            cleared,
        })
    }

    /// Removes every merge `range` touches, whole or in part, and gives
    /// them.
    pub fn unmerge_cells(&mut self, range: &str) -> Result<Vec<CellRange>> {
        self.require_worksheet("merged cells")?;
        let range = CellRange::parse(range).ok_or_else(|| {
            Error::InvalidArgument(format!("{range:?} is not a range of cells such as A1:C2"))
        })?;
        let existing = self.read().merged_ranges()?;
        let (removed, kept): (Vec<_>, Vec<_>) = existing
            .into_iter()
            .partition(|merge| merge.intersects(&range));
        if !removed.is_empty() {
            self.write_merges(&kept)?;
        }
        Ok(removed)
    }

    /// Stages `mergeCells` as `merges`, none when empty.
    fn write_merges(&mut self, merges: &[CellRange]) -> Result<()> {
        let prefix = self.prefix()?;
        let before = self.child("mergeCells")?;
        let after = (!merges.is_empty()).then(|| {
            let mut element = before
                .clone()
                .unwrap_or_else(|| Element::new(&qualified(&prefix, "mergeCells")));
            element
                .children
                .retain(|node| !matches!(node, Node::Element(child) if child.tag.is("mergeCell")));
            for merge in merges {
                let mut child = Element::new(&qualified(&prefix, "mergeCell"));
                child.tag.set("ref", Some(&merge.to_string()));
                element.children.push(Node::Element(child));
            }
            element.tag.set("count", Some(&merges.len().to_string()));
            element
        });
        self.stage_child("mergeCells", &before, after);
        // The merges a write checks and a calculation reads are read again.
        self.workbook.sheets[self.position].guards = Default::default();
        self.workbook.calc.invalidate();
        self.workbook.calc.values_changed();
        Ok(())
    }
}
