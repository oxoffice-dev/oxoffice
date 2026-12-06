//! Calculation: the workbook's formulas evaluated by `oxoffice-xlsx-calc`
//! over the staged sheets, and the values written back as cached values.
//!
//! The first edit of a workbook that holds formulas (or the first explicit
//! calculation) reads every cell once into a store and builds the graph; an
//! edit then patches the rows it wrote and hands the cells it changed to the
//! graph, and the call ends with the calculation of what they dirtied. A
//! workbook the file asked Excel to calculate on open (`fullCalcOnLoad`) is
//! calculated whole the first time.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use oxoffice_xlsx_calc as calc;
use oxoffice_xlsx_calc::{Calc, CalcOptions, CellAddress, FormulaKind, FormulaSource};
use oxoffice_xlsx_formula::{ErrorValue, MAX_COLUMNS};
use oxoffice_xlsx_oxml::namespaces::rel_types;
use oxoffice_xlsx_oxml::worksheet::{
    CT_Cell, CT_Row, CellChild, RangeFormula, RangeFormulaKind, RowChild, TextElement,
};
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element, Tag, format_f64, qualified, xstring};

pub use calc::SkipReason;

use crate::cell::Value;
use crate::read::related_parts;
use crate::sheet::SheetKind;
use crate::write::{RowIndex, is_bare, rebuild_row, widen_spans};
use crate::{DateSystem, Error, HiddenBy, Result, Workbook, Worksheet, WorksheetMut};

/// Whether Excel opens a workbook that has no calculation chain and no
/// `fullCalcOnLoad` without a word and shows the values we wrote (oracle
/// Q10, open). Until it says so, a save of a calculated workbook still asks
/// Excel to calculate it on open, as an edit always did.
pub(crate) const EXCEL_KEEPS_COMPUTED_VALUES: bool = false;

/// When the formulas of a workbook are calculated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Calculation {
    /// Every edit call ends with the calculation of what it dirtied.
    #[default]
    Automatic,
    /// Edits only note what they dirtied, until [`Workbook::recalculate`]:
    /// the cached values read as stale.
    Manual,
}

/// A formula that keeps its old value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub sheet: String,
    pub cell: CellRef,
    pub reason: SkipReason,
}

impl Skipped {
    /// The cell with its sheet, quoted as a formula writes it
    /// (`Sheet1!B2`, `'Q1 data'!B2`).
    pub fn address(&self) -> String {
        if self
            .sheet
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
        {
            format!("{}!{}", self.sheet, self.cell)
        } else {
            format!("'{}'!{}", self.sheet.replace('\'', "''"), self.cell)
        }
    }

    /// What to tell a caller whose edit left `skipped` formulas with their
    /// old cached values (so a figure read now may be stale): their count,
    /// the first reasons and the first `shown` cells. `None` when nothing
    /// was skipped.
    pub fn summary(skipped: &[Skipped], shown: usize) -> Option<String> {
        if skipped.is_empty() {
            return None;
        }
        let mut reasons: Vec<String> = Vec::new();
        for item in skipped {
            if item.reason != SkipReason::DependsOnSkipped {
                let reason = item.reason.to_string();
                if !reasons.contains(&reason) {
                    reasons.push(reason);
                }
            }
        }
        let why = reasons
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let why = if reasons.len() > 3 {
            format!("{why}, ...")
        } else {
            why
        };
        let cells = skipped
            .iter()
            .take(shown)
            .map(Skipped::address)
            .collect::<Vec<_>>()
            .join(", ");
        let more = match skipped.len().saturating_sub(shown) {
            0 => String::new(),
            rest => format!(" and {rest} more"),
        };
        let (count, noun, verb, own) = match skipped.len() {
            1 => (1, "formula", "keeps", "its old value"),
            count => (count, "formulas", "keep", "their old values"),
        };
        Some(format!(
            "{count} {noun} {verb} {own} ({why}): {cells}{more}"
        ))
    }
}

/// A cell and its sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellLocation {
    pub sheet: String,
    pub cell: CellRef,
}

/// What a calculation did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recalculation {
    /// The formulas calculated.
    pub computed: usize,
    /// The cells whose cached value changed (spilled cells included).
    pub changed: usize,
    /// The formulas that keep their old value, with the reason.
    pub skipped: Vec<Skipped>,
    /// The circular references found.
    pub cycles: Vec<Vec<CellLocation>>,
}

/// A cell as the evaluator reads it.
#[derive(Clone, Debug)]
pub(crate) struct Stored {
    pub value: calc::Value,
    pub formula: Option<FormulaSource>,
}

/// The cells of one sheet that hold something, by row then column.
#[derive(Clone, Debug, Default)]
pub(crate) struct SheetCells {
    rows: BTreeMap<u32, Vec<(u32, Stored)>>,
}

/// What the evaluator reads, besides the workbook's names and date system.
#[derive(Clone, Debug, Default)]
struct Data {
    sheets: Vec<SheetCells>,
    names: Vec<String>,
    tables: Vec<(String, calc::TableInfo)>,
    merges: Vec<Vec<calc::Area>>,
    /// The sheets whose protection is on.
    protected: Vec<bool>,
    /// The rows each sheet hides, and what hides them.
    hidden: Vec<std::collections::HashMap<u32, HiddenBy>>,
}

