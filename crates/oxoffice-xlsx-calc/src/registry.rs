//! The functions the evaluator knows, as a table: how each takes its
//! arguments and a body. The evaluator coerces, intersects and orders the
//! errors from the declaration, so a function is a row and a small body.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use oxoffice_numfmt::{DateSystem, DateTime};
use oxoffice_xlsx_formula::{ErrorValue, Expr};

use crate::eval::{Eval, Operand, Res};
use crate::value::{ArrayValue, Value, fifteen_digits, text_to_number, text_to_number_at};

/// How an argument is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // the kinds the tier-1 functions declare
pub(crate) enum ArgKind {
    /// One value; an array makes the call apply to each element.
    Scalar,
    /// One number, text coerced; an array applies to each element.
    Number,
    /// Cells or an array, read as a collection: text and booleans in it are
    /// not numbers, direct arguments are coerced.
    Range,
    /// An array, whatever the cell's mode: the argument is evaluated as an
    /// array formula would.
    Array,
    /// Anything, as it is.
    Any,
}

/// An argument as a body receives it.
#[derive(Clone, Debug)]
pub(crate) enum Arg {
    Missing,
    Number(f64),
    Value(Value),
    /// A scalar written in the call, for a [`ArgKind::Range`] parameter.
    Direct(Value),
    /// The stored non-empty cells of a range, or an array's elements,
    /// row-major.
    Cells(Vec<Value>),
    Array(Arc<ArrayValue>),
}

/// What a body knows of the calculation.
pub(crate) struct Env {
    pub date_system: DateSystem,
    #[allow(dead_code)] // read by the date functions
    pub now: DateTime,
    rng: Cell<u64>,
    /// Whether the call being evaluated is the whole formula.
    last: Cell<bool>,
}

impl Env {
    pub(crate) fn new(date_system: DateSystem, now: DateTime, seed: u64) -> Env {
        Env {
            date_system,
            now,
            rng: Cell::new(seed | 1),
            last: Cell::new(false),
        }
    }

    pub(crate) fn set_final(&self, last: bool) {
        self.last.set(last);
    }

    /// Whether the call is the whole formula (`=SUM(...)`): a sum that
    /// cancels is snapped to zero there only.
    pub(crate) fn is_final(&self) -> bool {
        self.last.get()
    }

    /// A number in `[0, 1)`.
    #[allow(dead_code)] // read by RAND
    pub(crate) fn random(&self) -> f64 {
        let mut x = self.rng.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng.set(x);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub(crate) type Eager = fn(&Env, &[Arg]) -> Value;
pub(crate) type Lazy = fn(&mut Eval<'_, '_>, &[Option<Expr>]) -> Res<Operand>;

pub(crate) enum Body {
    Eager(Eager),
    /// Takes the unevaluated arguments: what chooses between them.
    Lazy(Lazy),
}

pub(crate) struct FunctionDef {
    pub name: &'static str,
    pub min: usize,
    pub max: usize,
    /// The kind of each argument; the last repeats.
    pub args: &'static [ArgKind],
    /// Recalculated by an explicit `recalculate()`, never by an edit.
    pub volatile: bool,
    /// Reads cells its arguments do not name (`OFFSET`, `INDIRECT`).
    pub dynamic: bool,
    pub body: Body,
}

impl FunctionDef {
    pub(crate) fn kind(&self, position: usize) -> ArgKind {
        self.args
            .get(position)
            .or(self.args.last())
            .copied()
            .unwrap_or(ArgKind::Any)
    }
}

/// The functions an evaluator calls.
#[derive(Default)]
pub struct Registry {
    functions: HashMap<&'static str, FunctionDef>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut names: Vec<_> = self.functions.keys().collect();
        names.sort();
        f.debug_struct("Registry")
            .field("functions", &names)
            .finish()
    }
}

impl Registry {
    pub(crate) fn add(&mut self, function: FunctionDef) {
        self.functions.insert(function.name, function);
    }

    pub(crate) fn get(&self, name: &str) -> Option<&FunctionDef> {
        self.functions.get(name)
    }

    /// The names registered, in capitals.
    pub fn names(&self) -> Vec<&'static str> {
        let mut names: Vec<_> = self.functions.keys().copied().collect();
        names.sort_unstable();
        names
    }

    /// The functions of piece 2: `SUM`, `IF`, `ABS` and `ROUND`, enough to
    /// check the evaluator against the corpus. The tier-1 table replaces it.
    pub fn stub() -> Registry {
        use ArgKind::*;
        let mut registry = Registry::default();
        let mut def = |name, min, max, args, body| {
            registry.add(FunctionDef {
                name,
                min,
                max,
                args,
                volatile: false,
                dynamic: false,
                body,
            });
        };
        def("SUM", 1, 255, &[Range], Body::Eager(sum));
        def("IF", 2, 3, &[Any], Body::Lazy(if_function));
        def("ABS", 1, 1, &[Number], Body::Eager(abs));
        def("ROUND", 2, 2, &[Number, Number], Body::Eager(round));
        registry
    }
}

fn number_arg(arg: &Arg) -> f64 {
    match arg {
        Arg::Number(number) => *number,
        _ => 0.0,
    }
}

