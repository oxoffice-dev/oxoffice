//! The tier-1 functions, one file per group: each registers its rows in the
//! table [`Registry::tier1`] builds. A test checks every name is in the
//! argument table of `oxoffice-xlsx-formula` with the same arity.

mod aggregate;
mod criteria;
mod logic;
mod math;
mod text;

use oxoffice_xlsx_formula::ErrorValue;

use crate::registry::{Arg, ArgKind, Body, Eager, FunctionDef, Registry};
use crate::value::Value;

impl Registry {
    /// The functions of tier 1.
    pub fn tier1() -> Registry {
        let mut registry = Registry::default();
        math::register(&mut registry);
        aggregate::register(&mut registry);
        logic::register(&mut registry);
        text::register(&mut registry);
        registry
    }
}

/// One row of the table: a function, its arity, how each argument is taken
/// and its body.
pub(crate) fn row(
    registry: &mut Registry,
    (name, min, max): (&'static str, usize, usize),
    args: &'static [ArgKind],
    body: Body,
) {
    registry.add(FunctionDef {
        name,
        min,
        max,
        args,
        volatile: false,
        dynamic: false,
        body,
    });
}

/// A row whose body takes its arguments evaluated.
pub(crate) fn eager(
    registry: &mut Registry,
    key: (&'static str, usize, usize),
    args: &'static [ArgKind],
    body: Eager,
) {
    row(registry, key, args, Body::Eager(body));
}

/// A number, or a finite one: a result beyond the range is `#NUM!`.
pub(crate) fn finite(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number + 0.0)
    } else {
        Value::Error(ErrorValue::Num)
    }
}

/// The number a `Number` parameter holds; `default` when the argument is
/// not written, `0` when it is written empty.
pub(crate) fn number_or(args: &[Arg], at: usize, default: f64) -> f64 {
    match args.get(at) {
        None => default,
        Some(Arg::Number(number)) => *number,
        Some(_) => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use oxoffice_xlsx_formula::function;

    use crate::Registry;

    #[test]
    fn every_function_has_the_arity_of_the_formula_table() {
        let registry = Registry::tier1();
        for name in registry.names() {
            let known = function(name).unwrap_or_else(|| panic!("{name} is not in the table"));
            let ours = registry.get(name).expect("registered");
            assert_eq!(
                (
                    usize::from(known.min_arguments),
                    usize::from(known.max_arguments)
                ),
                (ours.min, ours.max),
                "{name}"
            );
        }
    }
}