#[derive(Clone, Debug)]
struct Store {
    calc: Calc,
    data: Data,
}

/// The calculation state of a workbook.
#[derive(Clone, Debug, Default)]
pub(crate) struct CalcState {
    pub mode: Calculation,
    store: Option<Store>,
    formulas_written: bool,
    /// The file asked for a calculation on open: the first one is complete.
    pub first_complete: bool,
    /// Edits noted in manual mode and not calculated.
    pub pending: bool,
    /// This copy was calculated to be drawn, volatile formulas included: they
    /// are not out of date.
    pub rendered: bool,
    /// Why the cells could not be read for a calculation.
    broken: Option<String>,
    /// Whether Excel keeps the values a calculation wrote when it opens the
    /// workbook (oracle Q10).
    trusts: bool,
    chain_dropped: bool,
    /// The file opened with oxoffice's mark (its values are fresh) and no
    /// edit since could have changed a value: a save keeps the mark.
    opened_current: bool,
}

pub(crate) fn from_cell(value: &Value) -> calc::Value {
    match value {
        Value::Empty => calc::Value::Empty,
        Value::Number(number) => calc::Value::Number(*number),
        Value::Text(text) => calc::Value::Text(text.clone()),
        Value::Boolean(boolean) => calc::Value::Bool(*boolean),
        Value::Error(error) => {
            calc::Value::Error(ErrorValue::from_code(error.code()).unwrap_or(ErrorValue::Value))
        }
    }
}

fn area_of(range: CellRange) -> calc::Area {
    calc::Area {
        first_row: range.first.row,
        first_column: range.first.column,
        last_row: range.last.row,
        last_column: range.last.column,
    }
}

fn address(sheet: usize, cell: CellRef) -> CellAddress {
    CellAddress::new(sheet, cell.row, cell.column)
}

fn cell_ref(at: CellAddress) -> CellRef {
    CellRef::new(at.row, at.column)
}

impl Stored {
    /// The cell as the sheet part holds it: its value and its formula.
    pub(crate) fn of(
        cell: &CT_Cell,
        at: CellAddress,
        value: &Value,
        shared: Option<(CellAddress, Arc<str>)>,
    ) -> Stored {
        let formula = cell.formula().and_then(|formula| {
            let text: Arc<str> = formula.text.as_str().into();
            match formula.t().as_str() {
                "shared" => shared.map(|(master, text)| FormulaSource {
                    text,
                    kind: FormulaKind::Shared { master },
                }),
                "array" => {
                    let range = formula
                        .reference()
                        .map_or(calc::Area::cell(at.row, at.column), area_of);
                    Some(FormulaSource {
                        text,
                        kind: if cell.tag.get("cm").is_some() {
                            FormulaKind::Dynamic { range: Some(range) }
                        } else {
                            FormulaKind::Array { range }
                        },
                    })
                }
                "dataTable" => Some(FormulaSource {
                    text,
                    kind: FormulaKind::DataTable,
                }),
                _ => (!formula.text.is_empty()).then_some(FormulaSource {
                    text,
                    kind: FormulaKind::Plain,
                }),
            }
        });
        Stored {
            value: from_cell(value),
            formula,
        }
    }
}

impl CalcState {
    /// Notes an edit that may change a value the graph does not see.
    pub(crate) fn values_changed(&mut self) {
        self.opened_current = false;
    }

    pub(crate) fn trusts_computed_values(&self) -> bool {
        self.trusts
    }

    /// Whether the calculation chain was removed already; notes it removed.
    pub(crate) fn chain_dropped(&mut self) -> bool {
        std::mem::replace(&mut self.chain_dropped, true)
    }

    /// Forgets the graph, after a change it does not follow (a sheet added):
    /// the next calculation reads the workbook again and calculates it whole.
    pub(crate) fn invalidate(&mut self) {
        if self.store.take().is_some() {
            self.first_complete = true;
        }
    }

    /// The state of a workbook as it opens: calculated whole at its first
    /// calculation when the file asks Excel to calculate it on open.
    pub(crate) fn opened(asks_to_calculate: bool, marked_current: bool) -> CalcState {
        CalcState {
            first_complete: asks_to_calculate,
            opened_current: marked_current,
            trusts: EXCEL_KEEPS_COMPUTED_VALUES,
            ..CalcState::default()
        }
    }
}

impl Data {
    fn set(&mut self, sheet: usize, row: u32, column: u32, stored: Option<Stored>) {
        let rows = &mut self.sheets[sheet].rows;
        let cells = rows.entry(row).or_default();
        match (cells.binary_search_by_key(&column, |c| c.0), stored) {
            (Ok(at), Some(stored)) => cells[at].1 = stored,
            (Ok(at), None) => {
                cells.remove(at);
            }
            (Err(at), Some(stored)) => cells.insert(at, (column, stored)),
            (Err(_), None) => {}
        }
        if cells.is_empty() {
            rows.remove(&row);
        }
    }
}

