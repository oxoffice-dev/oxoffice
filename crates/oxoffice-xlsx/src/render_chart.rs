//! The values of a chart whose file carries no cache for them.
//!
//! ChartML caches are optional (openpyxl writes none), and a spreadsheet draws
//! the values of the cells a reference names, as Excel, LibreOffice and Google
//! Sheets do. The render reads those cells, the values it already draws (the
//! calculated ones included), into the copy of the chart it lays out. The part
//! is never given the caches: nothing here is written back.

use std::collections::{BTreeMap, BTreeSet};

use oxoffice_chart::{CT_ChartSpace, ReferencedCell};
use oxoffice_numfmt::{FormatOptions, Locale, NumberFormat, builtin_code};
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

/// A range of one sheet, 0-based, by the sheet's position, and the rows and
/// columns of it a chart that plots visible cells only leaves out.
#[derive(Clone, Debug)]
struct Area {
    sheet: usize,
    range: CellRange,
    hidden_rows: BTreeSet<u32>,
    hidden_columns: BTreeSet<u32>,
}

impl Worksheet<'_> {
    /// Gives the references of `chart` that have no cache the values of the
    /// cells they name. A reference that cannot be read (another workbook, a
    /// computed formula, too many cells) is left as it is, and the chart is
    /// then not drawn, with its reference named.
    pub(crate) fn fill_chart_values(&self, chart: &mut CT_ChartSpace, locale: Locale) {
        let formulas = chart.uncached_formulas();
        if formulas.is_empty() {
            return;
        }
        // `plotVisOnly`: Excel, LibreOffice and Google Sheets leave out the
        // cells of a hidden row or column (openpyxl writes it set).
        let visible_only = chart.chart.plot_vis_only;
        let mut areas: BTreeMap<String, Vec<Area>> = BTreeMap::new();
        let mut wanted: BTreeMap<usize, Vec<CellRange>> = BTreeMap::new();
        for formula in formulas {
            let Some(found) = self.chart_areas(&formula, visible_only) else {
                continue;
            };
            for area in &found {
                wanted.entry(area.sheet).or_default().push(area.range);
            }
            areas.insert(formula, found);
        }
        let options = FormatOptions::default()
            .with_date_system(match self.workbook.date_system() {
                crate::DateSystem::Date1900 => oxoffice_numfmt::DateSystem::Date1900,
                crate::DateSystem::Date1904 => oxoffice_numfmt::DateSystem::Date1904,
            })
            .with_locale(locale);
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
                        Some(value) => {
                            let format_code = cell
                                .style
                                .built_in_format
                                .and_then(|id| builtin_code(id, locale))
                                .map_or_else(|| cell.style.number_format.clone(), str::to_owned);
                            // The text a title or a category reads is the cell's
                            // as the locale shows it (the cell's own text is en-US).
                            let text = if locale == Locale::default() {
                                cell.text
                            } else {
                                NumberFormat::parse(&format_code)
                                    .unwrap_or_else(|_| NumberFormat::general())
                                    .format_number(value, &options)
                                    .text
                            };
                            ReferencedCell::Number {
                                value,
                                text,
                                format_code,
                            }
                        }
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
                    if area.hidden_rows.contains(&row) {
                        continue;
                    }
                    for column in area.range.first.column..=area.range.last.column {
                        if area.hidden_columns.contains(&column) {
                            continue;
                        }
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
    fn chart_areas(&self, formula: &str, visible_only: bool) -> Option<Vec<Area>> {
        let parsed = Formula::parse(formula).ok()?;
        let mut areas = Vec::new();
        self.collect_areas(&parsed.root, None, 0, &mut areas)?;
        let mut total = 0u64;
        for area in &areas {
            let rows = u64::from(area.range.last.row - area.range.first.row) + 1;
            let columns = u64::from(area.range.last.column - area.range.first.column) + 1;
            total += rows * columns;
        }
        if total > MAX_REFERENCE_CELLS {
            return None;
        }
        if visible_only {
            for area in &mut areas {
                let sheet = self.workbook.sheet_at(area.sheet)?;
                (area.hidden_rows, area.hidden_columns) = hidden_lines(&sheet, &area.range);
            }
        }
        Some(areas)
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
                // A whole row or column past the data names no cell.
                if let Some(range) = clipped(&sheet, &reference.area)? {
                    areas.push(Area {
                        sheet: sheet.position(),
                        range,
                        hidden_rows: BTreeSet::new(),
                        hidden_columns: BTreeSet::new(),
                    });
                }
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
                            && defined.scope.as_deref().map(str::to_lowercase)
                                == sheet.map(str::to_lowercase)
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
}

/// The range an area names on `sheet`: `None` when the sheet cannot say,
/// `Some(None)` when it names no cell. A whole row or column reaches as far
/// as the sheet has cells (its rows, and the columns its `dimension` says).
fn clipped(sheet: &Worksheet<'_>, area: &AreaRef) -> Option<Option<CellRange>> {
    let rect = area.resolve(0, 0)?;
    let mut range = CellRange::new(
        CellRef::new(rect.first_row, rect.first_column),
        CellRef::new(rect.last_row, rect.last_column),
    );
    if area.whole == Whole::No {
        return Some(Some(range));
    }
    let Some(extent) = sheet.render_extent().ok()? else {
        return Some(None);
    };
    if range.first.row > extent.last.row {
        return Some(None);
    }
    range.last.row = range.last.row.min(extent.last.row);
    let columns = sheet
        .render_child("dimension")
        .ok()?
        .and_then(|dimension| dimension.tag.get("ref"))
        .and_then(|reference| CellRange::parse(&reference))
        .map(|used| used.last.column);
    if let Some(last) = columns {
        if range.first.column > last {
            return Some(None);
        }
        range.last.column = range.last.column.min(last);
    }
    Some(Some(range))
}

/// The rows and columns of `range` that `sheet` hides, by hand, by a group
/// or by a filter; under `zeroHeight` a row the sheet does not write too.
fn hidden_lines(sheet: &Worksheet<'_>, range: &CellRange) -> (BTreeSet<u32>, BTreeSet<u32>) {
    let (first, last) = (range.first.row, range.last.row);
    let written = sheet
        .row_dimensions_in(first, last, true)
        .unwrap_or_default();
    let mut rows: BTreeSet<u32> = written
        .iter()
        .filter(|row| row.hidden)
        .map(|row| row.row)
        .collect();
    if sheet.sheet_format().is_ok_and(|format| format.zero_height) {
        let shown: BTreeSet<u32> = written
            .iter()
            .filter(|row| !row.hidden)
            .map(|row| row.row)
            .collect();
        rows.extend((first..=last).filter(|row| !shown.contains(row)));
    }
    let mut columns = BTreeSet::new();
    for run in sheet
        .column_dimensions()
        .unwrap_or_default()
        .iter()
        .filter(|run| run.hidden)
    {
        columns.extend(run.first.max(range.first.column)..=run.last.min(range.last.column));
    }
    (rows, columns)
}
