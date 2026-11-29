//! Sets of cells that answer "which are in this rectangle", and the index
//! that answers "which formulas read this cell".

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{Area, CellAddress};

/// Cells by sheet and column, their rows ordered.
#[derive(Clone, Debug, Default)]
pub(crate) struct CellSet {
    sheets: HashMap<u32, BTreeMap<u32, BTreeSet<u32>>>,
    len: usize,
}

impl CellSet {
    pub(crate) fn insert(&mut self, at: CellAddress) -> bool {
        let new = self
            .sheets
            .entry(at.sheet)
            .or_default()
            .entry(at.column)
            .or_default()
            .insert(at.row);
        self.len += usize::from(new);
        new
    }

    pub(crate) fn remove(&mut self, at: CellAddress) -> bool {
        let Some(rows) = self
            .sheets
            .get_mut(&at.sheet)
            .and_then(|columns| columns.get_mut(&at.column))
        else {
            return false;
        };
        let removed = rows.remove(&at.row);
        self.len -= usize::from(removed);
        removed
    }

    pub(crate) fn contains(&self, at: CellAddress) -> bool {
        self.sheets
            .get(&at.sheet)
            .and_then(|columns| columns.get(&at.column))
            .is_some_and(|rows| rows.contains(&at.row))
    }

    /// The first cell in `area` of `sheet` from (`column`, `row`) on, taking
    /// the columns in order and the rows of each in order.
    pub(crate) fn first_in_area_from(
        &self,
        sheet: u32,
        area: Area,
        column: u32,
        row: u32,
    ) -> Option<CellAddress> {
        let columns = self.sheets.get(&sheet)?;
        for (&at, rows) in columns.range(column.max(area.first_column)..=area.last_column) {
            let first = if at == column {
                row.max(area.first_row)
            } else {
                area.first_row
            };
            if first > area.last_row {
                continue;
            }
            if let Some(&row) = rows.range(first..=area.last_row).next() {
                return Some(CellAddress {
                    sheet,
                    row,
                    column: at,
                });
            }
        }
        None
    }

    pub(crate) fn any_in_area(&self, sheet: u32, area: Area) -> bool {
        self.sheets.get(&sheet).is_some_and(|columns| {
            columns
                .range(area.first_column..=area.last_column)
                .any(|(_, rows)| rows.range(area.first_row..=area.last_row).next().is_some())
        })
    }
}

/// A formula that reads an area, at the generation of its entry that did.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dep {
    pub cell: CellAddress,
    pub generation: u32,
    /// 0 for an edge the formula's text names, else the generation of the
    /// edges its last evaluation read.
    pub dynamic_generation: u32,
}

/// Row intervals of one column, found by position.
#[derive(Clone, Debug, Default)]
struct Intervals {
    items: Vec<(u32, u32, Dep)>,
    /// `items` is sorted by first row and `longest` holds the running
    /// maximum of the last rows.
    sorted: bool,
    longest: Vec<u32>,
}

impl Intervals {
    fn push(&mut self, first: u32, last: u32, dep: Dep) {
        self.items.push((first, last, dep));
        self.sorted = false;
    }

    /// Sorts what was pushed since: queries read a settled index.
    fn settle(&mut self) {
        if self.sorted {
            return;
        }
        self.items.sort_by_key(|item| item.0);
        let mut longest = 0;
        self.longest = self
            .items
            .iter()
            .map(|item| {
                longest = longest.max(item.1);
                longest
            })
            .collect();
        self.sorted = true;
    }

    /// The intervals that meet the rows `first..=last`.
    fn query_rows(&self, first: u32, last: u32, out: &mut Vec<Dep>) {
        debug_assert!(self.sorted || self.items.is_empty(), "an unsettled index");
        let end = self.items.partition_point(|item| item.0 <= last);
        for at in (0..end).rev() {
            if self.longest[at] < first {
                break;
            }
            if self.items[at].1 >= first {
                out.push(self.items[at].2);
            }
        }
    }