/// Evaluates a formula in a list of cells of a sheet, as the rules of a
/// conditional format are: see [`Calc::evaluate_in`].
#[cfg(feature = "render")]
pub(crate) struct Evaluator<'a> {
    workbook: &'a Workbook,
    /// The store built for this evaluation, when the workbook holds none.
    owned: Option<Store>,
    options: CalcOptions,
}

#[cfg(feature = "render")]
impl Evaluator<'_> {
    pub(crate) fn formula_in(
        &self,
        sheet: usize,
        formula: &str,
        base: CellRef,
        cells: &[CellRef],
    ) -> Vec<std::result::Result<calc::Value, calc::SkipReason>> {
        let store = self
            .owned
            .as_ref()
            .or(self.workbook.calc.store.as_ref())
            .expect("a store");
        let view = View {
            workbook: self.workbook,
            data: &store.data,
        };
        let cells: Vec<CellAddress> = cells.iter().map(|cell| address(sheet, *cell)).collect();
        store
            .calc
            .evaluate_in(&view, &self.options, formula, address(sheet, base), &cells)
    }
}

/// The workbook as the evaluator sees it.
struct View<'a> {
    workbook: &'a Workbook,
    data: &'a Data,
}

impl calc::Source for View<'_> {
    fn sheet_names(&self) -> &[String] {
        &self.data.names
    }

    fn cells(&self, sheet: usize, area: calc::Area, f: &mut dyn FnMut(CellAddress, &calc::Value)) {
        let Some(cells) = self.data.sheets.get(sheet) else {
            return;
        };
        for (&row, cells) in cells.rows.range(area.first_row..=area.last_row) {
            let start = cells.partition_point(|(column, _)| *column < area.first_column);
            for (column, stored) in &cells[start..] {
                if *column > area.last_column {
                    break;
                }
                f(CellAddress::new(sheet, row, *column), &stored.value);
            }
        }
    }

    fn formulas(&self, f: &mut dyn FnMut(CellAddress, FormulaSource)) {
        for (sheet, cells) in self.data.sheets.iter().enumerate() {
            for (&row, cells) in &cells.rows {
                for (column, stored) in cells {
                    if let Some(formula) = &stored.formula {
                        f(CellAddress::new(sheet, row, *column), formula.clone());
                    }
                }
            }
        }
    }

    fn formula(&self, at: CellAddress) -> Option<FormulaSource> {
        let cells = self.data.sheets.get(at.sheet as usize)?.rows.get(&at.row)?;
        let found = cells.binary_search_by_key(&at.column, |c| c.0).ok()?;
        cells[found].1.formula.clone()
    }

    fn name(&self, scope: calc::NameScope<'_>, name: &str) -> Option<calc::DefinedName> {
        let (sheet, workbook) = match scope {
            calc::NameScope::Cell(sheet) => (Some(sheet), true),
            calc::NameScope::Sheet(sheet) => (Some(self.workbook.sheet(sheet)?.position()), false),
            calc::NameScope::Workbook => (None, true),
        };
        let lower = name.to_lowercase();
        let named = || {
            self.workbook
                .workbook
                .defined_names()
                .filter(|defined| defined.name().to_lowercase() == lower)
        };
        let found = sheet
            .and_then(|sheet| named().find(|d| d.local_sheet_id() == u32::try_from(sheet).ok()))
            .or_else(|| {
                workbook
                    .then(|| named().find(|d| d.local_sheet_id().is_none()))
                    .flatten()
            })?;
        Some(calc::DefinedName {
            formula: found.text(),
        })
    }

    fn table(&self, name: &str) -> Option<calc::TableInfo> {
        self.data
            .tables
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, info)| info.clone())
    }

    fn row_hidden(&self, sheet: usize, row: u32) -> Option<calc::Hiding> {
        let rows = self.data.hidden.get(sheet)?;
        Some(match rows.get(&row) {
            None => calc::Hiding::Shown,
            Some(HiddenBy::Manual) => calc::Hiding::Manual,
            Some(HiddenBy::Filter) => calc::Hiding::Filter,
        })
    }

    fn table_at(&self, sheet: usize, row: u32, column: u32) -> Option<calc::TableInfo> {
        self.data
            .tables
            .iter()
            .map(|(_, info)| info)
            .find(|info| {
                info.sheet == sheet
                    && [Some(info.data), info.header, info.totals]
                        .into_iter()
                        .flatten()
                        .any(|area| area.contains(row, column))
            })
            .cloned()
    }

    fn date_system(&self) -> calc::DateSystem {
        match self.workbook.date_system() {
            DateSystem::Date1900 => calc::DateSystem::Date1900,
            DateSystem::Date1904 => calc::DateSystem::Date1904,
        }
    }

    fn protected(&self, sheet: usize) -> bool {
        self.data.protected.get(sheet).copied().unwrap_or(false)
    }

    fn merged(&self, sheet: usize, area: calc::Area) -> bool {
        self.data
            .merges
            .get(sheet)
            .is_some_and(|merges| merges.iter().any(|merge| merge.intersects(&area)))
    }
}

