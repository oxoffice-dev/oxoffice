//! Moving the cells of rows to other rows (M10 of #724, the sort): the
//! rows of a block are renumbered at the level of their own bytes, the rest
//! of the sheet is not read.
//!
//! A row belongs to its place: its attributes (height, `hidden`, outline
//! level, style, `spans`) stay on the row number. The cells inside the
//! block's columns go with the data: the row `to` takes the cells of the
//! row `from` that are in the columns, renumbered, and keeps its own cells
//! outside them.

use std::collections::BTreeMap;

use oxoffice_core::OxmlError;

use super::{CT_Cell, CT_Row, RowChild, SheetEdits, SheetIndex};
use crate::reference::CellRef;
use crate::xml::{Tag, qualified};

/// What went wrong while a block was permuted: the sheet could not be
/// read, or the caller's rewrite of a cell refused.
#[derive(Debug)]
pub enum PermuteError<E> {
    Xml(OxmlError),
    Cell(E),
}

impl<E> From<OxmlError> for PermuteError<E> {
    fn from(error: OxmlError) -> Self {
        PermuteError::Xml(error)
    }
}

/// A row of the block as it is read: its tag, the cells outside the block's
/// columns and the cells inside, each handed out once.
struct Line {
    row: CT_Row,
    outside: Vec<(u32, CT_Cell)>,
    inside: Vec<(u32, CT_Cell)>,
    others: Vec<RowChild>,
}

fn read_line(
    xml: &[u8],
    index: &SheetIndex,
    number: u32,
    columns: (u32, u32),
) -> Result<Option<Line>, OxmlError> {
    let Some(span) = index.row(number) else {
        return Ok(None);
    };
    let mut row = CT_Row::parse(&xml[span.range.clone()])?;
    let (mut outside, mut inside, mut others) = (Vec::new(), Vec::new(), Vec::new());
    let mut next = 0;
    for child in std::mem::take(&mut row.children) {
        match child {
            RowChild::Cell(mut cell) => {
                let column = cell.r().map_or(next, |r| r.column);
                next = column + 1;
                if cell.r().is_none() {
                    // A cell without `r` takes the column after the one before
                    // it, which a move may take away: it says where it is.
                    cell.tag
                        .set("r", Some(&CellRef::new(number, column).to_string()));
                }
                if (columns.0..=columns.1).contains(&column) {
                    inside.push((column, cell));
                } else {
                    outside.push((column, cell));
                }
            }
            other => others.push(other),
        }
    }
    Ok(Some(Line {
        row,
        outside,
        inside,
        others,
    }))
}

impl SheetEdits {
    /// The edits that make each `(from, to)` of `places` a move of the
    /// cells of row `from` (0-based) in `columns` to row `to`. `places` is
    /// the rows of the block, each named once as `from` and once as `to`
    /// (a row that stays is named `(row, row)`, and only needs to be when
    /// `cell` is to see its cells).
    ///
    /// `cell` is called for every cell of every row named, with its old row
    /// and column, the row it goes to and whether it is one of those that
    /// move (inside `columns` of a row that changes), after it is
    /// renumbered: it rewrites a formula or refuses.
    pub fn permute_rows<E>(
        xml: &[u8],
        index: &SheetIndex,
        columns: (u32, u32),
        places: &[(u32, u32)],
        mut cell: impl FnMut(&mut CT_Cell, u32, u32, u32, bool) -> Result<(), E>,
    ) -> Result<SheetEdits, PermuteError<E>> {
        let mut lines: BTreeMap<u32, Option<Line>> = BTreeMap::new();
        for &(from, to) in places {
            for number in [from, to] {
                if let std::collections::btree_map::Entry::Vacant(slot) = lines.entry(number) {
                    slot.insert(read_line(xml, index, number, columns)?);
                }
            }
        }
        let prefix = index.prefix.clone().unwrap_or_default();
        let mut edits = SheetEdits::default();
        for &(from, to) in places {
            // The cells of the row `from` that move.
            let mut moving: Vec<(u32, CT_Cell)> = Vec::new();
            if from != to
                && let Some(Some(line)) = lines.get_mut(&from)
            {
                moving = std::mem::take(&mut line.inside);
            }
            let destination = lines.get_mut(&to).and_then(Option::as_mut);
            let existed = destination.is_some();
            let (mut row, mut cells, others) = match destination {
                Some(line) => {
                    let mut cells = std::mem::take(&mut line.outside);
                    if from == to {
                        cells.append(&mut line.inside);
                    }
                    (
                        std::mem::replace(
                            &mut line.row,
                            CT_Row {
                                tag: Tag::new("row"),
                                children: Vec::new(),
                            },
                        ),
                        cells,
                        std::mem::take(&mut line.others),
                    )
                }
                None => {
                    let mut tag = Tag::new(&qualified(&prefix, "row"));
                    tag.set("r", Some(&(to + 1).to_string()));
                    (
                        CT_Row {
                            tag,
                            children: Vec::new(),
                        },
                        Vec::new(),
                        Vec::new(),
                    )
                }
            };
            row.tag.set("r", Some(&(to + 1).to_string()));
            for (column, held) in &mut cells {
                cell(held, to, *column, to, false).map_err(PermuteError::Cell)?;
            }
            for (column, mut moved) in moving {
                moved
                    .tag
                    .set("r", Some(&CellRef::new(to, column).to_string()));
                cell(&mut moved, from, column, to, true).map_err(PermuteError::Cell)?;
                cells.push((column, moved));
            }
            cells.sort_by_key(|(column, _)| *column);
            // Spans are a hint, dropped when a cell now lies outside them.
            if let (Some(spans), Some((low, _)), Some((high, _))) =
                (row.tag.get("spans"), cells.first(), cells.last())
                && let Some((first, last)) = spans
                    .split_once(':')
                    .and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)))
                && (*low + 1 < first || *high + 1 > last)
            {
                row.tag.set("spans", None);
            }
            let mut children: Vec<RowChild> = cells
                .into_iter()
                .map(|(_, held)| RowChild::Cell(held))
                .collect();
            children.extend(others);
            row.children = children;
            if !existed && row.children.is_empty() {
                continue;
            }
            edits.rows.insert(to, Some(row));
        }
        Ok(edits)
    }
}
