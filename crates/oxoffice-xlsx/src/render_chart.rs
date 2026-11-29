//! The values of a chart whose file carries no cache for them.
//!
//! ChartML caches are optional (openpyxl writes none), and a spreadsheet draws
//! the values of the cells a reference names, as Excel, LibreOffice and Google
//! Sheets do. The render reads those cells, the values it already draws (the
//! calculated ones included), into the copy of the chart it lays out. The part
//! is never given the caches: nothing here is written back.

use std::collections::{BTreeMap, BTreeSet};

use oxoffice_chart::{CT_ChartSpace, ReferencedCell};
use oxoffice_xlsx_formula::{AreaRef, Expr, Formula, Scope, Whole};
use oxoffice_xlsx_layout::ValueKind;
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::Worksheet;
use crate::read::MAX_BULK_CELLS;

/// The most cells one reference is read for: a series longer than this is
/// not drawn from the cells, and the chart says why.
const MAX_REFERENCE_CELLS: u64 = 100_000;

/// A names (`Sales`) resolved this deep stops: a name that names itself.
const MAX_NAME_DEPTH: usize = 8;

/// A range of one sheet, 0-based, by the sheet's position.
#[derive(Clone, Debug)]
struct Area {
    sheet: usize,
    range: CellRange,
}

impl Worksheet<'_> {
    /// Gives the references of `chart` that have no cache the values of the
    /// cells they name. A reference that cannot be read (another workbook, a
    /// computed formula, too many cells) is left as it is, and the chart is
    /// then not drawn, with its reference named.
    pub(crate) fn fill_chart_values(&self, chart: &mut CT_ChartSpace) {
        let formulas = chart.uncached_formulas();
        if formulas.is_empty() {
            return;
        }
        let mut areas: BTreeMap<String, Vec<Area>> = BTreeMap::new();
        let mut wanted: BTreeMap<usize, Vec<CellRange>> = BTreeMap::new();
        for formula in formulas {
            let Some(found) = self.chart_areas(&formula) else {
                continue;
            };
            for area in &found {
                wanted.entry(area.sheet).or_default().push(area.range);
            }
            areas.insert(formula, found);
        }
        // One read of each sheet, whatever the number of references.
        let mut cells: BTreeMap<(usize, u32, u32), ReferencedCell> = BTreeMap::new();
        let mut unread: BTreeSet<usize> = BTreeSet::new();
        for (position, ranges) in &wanted {
            let read = self.workbook.sheet_at(*position).and_then(|sheet| {
                let mut budget = MAX_BULK_CELLS;
                sheet.render_cells(ranges, &mut budget).ok()
            });
            let Some(read) = read else {
                unread.insert(*position);
                continue;
            };
            for cell in read {
                let referenced = match cell.kind {
                    ValueKind::Empty | ValueKind::Error => continue,
                    ValueKind::Number => match cell.number {
                        Some(value) => ReferencedCell::Number {
                            value,
                            text: cell.text,
                            format_code: cell.style.number_format.clone(),
                        },
                        None => continue,
                    },
                    ValueKind::Text | ValueKind::Boolean => ReferencedCell::Text(cell.text),
                };
                cells.insert((*position, cell.row, cell.column), referenced);
            }
        }
        chart.fill_uncached_references(|formula| {
            let found = areas.get(formula)?;
            if found.iter().any(|area| unread.contains(&area.sheet)) {
                return None;
            }
            let mut referenced = Vec::new();
            for area in found {
                for row in area.range.first.row..=area.range.last.row {
                    for column in area.range.first.column..=area.range.last.column {
                        referenced.push(
                            cells
                                .get(&(area.sheet, row, column))
                                .cloned()
                                .unwrap_or(ReferencedCell::Blank),
                        );
                    }
                }
            }
            Some(referenced)
        });
    }

    /// The ranges a chart formula names, `None` when it names none the
    /// render can read: a sheet of another workbook, a sheet that is gone, a
    /// formula that computes, or more cells than a chart is drawn from.
    fn chart_areas(&self, formula: &str) -> Option<Vec<Area>> {
        let parsed = Formula::parse(formula).ok()?;
        let mut areas = Vec::new();
        self.collect_areas(&parsed.root, None, 0, &mut areas)?;
        let mut total = 0u64;
        for area in &areas {
            let rows = u64::from(area.range.last.row - area.range.first.row) + 1;
            let columns = u64::from(area.range.last.column - area.range.first.column) + 1;
            total += rows * columns;
        }
        (total <= MAX_REFERENCE_CELLS).then_some(areas)
    }

    /// Adds the areas `expr` names to `areas`; `None` when it names something
    /// else. `within` is the sheet a name of that sheet is read on.
    fn collect_areas(
        &self,
        expr: &Expr,
        within: Option<&str>,
        depth: usize,
        areas: &mut Vec<Area>,
    ) -> Option<()> {
        match expr {
            Expr::Ref(reference) => {
                let sheet = match &reference.scope {
                    Scope::Sheet(name) => self.workbook.sheet(name)?,
                    Scope::Home => match within {
                        Some(name) => self.workbook.sheet(name)?,
                        None => self.workbook.sheet_at(self.position)?,
                    },
                    _ => return None,
                };
                areas.push(Area {
                    sheet: sheet.position(),
                    range: self.clipped(&sheet, &reference.area)?,
                });
                Some(())
            }
            Expr::Union(parts) => parts
                .iter()
                .try_for_each(|part| self.collect_areas(part, within, depth, areas)),
            Expr::Name(name) if depth < MAX_NAME_DEPTH => {
                // `[0]!Sales` is how a chart writes a name of its own workbook.
                let sheet = match &name.scope {
                    Scope::Sheet(sheet) => Some(sheet.as_str()),
                    Scope::Home | Scope::External(0, _) => within,
                    _ => return None,
                };
                let defined = self.workbook.names();
                let found = defined
                    .iter()
                    .find(|defined| {
                        defined.name.eq_ignore_ascii_case(&name.name)
                            && defined.scope.as_deref() == sheet
                    })
                    .or_else(|| {
                        defined.iter().find(|defined| {
                            defined.name.eq_ignore_ascii_case(&name.name) && defined.scope.is_none()
                        })
                    })?;
                let parsed = Formula::parse(&found.refers_to).ok()?;
                self.collect_areas(&parsed.root, found.scope.as_deref(), depth + 1, areas)
            }
            _ => None,
        }
    }

    /// The range an area names on `sheet`; a whole row or column reaches as
    /// far as the sheet has cells.
    fn clipped(&self, sheet: &Worksheet<'_>, area: &AreaRef) -> Option<CellRange> {
        let rect = area.resolve(0, 0)?;
        let mut range = CellRange::new(
            CellRef::new(rect.first_row, rect.first_column),
            CellRef::new(rect.last_row, rect.last_column),
        );
        if area.whole != Whole::No {
            let extent = sheet.render_extent().ok()??;
            range.last = CellRef::new(
                range.last.row.min(extent.last.row),
                range.last.column.min(extent.last.column),
            );
            range.first = CellRef::new(
                range.first.row.min(range.last.row),
                range.first.column.min(range.last.column),
            );
        }
        Some(range)
    }
}