impl Workbook {
    /// Whether a save leaves Excel to open the workbook without calculating
    /// it when every formula was calculated (Excel keeps the values: oracle
    /// Q10). Off until that answer is in; for the tests of what follows.
    #[doc(hidden)]
    pub fn trust_computed_values(&mut self, trust: bool) {
        self.calc.trusts = trust;
    }

    /// How the formulas are calculated: after each edit, or when asked. The
    /// mode is saved (`calcPr calcMode`): a new workbook set to manual, like an
    /// opened one, reopens manual.
    pub fn calculation(&self) -> Calculation {
        self.calc.mode
    }

    /// Sets when the formulas are calculated, and saves it (`calcPr
    /// calcMode`): the file reopens in this mode, in oxoffice and in Excel.
    /// Going back to [`Calculation::Automatic`] calculates what manual edits
    /// dirtied, and, as Excel does, the whole workbook when its file was
    /// saved manual without a calculation (`calcOnSave="0"`) and nothing
    /// calculated it since: a formula the evaluator cannot compute then
    /// keeps [`Workbook::recalculation_needed`] true. Set back to the mode
    /// the file has, the workbook part is as it was read.
    pub fn set_calculation(&mut self, mode: Calculation) -> Result<()> {
        let manual = mode == Calculation::Manual;
        let was_manual = self
            .workbook
            .calc_pr()
            .is_some_and(|calc| calc.calc_mode() == "manual");
        // Without `calcMode="manual"` the part no longer says the values
        // may be stale: they are calculated instead.
        let whole = !manual && was_manual && self.calc.first_complete;
        if was_manual != manual {
            self.workbook.set_manual_calculation(manual);
            self.edited |= self.workbook.part().is_changed();
        }
        let calculated = self.set_session_calculation(mode).and_then(|()| {
            if whole && self.calc.first_complete {
                self.calculate(false, CalcOptions::default()).map(drop)
            } else {
                Ok(())
            }
        });
        if calculated.is_err() {
            // The file still asks Excel to calculate what was not.
            self.require_calculation();
        }
        calculated
    }

    /// As [`Workbook::set_calculation`] for this session only: the saved file
    /// keeps the mode it has, and going back to automatic calculates only
    /// what manual edits dirtied (a file that asks for a calculation keeps
    /// asking, and its first calculation is whole). For a batch of edits
    /// calculated once, or a command asked not to calculate.
    pub fn set_session_calculation(&mut self, mode: Calculation) -> Result<()> {
        self.calc.mode = mode;
        if mode == Calculation::Automatic && self.calc.pending {
            self.calculate(false, CalcOptions::default())?;
        }
        Ok(())
    }

    /// Calculates what edits dirtied and the volatile formulas, writes the
    /// values as the formulas' cached values and gives what was done.
    pub fn recalculate(&mut self) -> Result<Recalculation> {
        self.recalculate_with(CalcOptions::default())
    }

    /// As [`Workbook::recalculate`], with a fixed clock or seed, or every
    /// formula calculated ([`CalcOptions::everything`]).
    pub fn recalculate_with(&mut self, options: CalcOptions) -> Result<Recalculation> {
        self.calculate(true, options)
    }

    /// The formulas that keep an old value the last calculation could not
    /// replace.
    pub fn skipped_formulas(&self) -> Vec<Skipped> {
        let Some(store) = &self.calc.store else {
            return Vec::new();
        };
        store
            .calc
            .skipped()
            .into_iter()
            .map(|skipped| Skipped {
                sheet: self.sheets[skipped.cell.sheet as usize].name.clone(),
                cell: cell_ref(skipped.cell),
                reason: skipped.reason,
            })
            .collect()
    }

    /// Whether the last calculation computed every formula of the workbook:
    /// nothing pending, nothing skipped, the first full calculation done.
    pub(crate) fn every_formula_calculated(&self) -> bool {
        !self.calc.pending
            && !self.calc.first_complete
            && self
                .calc
                .store
                .as_ref()
                .is_some_and(|store| store.calc.skipped().is_empty())
    }

    /// Whether a save may write the mark that the values are fresh: every
    /// formula was calculated, or the file opened with the mark and nothing
    /// since could change a value (an edit that does goes through the graph,
    /// which then calculates or is pending, or calls
    /// [`CalcState::values_changed`]).
    pub(crate) fn values_fresh(&self) -> bool {
        self.every_formula_calculated()
            || (self.calc.opened_current
                && self.calc.broken.is_none()
                && !self.calc.pending
                && !self.calc.first_complete
                && self.calc.store.is_none())
    }

    /// Calculates the workbook when a read of formula values (a filter, a
    /// sort) cannot know they are current, in automatic mode only: manual
    /// mode asked for no calculation. A calculation that cannot be made
    /// leaves the caller to refuse, naming the cell.
    pub(crate) fn calculate_for_values(&mut self) {
        // A file nothing flags stale (XlsxWriter, openpyxl, Excel) may still
        // hold no value or an old one: only oxoffice's mark, or a calculation
        // of every formula, says the values are current.
        let current = self.workbook.values_marked_current() || self.every_formula_calculated();
        if current || self.calc.mode != Calculation::Automatic || !self.holds_formula() {
            return;
        }
        let options = CalcOptions {
            everything: true,
            ..CalcOptions::default()
        };
        let _ = self.calculate(true, options);
    }