fn sum(env: &Env, args: &[Arg]) -> Value {
    let mut total = 0.0;
    // The total before the last term, and the last term: what a final sum
    // that cancels is judged by.
    let (mut before, mut last) = (0.0, 0.0);
    let mut add = |term: f64| {
        before = total;
        last = term;
        total += term;
    };
    for arg in args {
        match arg {
            Arg::Cells(values) => {
                for value in values {
                    match value {
                        Value::Number(number) => add(*number),
                        Value::Error(error) => return Value::Error(*error),
                        _ => {}
                    }
                }
            }
            Arg::Array(array) => {
                for value in &array.data {
                    match value {
                        Value::Number(number) => add(*number),
                        Value::Error(error) => return Value::Error(*error),
                        _ => {}
                    }
                }
            }
            Arg::Direct(value) | Arg::Value(value) => match value {
                Value::Number(number) => add(*number),
                Value::Bool(boolean) => add(f64::from(u8::from(*boolean))),
                Value::Text(text) => match text_to_number_at(text, env.date_system, env.now.year) {
                    Some(number) => add(number),
                    None => return Value::Error(ErrorValue::Value),
                },
                Value::Error(error) => return Value::Error(*error),
                Value::Empty | Value::Array(_) => {}
            },
            Arg::Number(number) => add(*number),
            Arg::Missing => {}
        }
    }
    if env.is_final() {
        total = crate::eval::near_zero(total, before, last);
    }
    finite(total)
}

fn finite(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number)
    } else {
        Value::Error(ErrorValue::Num)
    }
}

fn abs(_: &Env, args: &[Arg]) -> Value {
    Value::Number(number_arg(&args[0]).abs())
}

/// Excel's `ROUND`: half away from zero, on the number's 15 significant
/// digits (`ROUND(2.675,2)` is 2.68).
fn round(_: &Env, args: &[Arg]) -> Value {
    let (number, digits) = (number_arg(&args[0]), number_arg(&args[1]).trunc());
    if digits.abs() > 400.0 {
        return Value::Number(if digits > 0.0 { number } else { 0.0 });
    }
    let factor = 10f64.powi(digits as i32);
    let scaled = if digits >= 0.0 {
        number * factor
    } else {
        number / 10f64.powi(-digits as i32)
    };
    let rounded = fifteen_digits(scaled).abs().round().copysign(number);
    finite(if digits >= 0.0 {
        rounded / factor
    } else {
        rounded * 10f64.powi(-digits as i32)
    })
}

/// What `IF` and the logical functions take as true.
pub(crate) fn truthy(value: &Value, system: DateSystem) -> Result<bool, ErrorValue> {
    match value {
        Value::Bool(boolean) => Ok(*boolean),
        Value::Number(number) => Ok(*number != 0.0),
        Value::Empty => Ok(false),
        Value::Error(error) => Err(*error),
        Value::Text(text) if text.eq_ignore_ascii_case("TRUE") => Ok(true),
        Value::Text(text) if text.eq_ignore_ascii_case("FALSE") => Ok(false),
        Value::Text(text) => text_to_number(text, system)
            .map(|number| number != 0.0)
            .ok_or(ErrorValue::Value),
        Value::Array(_) => Err(ErrorValue::Value),
    }
}

/// `IF(test, then, else)`: only the branch taken is evaluated; an array
/// test chooses for each element.
fn if_function(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let test = eval.scalar_expr(args[0].as_ref())?;
    let system = eval.date_system();
    let missing_then = || Operand::Value(Value::Number(0.0));
    let missing_else = |written: bool| {
        Operand::Value(if written {
            Value::Number(0.0)
        } else {
            Value::Bool(false)
        })
    };
    let branch = |eval: &mut Eval<'_, '_>, chosen: bool| -> Res<Operand> {
        let (arg, absent) = if chosen {
            (args.get(1).and_then(Option::as_ref), missing_then())
        } else {
            (
                args.get(2).and_then(Option::as_ref),
                missing_else(args.len() > 2),
            )
        };
        match arg {
            Some(expr) => eval.eval(expr),
            None => Ok(absent),
        }
    };
    match test {
        Value::Array(tests) => {
            let then = branch(eval, true)?;
            let then = eval.array_value(then)?;
            let otherwise = branch(eval, false)?;
            let otherwise = eval.array_value(otherwise)?;
            let as_array = |value: Value| match value {
                Value::Array(array) => array,
                single => Arc::new(ArrayValue {
                    rows: 1,
                    columns: 1,
                    data: vec![single],
                }),
            };
            let (then, otherwise) = (as_array(then), as_array(otherwise));
            let mut data = Vec::with_capacity(tests.data.len());
            for row in 0..tests.rows {
                for column in 0..tests.columns {
                    data.push(match truthy(tests.get(row, column), system) {
                        Ok(true) => then.broadcast(row, column),
                        Ok(false) => otherwise.broadcast(row, column),
                        Err(error) => Value::Error(error),
                    });
                }
            }
            Ok(Operand::Value(Value::array(
                tests.rows,
                tests.columns,
                data,
            )))
        }
        test => match truthy(&test, system) {
            Ok(chosen) => branch(eval, chosen),
            Err(error) => Ok(Operand::Value(Value::Error(error))),
        },
    }
}
