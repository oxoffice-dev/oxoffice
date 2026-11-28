//! The test of a `COUNTIF` criterion, for what else filters cells the way
//! the function does: a number, text with `*` `?` `~`, or an operator
//! prefix, compared without regard to case.

use oxoffice_numfmt::DateSystem;
use oxoffice_xlsx_formula::ErrorValue;

use crate::Value;
use crate::eval::Conv;
use crate::functions::criteria::Matcher;

/// A criterion ready to test cells.
pub struct Criterion {
    matcher: Matcher,
    conv: Conv,
}

impl Criterion {
    /// The test `criterion` stands for, as `COUNTIF` reads it; an error for
    /// a text longer than 255 characters.
    pub fn new(criterion: &Value, system: DateSystem) -> Result<Criterion, ErrorValue> {
        let conv = Conv {
            system,
            year: crate::value::current_year(),
        };
        Ok(Criterion {
            matcher: Matcher::new(criterion, conv)?,
            conv,
        })
    }

    pub fn matches(&self, cell: &Value) -> bool {
        self.matcher.matches(cell, self.conv)
    }
}