    /// Whether a render must calculate a copy of the workbook before it
    /// draws: the values are not known current (the file asks for a
    /// calculation on open, or a formula holds no cached value), in
    /// automatic mode only, as a manual workbook asked for no calculation.
    /// What carries the mark is current. An edit made in this session
    /// calculated what it touched, not the formulas it never read, so a
    /// formula still without a value asks for the calculation whoever edited.
    #[cfg(feature = "render")]
    pub(crate) fn render_needs_calculation(&self) -> bool {
        if self.calc.mode != Calculation::Automatic
            || !self.holds_formula()
            || self.workbook.values_marked_current()
        {
            return false;
        }
        (!self.calculated_in_session() && self.recalculation_needed())
            || self.formula_without_value()
    }

    /// Whether a calculation of every formula ran in this session (the
    /// first one of a file that asks, or of a render's copy), nothing is
    /// waiting for one, and edits since went through the graph.
    #[cfg(feature = "render")]
    pub(crate) fn calculated_in_session(&self) -> bool {
        self.calc.store.is_some() && !self.calc.pending && !self.calc.first_complete
    }

    /// Whether a formula of a sheet holds no cached value.
    #[cfg(feature = "render")]
    fn formula_without_value(&self) -> bool {
        self.sheets().any(|sheet| {
            sheet.kind() == SheetKind::Worksheet
                && sheet.holds_formula_without_value().unwrap_or(false)
        })
    }

    /// Calculates every formula of this copy, to draw it: the values are then
    /// current, and the render counts only the formulas it could not
    /// calculate. A calculation that cannot be made leaves the cached values.
    #[cfg(feature = "render")]
    pub(crate) fn calculate_for_render(&mut self, mut options: CalcOptions) {
        options.everything = true;
        if self.calculate(true, options).is_ok() {
            self.workbook.mark_values_current(true);
            self.calc.rendered = true;
        }
    }

