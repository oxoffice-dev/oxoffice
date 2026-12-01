//! The formula evaluator of the workbook family.
//!
//! [`Calc`] holds the dependency graph of a workbook's formulas, built over a
//! [`Source`] the facade implements. An edit gives it the cells it changed
//! ([`Calc::mark_dirty`], [`Calc::update`]) and [`Calc::recalculate_dirty`]
//! returns the values that are no longer what the source stores, the
//! ranges array formulas spill over, the formulas it could not calculate
//! (they keep their old value, as do the formulas that read them) and the
//! circular references. The evaluator does no I/O.

mod calc;
mod cellset;
mod criterion;
mod eval;
mod functions;
#[cfg(feature = "testing")]
#[doc(hidden)]
pub mod memory;
mod registry;
mod source;
#[cfg(test)]
mod tests;
mod value;

pub use calc::{
    Calc, CalcOptions, Outcome, SkipReason, Skipped, SpillResult, set_clock, system_time,
};
pub use criterion::Criterion;
pub use oxoffice_numfmt::DateTime;
pub use oxoffice_xlsx_formula::ErrorValue;
pub use registry::Registry;
pub use source::{
    Area, CellAddress, DateSystem, DefinedName, FormulaKind, FormulaSource, Hiding, NameScope,
    Source, TableInfo,
};
pub use value::{
    ArrayValue, MAX_ARRAY, Value, number_to_text, sort_order, text_to_number, text_to_number_at,
};
