//! The functions the evaluator knows, as a table: how each takes its
//! arguments and a body. The evaluator coerces, intersects and orders the
//! errors from the declaration, so a function is a row and a small body.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use oxoffice_numfmt::{DateSystem, DateTime};
use oxoffice_xlsx_formula::Expr;

use crate::eval::{Conv, Eval, Operand, Res};
use crate::value::{ArrayValue, Value};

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
    /// One value, an error included (it is not the call's result); an array
    /// applies to each element: what the `IS` functions take.
    Lenient,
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

    /// How text becomes a number in this calculation.
    pub(crate) fn conv(&self) -> Conv {
        Conv {
            system: self.date_system,
            year: self.now.year,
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
        // A future function may keep the prefix it is stored with.
        let bare = name.strip_prefix("_XLFN.").unwrap_or(name);
        let bare = bare.strip_prefix("_XLWS.").unwrap_or(bare);
        self.functions.get(bare)
    }

    /// The names registered, in capitals.
    pub fn names(&self) -> Vec<&'static str> {
        let mut names: Vec<_> = self.functions.keys().copied().collect();
        names.sort_unstable();
        names
    }
}