    /// What evaluates the formulas of a render's rules over the values the
    /// workbook holds now.
    #[cfg(feature = "render")]
    pub(crate) fn evaluator(&self, options: CalcOptions) -> Result<Evaluator<'_>> {
        let owned = match self.calc.store {
            Some(_) => None,
            None => Some(self.build_store()?),
        };
        Ok(Evaluator {
            workbook: self,
            owned,
            options,
        })
    }

    /// Whether a formula keeps an old value the last calculation could not
    /// replace.
    pub(crate) fn is_skipped(&self, sheet: usize, cell: CellRef) -> bool {
        self.calc
            .store
            .as_ref()
            .is_some_and(|store| store.calc.is_skipped(address(sheet, cell)))
    }

    fn build_store(&self) -> Result<Store> {
        let mut data = Data::default();
        for sheet in self.sheets() {
            let worksheet = sheet.kind() == SheetKind::Worksheet;
            data.names.push(sheet.name().to_owned());
            data.sheets.push(SheetCells {
                rows: if worksheet {
                    sheet.calc_rows(0, u32::MAX)?
                } else {
                    BTreeMap::new()
                },
            });
            data.merges
                .push(sheet.merged_ranges()?.into_iter().map(area_of).collect());
            data.protected.push(
                worksheet
                    && sheet
                        .root_child("sheetProtection")?
                        .is_some_and(|element| element.tag.bool("sheet").unwrap_or(false)),
            );
            data.hidden.push(if worksheet {
                sheet
                    .hidden_rows()?
                    .into_iter()
                    .map(|hidden| (hidden.row, hidden.by))
                    .collect()
            } else {
                Default::default()
            });
            if !worksheet {
                continue;
            }
            for part in related_parts(&self.package, &sheet.entry().part, rel_types::TABLE) {
                let bytes = self
                    .package
                    .get_part(&part)
                    .ok_or_else(|| Error::MissingPart { part: part.clone() })?;
                let table = Element::parse(bytes).map_err(|error| Error::MalformedPart {
                    part: part.clone(),
                    message: error.to_string(),
                })?;
                if let Some(info) = table_info(&table, sheet.position()) {
                    data.tables.push(info);
                }
            }
        }
        let view = View {
            workbook: self,
            data: &data,
        };
        let calc = Calc::build(&view);
        Ok(Store { calc, data })
    }

    /// Takes what an edit wrote into the graph: the rows are read again, and
    /// the cells written are dirty (a formula the graph is given). The call
    /// ends with the calculation of what they dirtied, in automatic mode.
    pub(crate) fn cells_written(
        &mut self,
        position: usize,
        cells: &[CellRef],
        rows: &BTreeSet<u32>,
        formula_written: bool,
    ) -> Result<()> {
        self.calc.formulas_written |= formula_written;
        if self.calc.store.is_none() && !(self.calc.formulas_written || self.holds_formula()) {
            return Ok(());
        }
        if self.calc.broken.is_some() {
            self.require_calculation();
            return Ok(());
        }
        let fresh = self.calc.store.is_none();
        if fresh {
            match self.build_store() {
                Ok(store) => self.calc.store = Some(store),
                Err(error) => {
                    self.calc.broken = Some(error.to_string());
                    self.require_calculation();
                    return Ok(());
                }
            }
        } else {
            let mut patched = BTreeMap::new();
            for &row in rows {
                let sheet = Worksheet {
                    workbook: &*self,
                    position,
                };
                patched.insert(row, sheet.calc_rows(row, row)?);
            }
            let store = self.calc.store.as_mut().expect("a store");
            for (row, mut read) in patched {
                match read.remove(&row) {
                    Some(cells) => store.data.sheets[position].rows.insert(row, cells),
                    None => store.data.sheets[position].rows.remove(&row),
                };
            }
        }
        let store = self.calc.store.as_mut().expect("a store");
        for &cell in cells {
            let at = address(position, cell);
            let formula = {
                let cells = store.data.sheets[position].rows.get(&cell.row);
                cells
                    .and_then(|cells| {
                        cells
                            .binary_search_by_key(&cell.column, |c| c.0)
                            .ok()
                            .map(|i| &cells[i].1)
                    })
                    .and_then(|stored| stored.formula.clone())
            };
            match formula {
                Some(formula) if !fresh => store.calc.update_source(at, Some(formula)),
                None if !fresh && store.calc.has_formula(at) => store.calc.update_source(at, None),
                _ => store.calc.mark_dirty(&[at]),
            }
        }
        if self.calc.mode == Calculation::Automatic {
            self.calculate(false, CalcOptions::default())?;
        } else {
            // The save asks Excel to calculate what is not calculated.
            self.calc.pending = true;
        }
        Ok(())
    }

    /// Takes a change of which rows a sheet hides into the graph: the
    /// hidden rows of the sheet are read again and what reads the cells of
    /// the rows that changed (`SUBTOTAL` and `AGGREGATE` among it) is dirty. The call ends with
    /// the calculation of what that dirtied, in automatic mode.
    pub(crate) fn rows_hidden_changed(&mut self, position: usize, rows: &[u32]) -> Result<()> {
        if self.calc.broken.is_some() {
            self.require_calculation();
            return Ok(());
        }
        if self.calc.store.is_none() {
            if !self.holds_formula() {
                return Ok(());
            }
            match self.build_store() {
                Ok(store) => self.calc.store = Some(store),
                Err(error) => {
                    self.calc.broken = Some(error.to_string());
                    self.require_calculation();
                    return Ok(());
                }
            }
        }
        let hidden: std::collections::HashMap<u32, HiddenBy> = (Worksheet {
            workbook: &*self,
            position,
        })
        .hidden_rows()?
        .into_iter()
        .map(|hidden| (hidden.row, hidden.by))
        .collect();
        let store = self.calc.store.as_mut().expect("a store");
        store.data.hidden[position] = hidden;
        // The cells of the rows that changed are dirty, and the `SUBTOTAL`
        // and `AGGREGATE` that read them with them; a row that holds nothing
        // changes no result.
        let mut readers = Vec::new();
        for row in rows {
            if let Some(cells) = store.data.sheets[position].rows.get(row) {
                readers.extend(
                    cells
                        .iter()
                        .map(|(column, _)| address(position, CellRef::new(*row, *column))),
                );
            }
        }
        if readers.is_empty() {
            return Ok(());
        }
        store.calc.mark_dirty(&readers);
        if self.calc.mode == Calculation::Automatic {
            self.calculate(false, CalcOptions::default())?;
        } else {
            self.calc.pending = true;
        }
        Ok(())
    }

    pub(crate) fn calculate(
        &mut self,
        volatile: bool,
        mut options: CalcOptions,
    ) -> Result<Recalculation> {
        if let Some(message) = &self.calc.broken {
            return Err(Error::Refused(format!(
                "the cells cannot be read for a calculation: {message}"
            )));
        }
        if self.calc.store.is_none() {
            if !(self.holds_formula() || self.calc.formulas_written) {
                return Ok(Recalculation::default());
            }
            self.calc.store = Some(self.build_store()?);
        }
        let mut store = self.calc.store.take().expect("a store");
        options.everything |= std::mem::take(&mut self.calc.first_complete);
        let outcome = {
            let view = View {
                workbook: &*self,
                data: &store.data,
            };
            if volatile {
                store.calc.recalculate(&view, &options)
            } else {
                store.calc.recalculate_dirty(&view, &options)
            }
        };
        let applied = self.write_outcome(&mut store, &outcome);
        self.calc.store = Some(store);
        self.calc.pending = false;
        applied?;
        if !outcome.skipped.is_empty() || !self.calc.trusts {
            self.require_calculation();
        }
        let name = |cell: CellAddress| self.sheets[cell.sheet as usize].name.clone();
        Ok(Recalculation {
            computed: outcome.computed,
            changed: outcome.values.len(),
            skipped: outcome
                .skipped
                .iter()
                .map(|skipped| Skipped {
                    sheet: name(skipped.cell),
                    cell: cell_ref(skipped.cell),
                    reason: skipped.reason.clone(),
                })
                .collect(),
            cycles: outcome
                .cycles
                .iter()
                .map(|cycle| {
                    cycle
                        .iter()
                        .map(|cell| CellLocation {
                            sheet: name(*cell),
                            cell: cell_ref(*cell),
                        })
                        .collect()
                })
                .collect(),
        })
    }

    /// Stages the values of an outcome as the cached values of their cells,
    /// and the new ranges of the dynamic arrays that spilled.
    fn write_outcome(&mut self, store: &mut Store, outcome: &calc::Outcome) -> Result<()> {
        let mut by_row: BTreeMap<(u32, u32), Vec<(u32, &calc::Value)>> = BTreeMap::new();
        for (at, value) in &outcome.values {
            by_row
                .entry((at.sheet, at.row))
                .or_default()
                .push((at.column, value));
        }
        let mut touched: BTreeMap<u32, CellRange> = BTreeMap::new();
        for ((sheet, number), items) in by_row {
            let position = sheet as usize;
            let mut sheet_mut = WorksheetMut {
                workbook: self,
                position,
            };
            let prefix = sheet_mut.prefix()?;
            let mut rows = sheet_mut.rows_in(number, number)?;
            let before = rows.get(&number).cloned();
            let row = rows.remove(&number).unwrap_or_else(|| {
                let mut tag = Tag::new(&qualified(&prefix, "row"));
                tag.set("r", Some(&(number + 1).to_string()));
                CT_Row {
                    tag,
                    children: Vec::new(),
                }
            });
            let mut row = row;
            let index = RowIndex::new(&row);
            let (mut added, mut removed) = (Vec::new(), Vec::new());
            for (column, value) in items {
                match index.columns.get(&column) {
                    Some(&child) => {
                        let RowChild::Cell(cell) = &mut row.children[child] else {
                            continue;
                        };
                        set_cached(cell, value, &prefix);
                        if matches!(value, calc::Value::Empty) && is_bare(cell) {
                            removed.push(child);
                        }
                    }
                    None if !matches!(value, calc::Value::Empty) => {
                        let at = CellRef::new(number, column);
                        let mut tag = Tag::new(&qualified(&prefix, "c"));
                        tag.set("r", Some(&at.to_string()));
                        let style = sheet_mut.read().absent_style(Some(&row), column)?;
                        if style != 0 {
                            tag.set("s", Some(&style.to_string()));
                        }
                        let mut cell = CT_Cell {
                            tag,
                            children: Vec::new(),
                        };
                        set_cached(&mut cell, value, &prefix);
                        added.push((column, cell));
                        let range = CellRange::new(at, at);
                        touched
                            .entry(sheet)
                            .and_modify(|t| *t = crate::write::union(*t, range))
                            .or_insert(range);
                    }
                    None => {}
                }
                let stored = store.data.sheets[position]
                    .rows
                    .get(&number)
                    .and_then(|cells| {
                        cells
                            .binary_search_by_key(&column, |c| c.0)
                            .ok()
                            .map(|i| cells[i].1.formula.clone())
                    });
                let formula = stored.flatten();
                let value = value.clone();
                let keep = formula.is_some() || !matches!(value, calc::Value::Empty);
                store.data.set(
                    position,
                    number,
                    column,
                    keep.then_some(Stored { value, formula }),
                );
            }
            if !added.is_empty() || !removed.is_empty() {
                rebuild_row(&mut row, number, added, &removed, index.ascending);
            }
            widen_spans(&mut row);
            sheet_mut.stage_rows(vec![(number, before, row)]);
        }
        for (sheet, range) in touched {
            WorksheetMut {
                workbook: self,
                position: sheet as usize,
            }
            .widen_dimension(range)?;
        }
        for spill in &outcome.spills {
            self.write_spill(store, spill)?;
        }
        Ok(())
    }

    /// The `ref` of a dynamic array formula, as its spill now is.
    fn write_spill(&mut self, store: &mut Store, spill: &calc::SpillResult) -> Result<()> {
        let anchor = spill.anchor;
        let position = anchor.sheet as usize;
        let at = cell_ref(anchor);
        let range = match spill.new {
            Some(new) => CellRange::new(
                CellRef::new(new.first_row, new.first_column),
                CellRef::new(new.last_row, new.last_column),
            ),
            None => CellRange::new(at, at),
        };
        let mut sheet_mut = WorksheetMut {
            workbook: self,
            position,
        };
        let mut rows = sheet_mut.rows_in(anchor.row, anchor.row)?;
        let Some(row) = rows.get_mut(&anchor.row) else {
            return Ok(());
        };
        let before = row.clone();
        let reference = if range.first == range.last {
            at.to_string()
        } else {
            range.to_string()
        };
        let mut changed = false;
        for (column, cell) in crate::read::columns_mut(row) {
            if column != anchor.column {
                continue;
            }
            for child in &mut cell.children {
                if let CellChild::Formula(formula) = child
                    && formula.t() == "array"
                    && formula.tag.get("ref").as_deref() != Some(reference.as_str())
                {
                    formula.tag.set("ref", Some(&reference));
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(());
        }
        let after = rows.remove(&anchor.row).expect("the row");
        sheet_mut.stage_rows(vec![(anchor.row, Some(before), after)]);
        let entry = &mut self.sheets[position];
        let formula = RangeFormula {
            cell: at,
            range,
            kind: RangeFormulaKind::Array,
            volatile: false,
        };
        if let Some(lookup) = entry.ranges.get_mut() {
            lookup.remove(at);
            lookup.insert(&formula);
        }
        entry.array_edits.insert(at, Some(formula));
        if let Some(cells) = store.data.sheets[position].rows.get_mut(&anchor.row)
            && let Ok(found) = cells.binary_search_by_key(&anchor.column, |c| c.0)
            && let Some(source) = &mut cells[found].1.formula
        {
            source.kind = FormulaKind::Dynamic {
                range: Some(area_of(range)),
            };
        }
        Ok(())
    }
}

/// Replaces the cached value of a cell: `v` and `t`, nothing else.
fn set_cached(cell: &mut CT_Cell, value: &calc::Value, prefix: &str) {
    cell.children
        .retain(|child| !matches!(child, CellChild::Value(_) | CellChild::InlineString(_)));
    cell.tag.set("t", None);
    let text = match value {
        calc::Value::Empty => return,
        calc::Value::Number(number) => format_f64(*number),
        calc::Value::Text(text) => {
            cell.tag.set("t", Some("str"));
            text.clone()
        }
        calc::Value::Bool(boolean) => {
            cell.tag.set("t", Some("b"));
            if *boolean { "1" } else { "0" }.to_owned()
        }
        calc::Value::Error(error) => {
            cell.tag.set("t", Some("e"));
            error.code().to_owned()
        }
        calc::Value::Array(array) => return set_cached(cell, array.get(0, 0), prefix),
    };
    let element = CellChild::Value(TextElement {
        tag: Tag::new(&qualified(prefix, "v")),
        text,
    });
    // After the formula, before the rest.
    let at = cell
        .children
        .iter()
        .position(|child| matches!(child, CellChild::Formula(_)))
        .map_or(0, |at| at + 1);
    cell.children.insert(at, element);
}

fn table_info(table: &Element, sheet: usize) -> Option<(String, calc::TableInfo)> {
    let range = CellRange::parse(&table.tag.get("ref")?)?;
    let headers = table.tag.u32("headerRowCount").unwrap_or(1);
    let totals = table.tag.u32("totalsRowCount").unwrap_or(0);
    let columns: Vec<String> = table
        .child("tableColumns")?
        .elements_named("tableColumn")
        .map(|column| xstring::decode(&column.tag.get("name").unwrap_or_default()).into_owned())
        .collect();
    let area = area_of(range);
    let rows = |first: u32, last: u32| calc::Area {
        first_row: first,
        last_row: last,
        ..area
    };
    let data_first = area.first_row + headers;
    let data_last = area.last_row.checked_sub(totals)?;
    if data_first > data_last || area.last_column >= MAX_COLUMNS {
        return None;
    }
    Some((
        table
            .tag
            .get("displayName")
            .or_else(|| table.tag.get("name"))?,
        calc::TableInfo {
            sheet,
            header: (headers > 0).then(|| rows(area.first_row, area.first_row + headers - 1)),
            data: rows(data_first, data_last),
            totals: (totals > 0).then(|| rows(data_last + 1, area.last_row)),
            columns,
        },
    ))
}

impl<'a> Worksheet<'a> {
    /// The cells of rows `first..=last` that hold something, as the
    /// evaluator reads them.
    pub(crate) fn calc_rows(
        &self,
        first: u32,
        last: u32,
    ) -> Result<BTreeMap<u32, Vec<(u32, Stored)>>> {
        let mut found = BTreeMap::new();
        let mut groups: std::collections::HashMap<u32, Arc<str>> = Default::default();
        let (_, index) = self.index()?;
        for (number, row) in self.rows_in(first, last)? {
            let mut cells = Vec::new();
            for (column, cell) in crate::read::columns(&row) {
                if !crate::read::holds_content(cell) {
                    continue;
                }
                let at = CellAddress::new(self.position, number, column);
                let value = self.cached_value(cell, CellRef::new(number, column))?;
                let shared = match cell.formula().filter(|formula| formula.t() == "shared") {
                    Some(formula) => {
                        let master = formula
                            .si()
                            .and_then(|si| index.shared_formulas.get(&si).map(|m| (si, m)))
                            .ok_or_else(|| Error::MalformedPart {
                                part: self.entry().part.clone(),
                                message: format!("cell {} is a member of a shared formula the sheet does not hold", cell_ref(at)),
                            })?;
                        let text = groups
                            .entry(master.0)
                            .or_insert_with(|| master.1.text.as_str().into())
                            .clone();
                        Some((address(self.position, master.1.cell), text))
                    }
                    None => None,
                };
                cells.push((column, Stored::of(cell, at, &value, shared)));
            }
            cells.sort_by_key(|cell| cell.0);
            if !cells.is_empty() {
                found.insert(number, cells);
            }
        }
        Ok(found)
    }
}