    fn query(&self, row: u32, out: &mut Vec<Dep>) {
        debug_assert!(self.sorted || self.items.is_empty(), "an unsettled index");
        let end = self.items.partition_point(|item| item.0 <= row);
        for at in (0..end).rev() {
            if self.longest[at] < row {
                break;
            }
            if self.items[at].1 >= row {
                out.push(self.items[at].2);
            }
        }
    }
}

/// An area wider than this many columns is kept in one list.
const NARROW: u32 = 64;

#[derive(Clone, Debug, Default)]
struct SheetDeps {
    points: HashMap<(u32, u32), Vec<Dep>>,
    columns: HashMap<u32, Intervals>,
    wide: Vec<(Area, Dep)>,
}

/// Which formulas read which areas.
#[derive(Clone, Debug, Default)]
pub(crate) struct DepIndex {
    sheets: HashMap<u32, SheetDeps>,
}

impl DepIndex {
    pub(crate) fn insert(&mut self, sheet: u32, area: Area, dep: Dep) {
        let deps = self.sheets.entry(sheet).or_default();
        if area.is_cell() {
            deps.points
                .entry((area.first_row, area.first_column))
                .or_default()
                .push(dep);
        } else if area.columns() > NARROW {
            deps.wide.push((area, dep));
        } else {
            for column in area.first_column..=area.last_column {
                deps.columns
                    .entry(column)
                    .or_default()
                    .push(area.first_row, area.last_row, dep);
            }
        }
    }

    pub(crate) fn insert_dynamic(&mut self, sheet: u32, area: Area, dep: Dep) {
        self.insert(sheet, area, dep);
    }

    /// The formulas that read `at` (some entries may be out of date: the
    /// caller checks their generation).
    pub(crate) fn settle(&mut self) {
        for deps in self.sheets.values_mut() {
            deps.columns.values_mut().for_each(Intervals::settle);
        }
    }

    /// The formulas that read any cell of `area` (some entries may be out of
    /// date, and a formula may be given twice).
    pub(crate) fn dependents_in(&self, sheet: u32, area: Area, out: &mut Vec<Dep>) {
        let Some(deps) = self.sheets.get(&sheet) else {
            return;
        };
        let cells = u64::from(area.rows()) * u64::from(area.columns());
        if cells <= deps.points.len() as u64 {
            for row in area.first_row..=area.last_row {
                for column in area.first_column..=area.last_column {
                    if let Some(points) = deps.points.get(&(row, column)) {
                        out.extend_from_slice(points);
                    }
                }
            }
        } else {
            for (&(row, column), points) in &deps.points {
                if area.contains(row, column) {
                    out.extend_from_slice(points);
                }
            }
        }
        for (column, intervals) in &deps.columns {
            if (area.first_column..=area.last_column).contains(column) {
                intervals.query_rows(area.first_row, area.last_row, out);
            }
        }
        for (wide, dep) in &deps.wide {
            if wide.intersects(&area) {
                out.push(*dep);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.sheets
            .values()
            .map(|deps| {
                deps.points.values().map(Vec::len).sum::<usize>()
                    + deps.columns.values().map(|c| c.items.len()).sum::<usize>()
                    + deps.wide.len()
            })
            .sum()
    }

    /// Keeps the edges `keep` says are still valid, and drops the rest.
    pub(crate) fn retain(&mut self, keep: impl Fn(&Dep) -> bool) {
        for deps in self.sheets.values_mut() {
            for points in deps.points.values_mut() {
                points.retain(&keep);
            }
            deps.points.retain(|_, points| !points.is_empty());
            for intervals in deps.columns.values_mut() {
                intervals.items.retain(|item| keep(&item.2));
                intervals.sorted = false;
            }
            deps.wide.retain(|(_, dep)| keep(dep));
        }
    }

    pub(crate) fn dependents(&self, at: CellAddress, out: &mut Vec<Dep>) {
        let Some(deps) = self.sheets.get(&at.sheet) else {
            return;
        };
        if let Some(points) = deps.points.get(&(at.row, at.column)) {
            out.extend_from_slice(points);
        }
        if let Some(intervals) = deps.columns.get(&at.column) {
            intervals.query(at.row, out);
        }
        for (area, dep) in &deps.wide {
            if area.contains(at.row, at.column) {
                out.push(*dep);
            }
        }
    }
}
