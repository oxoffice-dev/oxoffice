//! Evaluating an expression: operators, references, names, table
//! references, arrays, and calls through the registry.
//!
//! An evaluation is restartable. Reading a cell whose formula has not been
//! calculated yet records it in `needs` and goes on with an error value; the
//! scheduler calculates what was needed, then evaluates again. Reading a
//! cell that was skipped skips the formula too: a value is never computed
//! from one that is out of date.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use oxoffice_numfmt::DateSystem;
use oxoffice_xlsx_formula::{
    BinaryOp, ErrorValue, Expr, Formula, NameRef, PrefixOp, Reference, Scope, TableItem, TableRef,
};

use crate::calc::{Calc, Entry, EntryKind, Tree};
use crate::cellset::CellSet;
use crate::registry::{Arg, ArgKind, Body, Env, FunctionDef};
use crate::value::{ArrayValue, MAX_ARRAY, Value, compare, number_to_text, text_to_number_at};
use crate::{Area, CellAddress, NameScope, SkipReason, Source, TableInfo};

/// An evaluation stopped for good: the formula is skipped.
#[derive(Debug)]
pub(crate) struct Abort(pub SkipReason);
pub(crate) type Res<T> = Result<T, Abort>;

/// What an expression gives: a value, or the cells it names.
#[derive(Clone, Debug)]
pub(crate) enum Operand {
    Value(Value),
    /// One area or, for a union or a 3D reference, several.
    Ref(Vec<(usize, Area)>),
}

/// What one recalculation shares.
pub(crate) struct Run<'a> {
    pub source: &'a dyn Source,
    pub calc: &'a Calc,
    pub env: Env,
    /// Formulas to calculate, and the old extent of the spills among them.
    pub pending: CellSet,
    pub pending_spills: Vec<(CellAddress, Area)>,
    /// Values calculated, by sheet, row-major, spilled cells included.
    pub values: HashMap<u32, BTreeMap<(u32, u32), Value>>,
    /// Cells that may have changed: what the formulas that read them are
    /// calculated for.
    pub changed: CellSet,
    /// Cells whose value is not the stored one.
    pub differs: CellSet,
    /// The cells skipped, before and in this run.
    pub skipped: HashMap<CellAddress, SkipReason>,
    pub skipped_set: CellSet,
    /// The extent of the spills calculated in this run (`None`: blocked).
    pub spills: HashMap<CellAddress, Option<Area>>,
    names: HashMap<String, Option<Arc<Formula>>>,
}

impl<'a> Run<'a> {
    pub(crate) fn new(source: &'a dyn Source, calc: &'a Calc, env: Env) -> Self {
        Run {
            source,
            calc,
            env,
            pending: CellSet::default(),
            pending_spills: Vec::new(),
            values: HashMap::new(),
            changed: CellSet::default(),
            differs: CellSet::default(),
            skipped: HashMap::new(),
            skipped_set: CellSet::default(),
            spills: HashMap::new(),
            names: HashMap::new(),
        }
    }

    pub(crate) fn set_value(&mut self, at: CellAddress, value: Value) {
        self.values
            .entry(at.sheet)
            .or_default()
            .insert((at.row, at.column), value);
    }

    /// The value the source stores at `at`.
    pub(crate) fn stored(&self, at: CellAddress) -> Value {
        let mut found = Value::Empty;
        self.source.cells(
            at.sheet as usize,
            Area::cell(at.row, at.column),
            &mut |_, value| found = value.clone(),
        );
        found
    }

    pub(crate) fn skip(&mut self, at: CellAddress, reason: SkipReason) {
        self.skipped.insert(at, reason);
        self.skipped_set.insert(at);
    }

    pub(crate) fn unskip(&mut self, at: CellAddress) -> bool {
        self.skipped_set.remove(at) && self.skipped.remove(&at).is_some()
    }

    fn name_formula(&mut self, text: &str) -> Option<Arc<Formula>> {
        self.names
            .entry(text.to_owned())
            .or_insert_with(|| Formula::parse(text).ok().map(Arc::new))
            .clone()
    }
}

/// The evaluation of one formula in one cell.
pub(crate) struct Eval<'r, 'a> {
    pub run: &'r mut Run<'a>,
    pub home: CellAddress,
    offset: (i64, i64),
    /// Whether references and arrays are kept whole: an array or dynamic
    /// formula, or an argument that asks for an array.
    array_mode: bool,
    /// A plain (non-array, non-dynamic) formula: legacy implicit intersection.
    plain: bool,
    /// What the first read that found cells to calculate waits for: areas.
    pub needs: Vec<(u32, Area)>,
    /// The names `LET` and a called `LAMBDA` bind, innermost last.
    locals: Vec<(String, Local)>,
    /// The areas read, kept for a formula whose reads are dynamic.
    pub reads: Option<Vec<(usize, Area)>>,
    names_depth: usize,
    /// The expression that is the whole formula: what ends in a sum that
    /// cancels is snapped to zero only there.
    root: usize,
}

const MAX_NAME_DEPTH: usize = 8;

/// What a name bound by `LET` or by a called `LAMBDA` holds.
#[derive(Clone, Debug)]
pub(crate) enum Local {
    Operand(Operand),
    /// A `LAMBDA`: never a value of the evaluator.
    Lambda(Arc<Closure>),
    /// An optional parameter the call left out.
    Omitted,
}

/// A `LAMBDA` with the names in scope where it was written.
#[derive(Debug)]
pub(crate) struct Closure {
    /// Each parameter, lower case, and whether it is optional.
    params: Vec<(String, bool)>,
    body: Option<Expr>,
    captured: Vec<(String, Local)>,
}

/// What a function that takes a function is given.
pub(crate) enum Callable {
    Closure(Arc<Closure>),
    /// A function of the registry passed by its name (`SUM`).
    Function(String),
    /// What is not callable: the call's result.
    Error(ErrorValue),
}

impl Callable {
    /// Whether a call with `count` arguments is one it takes.
    pub(crate) fn accepts(&self, count: usize) -> bool {
        match self {
            Callable::Closure(closure) => {
                let required = closure
                    .params
                    .iter()
                    .filter(|(_, optional)| !optional)
                    .count();
                (required..=closure.params.len()).contains(&count)
            }
            Callable::Function(_) => true,
            Callable::Error(_) => false,
        }
    }
}

impl<'r, 'a> Eval<'r, 'a> {
    pub(crate) fn new(run: &'r mut Run<'a>, home: CellAddress, entry: &Entry, tree: &Tree) -> Self {
        Eval {
            run,
            home,
            offset: entry.offset,
            array_mode: !matches!(entry.kind, EntryKind::Plain),
            plain: matches!(entry.kind, EntryKind::Plain),
            needs: Vec::new(),
            locals: Vec::new(),
            reads: tree.dynamic.then(Vec::new),
            names_depth: 0,
            root: 0,
        }
    }

    /// Evaluates the whole formula.
    pub(crate) fn eval_root(&mut self, expr: &Expr) -> Res<Operand> {
        self.root = expr as *const Expr as usize;
        self.eval(expr)
    }

    fn is_root(&self, expr: &Expr) -> bool {
        self.root == expr as *const Expr as usize
    }

    pub(crate) fn conv(&self) -> Conv {
        Conv {
            system: self.run.env.date_system,
            year: self.run.env.now.year,
        }
    }

    /// Whether references and arrays are kept whole here (an array or
    /// dynamic formula, or an argument that asks for an array).
    pub(crate) fn array_mode(&self) -> bool {
        self.array_mode
    }

    /// An expression evaluated as an array formula would, as a value.
    pub(crate) fn array_expr(&mut self, expr: Option<&Expr>) -> Res<Value> {
        let Some(expr) = expr else {
            return Ok(Value::Empty);
        };
        let saved = std::mem::replace(&mut self.array_mode, true);
        let operand = self.eval(expr);
        let value = operand.and_then(|operand| self.array_value(operand));
        self.array_mode = saved;
        value
    }

    /// Binds a name for the rest of a `LET`; undone with [`Eval::unbind`].
    pub(crate) fn bind(&mut self, name: &str, operand: Operand) {
        self.locals
            .push((name.to_lowercase(), Local::Operand(operand)));
    }

    /// Binds a name to a `LAMBDA` for the rest of a `LET`.
    pub(crate) fn bind_lambda(&mut self, name: &str, closure: Arc<Closure>) {
        self.locals
            .push((name.to_lowercase(), Local::Lambda(closure)));
    }

    /// What a name written in the formula is bound to, innermost first.
    pub(crate) fn local(&self, name: &str) -> Option<&Local> {
        let wanted = name.strip_prefix("_xlpm.").unwrap_or(name).to_lowercase();
        self.locals
            .iter()
            .rev()
            .find(|(n, _)| *n == wanted)
            .map(|(_, local)| local)
    }

    /// The `LAMBDA` an expression is, written out or by a name `LET` bound:
    /// `None` for anything else.
    pub(crate) fn lambda_of(&self, expr: &Expr) -> Option<Result<Arc<Closure>, ErrorValue>> {
        match expr {
            Expr::Call { name, args } if name == "LAMBDA" => Some(self.closure(args)),
            Expr::Name(NameRef {
                scope: Scope::Home,
                name,
            }) => match self.local(name) {
                Some(Local::Lambda(closure)) => Some(Ok(closure.clone())),
                _ => None,
            },
            _ => None,
        }
    }

    fn closure(&self, args: &[Option<Expr>]) -> Result<Arc<Closure>, ErrorValue> {
        let Some((body, declared)) = args.split_last() else {
            return Err(ErrorValue::Value);
        };
        let mut params: Vec<(String, bool)> = Vec::new();
        for parameter in declared {
            let Some(Expr::Name(NameRef {
                scope: Scope::Home,
                name,
            })) = parameter
            else {
                return Err(ErrorValue::Value);
            };
            let (name, optional) = match name.strip_prefix("_xlop.") {
                Some(bare) => (bare, true),
                None => (name.as_str(), false),
            };
            let name = name.to_lowercase();
            if params.iter().any(|(n, _)| *n == name) {
                return Err(ErrorValue::Value);
            }
            params.push((name, optional));
        }
        Ok(Arc::new(Closure {
            params,
            body: body.clone(),
            captured: self.locals.clone(),
        }))
    }

    /// The function an argument stands for: a `LAMBDA`, a name `LET` bound
    /// to one, or a function of the registry by its name (`SUM`).
    pub(crate) fn callable(&mut self, expr: Option<&Expr>) -> Res<Callable> {
        let Some(expr) = expr else {
            return Ok(Callable::Error(ErrorValue::Value));
        };
        if let Some(lambda) = self.lambda_of(expr) {
            return Ok(match lambda {
                Ok(closure) => Callable::Closure(closure),
                Err(error) => Callable::Error(error),
            });
        }
        let Expr::Name(NameRef {
            scope: Scope::Home,
            name,
        }) = expr
        else {
            return Ok(Callable::Error(ErrorValue::Value));
        };
        if self.local(name).is_some() {
            return Ok(Callable::Error(ErrorValue::Value));
        }
        let bare = name.strip_prefix("_xleta.").unwrap_or(name);
        let upper = bare.to_ascii_uppercase();
        if self.run.calc.registry.get(&upper).is_none() {
            return Err(Abort(SkipReason::UnknownFunction(upper)));
        }
        Ok(Callable::Function(upper))
    }

    /// Calls a function with arguments (`None` for one left out).
    pub(crate) fn apply(
        &mut self,
        callable: &Callable,
        args: Vec<Option<Operand>>,
    ) -> Res<Operand> {
        match callable {
            Callable::Error(error) => Ok(Operand::Value(Value::Error(*error))),
            Callable::Function(name) => {
                let keep = self.bound();
                let mut written = Vec::with_capacity(args.len());
                for (at, arg) in args.into_iter().enumerate() {
                    written.push(arg.map(|operand| {
                        let key = format!("\u{1}argument{at}");
                        self.locals.push((key.clone(), Local::Operand(operand)));
                        Expr::Name(NameRef {
                            scope: Scope::Home,
                            name: key,
                        })
                    }));
                }
                let result = self.call(name, &written, false);
                self.unbind(keep);
                result
            }
            Callable::Closure(closure) => {
                let required = closure
                    .params
                    .iter()
                    .filter(|(_, optional)| !optional)
                    .count();
                if args.len() > closure.params.len() || args.len() < required {
                    return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
                }
                let saved = std::mem::replace(&mut self.locals, closure.captured.clone());
                for (at, (name, optional)) in closure.params.iter().enumerate() {
                    self.locals.push((
                        name.clone(),
                        match args.get(at) {
                            Some(Some(operand)) => Local::Operand(operand.clone()),
                            _ if *optional => Local::Omitted,
                            _ => Local::Operand(Operand::Value(Value::Empty)),
                        },
                    ));
                }
                let mode = std::mem::replace(&mut self.array_mode, true);
                let result = match &closure.body {
                    Some(body) => self.eval(body),
                    None => Ok(Operand::Value(Value::Number(0.0))),
                };
                self.array_mode = mode;
                self.locals = saved;
                result
            }
        }
    }

    /// The arguments of a call as operands, `None` for one left out.
    pub(crate) fn operands(&mut self, args: &[Option<Expr>]) -> Res<Vec<Option<Operand>>> {
        let mut operands = Vec::with_capacity(args.len());
        for arg in args {
            operands.push(match arg {
                Some(expr) => Some(self.eval(expr)?),
                None => None,
            });
        }
        Ok(operands)
    }

    pub(crate) fn bound(&self) -> usize {
        self.locals.len()
    }

    pub(crate) fn unbind(&mut self, keep: usize) {
        self.locals.truncate(keep);
    }

    /// The reference or name a text stands for (`INDIRECT`), as written
    /// with no cell to be relative to; anything else is `#REF!`.
    pub(crate) fn text_reference(&mut self, text: &str) -> Res<Operand> {
        if text != text.trim() {
            return Ok(Operand::Value(Value::Error(ErrorValue::Ref)));
        }
        let Some(formula) = self.run.name_formula(text) else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Ref)));
        };
        if !matches!(
            formula.root,
            Expr::Ref(_) | Expr::Name(_) | Expr::TableRef(_)
        ) {
            return Ok(Operand::Value(Value::Error(ErrorValue::Ref)));
        }
        let offset = std::mem::take(&mut self.offset);
        let saved = std::mem::take(&mut self.locals);
        let result = self.eval(&formula.root);
        self.offset = offset;
        self.locals = saved;
        // A name stands for a reference or it is no text of one.
        match (&formula.root, result) {
            (Expr::Name(_), Ok(Operand::Value(_))) => {
                Ok(Operand::Value(Value::Error(ErrorValue::Ref)))
            }
            (_, result) => result,
        }
    }

    fn sheet_named(&self, name: &str) -> Option<usize> {
        let names = self.run.source.sheet_names();
        names.iter().position(|sheet| sheet == name).or_else(|| {
            let lower = name.to_lowercase();
            names.iter().position(|sheet| sheet.to_lowercase() == lower)
        })
    }

    // Reading cells -----------------------------------------------------

    /// Notes what reading `area` needs: formulas still to calculate, and
    /// whether a skipped cell is in it.
    fn touch(&mut self, sheet: usize, area: Area) -> Res<()> {
        let id = sheet as u32;
        if self.run.skipped_set.any_in_area(id, area) {
            return Err(Abort(SkipReason::DependsOnSkipped));
        }
        // Only the first read that finds a cell to wait for: what is read
        // after it is read with the empty value its cells give meanwhile,
        // which may choose a branch the real value does not (`IF(B1=0,A2,0)`
        // with `B1` pending), so it waits for the next step.
        if self.needs.is_empty() {
            if self.run.pending.any_in_area(id, area) {
                self.needs.push((id, area));
            }
            for (anchor, old) in &self.run.pending_spills {
                if anchor.sheet == id && old.intersects(&area) {
                    self.needs.push((id, Area::cell(anchor.row, anchor.column)));
                }
            }
        }
        if let Some(reads) = &mut self.reads {
            reads.push((sheet, area));
        }
        Ok(())
    }

    /// The stored cells of `area` with this run's values over them, empty
    /// ones left out, row-major.
    pub(crate) fn read_cells(&mut self, sheet: usize, area: Area) -> Res<Vec<(u32, u32, Value)>> {
        self.touch(sheet, area)?;
        if !self.needs.is_empty() {
            return Ok(Vec::new());
        }
        let mut cells = Vec::new();
        self.run.source.cells(sheet, area, &mut |at, value| {
            cells.push((at.row, at.column, value.clone()));
        });
        if let Some(own) = self.run.values.get(&(sheet as u32)) {
            let over: Vec<_> = own
                .range((area.first_row, area.first_column)..=(area.last_row, area.last_column))
                .filter(|((_, column), _)| (area.first_column..=area.last_column).contains(column))
                .collect();
            if !over.is_empty() {
                let mut merged: BTreeMap<(u32, u32), Value> = cells
                    .into_iter()
                    .map(|(row, column, value)| ((row, column), value))
                    .collect();
                for (&(row, column), value) in over {
                    merged.insert((row, column), value.clone());
                }
                cells = merged
                    .into_iter()
                    .map(|((row, column), value)| (row, column, value))
                    .collect();
            }
        }
        cells.retain(|(_, _, value)| !matches!(value, Value::Empty));
        Ok(cells)
    }

    pub(crate) fn cell_value(&mut self, sheet: usize, row: u32, column: u32) -> Res<Value> {
        let area = Area::cell(row, column);
        let cells = self.read_cells(sheet, area)?;
        Ok(cells.into_iter().next().map_or(Value::Empty, |cell| cell.2))
    }

    /// Whether a cell holds a formula: its own, or the one of an array
    /// formula or a spill that fills it (what `ISFORMULA` asks).
    pub(crate) fn holds_formula(&self, sheet: usize, row: u32, column: u32) -> bool {
        let at = CellAddress::new(sheet, row, column);
        let calc = self.run.calc;
        calc.entries.contains_key(&at)
            || calc.fills.iter().any(|anchor| {
                let extent = match self.run.spills.get(anchor) {
                    Some(extent) => *extent,
                    None => calc.entries.get(anchor).and_then(|entry| entry.spill),
                };
                anchor.sheet == at.sheet && extent.is_some_and(|e| e.contains(row, column))
            })
    }

    /// An area as an array, empty cells included.
    fn dense(&mut self, sheet: usize, area: Area) -> Res<Value> {
        let (rows, columns) = (area.rows() as usize, area.columns() as usize);
        if rows.saturating_mul(columns) > MAX_ARRAY {
            return Err(Abort(SkipReason::TooLarge));
        }
        let mut data = vec![Value::Empty; rows * columns];
        for (row, column, value) in self.read_cells(sheet, area)? {
            let at =
                (row - area.first_row) as usize * columns + (column - area.first_column) as usize;
            data[at] = value;
        }
        Ok(Value::array(rows, columns, data))
    }

    // Operands ----------------------------------------------------------

    /// The value an operand has where one value is wanted: a single cell
    /// is read; a larger area is the array of its cells in an array
    /// context, else the cell it crosses with the formula's row or column.
    pub(crate) fn scalar_of(&mut self, operand: Operand) -> Res<Value> {
        match operand {
            Operand::Value(value) => Ok(value),
            Operand::Ref(areas) => {
                let [(sheet, area)] = areas.as_slice() else {
                    return Ok(Value::Error(ErrorValue::Value));
                };
                if area.is_cell() {
                    return self.cell_value(*sheet, area.first_row, area.first_column);
                }
                if self.array_mode {
                    return self.dense(*sheet, *area);
                }
                self.intersect_home(*sheet, *area)
            }
        }
    }

    /// The cell of `area` that crosses the formula's own row or column (the
    /// implicit intersection of a plain formula), if one does.
    pub(crate) fn crossing(&self, area: Area) -> Option<(u32, u32)> {
        let (row, column) = (self.home.row, self.home.column);
        if area.columns() == 1 && (area.first_row..=area.last_row).contains(&row) {
            Some((row, area.first_column))
        } else if area.rows() == 1 && (area.first_column..=area.last_column).contains(&column) {
            Some((area.first_row, column))
        } else if area.contains(row, column) {
            Some((row, column))
        } else {
            None
        }
    }

    fn intersect_home(&mut self, sheet: usize, area: Area) -> Res<Value> {
        match self.crossing(area) {
            Some((row, column)) => self.cell_value(sheet, row, column),
            None => Ok(Value::Error(ErrorValue::Value)),
        }
    }

    /// An optional expression as one value; nothing is an empty value.
    pub(crate) fn scalar_expr(&mut self, expr: Option<&Expr>) -> Res<Value> {
        match expr {
            Some(expr) => {
                let operand = self.eval(expr)?;
                self.scalar_of(operand)
            }
            None => Ok(Value::Empty),
        }
    }

    /// An operand as an array when it names several cells, else its value.
    pub(crate) fn array_value(&mut self, operand: Operand) -> Res<Value> {
        match operand {
            Operand::Value(value) => Ok(value),
            Operand::Ref(areas) => match areas.as_slice() {
                [(sheet, area)] => self.dense(*sheet, *area),
                _ => Ok(Value::Error(ErrorValue::Value)),
            },
        }
    }

    fn items_of(&mut self, operand: Operand) -> Res<Arg> {
        match operand {
            Operand::Value(Value::Array(array)) => Ok(Arg::Cells(array.data.clone())),
            Operand::Value(value) => Ok(Arg::Direct(value)),
            Operand::Ref(areas) => {
                let mut values = Vec::new();
                for (sheet, area) in areas {
                    values.extend(self.read_cells(sheet, area)?.into_iter().map(|c| c.2));
                }
                Ok(Arg::Cells(values))
            }
        }
    }

    // Expressions ---------------------------------------------------------

    pub(crate) fn eval(&mut self, expr: &Expr) -> Res<Operand> {
        match expr {
            Expr::Number(number) => Ok(Operand::Value(Value::Number(*number))),
            Expr::Text(text) => Ok(Operand::Value(Value::Text(text.clone()))),
            Expr::Bool(boolean) => Ok(Operand::Value(Value::Bool(*boolean))),
            Expr::Error(error) => Ok(Operand::Value(Value::Error(*error))),
            Expr::Array(rows) => Ok(Operand::Value(array_constant(rows))),
            Expr::Ref(reference) => self.reference(reference),
            Expr::Name(name) => self.name(name),
            Expr::TableRef(table) => self.table(table),
            Expr::Prefix { op, x } => {
                let operand = self.eval(x)?;
                let value = self.scalar_of(operand)?;
                let system = self.conv();
                Ok(Operand::Value(match op {
                    PrefixOp::Plus => value,
                    PrefixOp::Minus => map_array(&value, &|v| match number_of_at(v, system) {
                        Ok(number) => Value::Number(-number + 0.0),
                        Err(error) => Value::Error(error),
                    }),
                }))
            }
            Expr::Percent(x) => {
                let operand = self.eval(x)?;
                let value = self.scalar_of(operand)?;
                let system = self.conv();
                Ok(Operand::Value(map_array(
                    &value,
                    &|v| match number_of_at(v, system) {
                        Ok(number) => Value::Number(number / 100.0),
                        Err(error) => Value::Error(error),
                    },
                )))
            }
            Expr::Binary { .. } => self.binary(expr),
            Expr::RangeOp(a, b) => {
                let (a, b) = (self.eval(a)?, self.eval(b)?);
                if let Some(error) = operand_error(&a, &b) {
                    return Ok(error);
                }
                Ok(match (&a, &b) {
                    (Operand::Ref(x), Operand::Ref(y))
                        if x.len() == 1 && y.len() == 1 && x[0].0 == y[0].0 =>
                    {
                        Operand::Ref(vec![(x[0].0, x[0].1.bounding(&y[0].1))])
                    }
                    _ => Operand::Value(Value::Error(ErrorValue::Value)),
                })
            }
            Expr::Union(items) => {
                let mut areas = Vec::new();
                for item in items {
                    match self.eval(item)? {
                        Operand::Ref(more) => areas.extend(more),
                        Operand::Value(_) => {
                            return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
                        }
                    }
                }
                Ok(Operand::Ref(areas))
            }
            Expr::Intersect(a, b) => {
                let (a, b) = (self.eval(a)?, self.eval(b)?);
                if let Some(error) = operand_error(&a, &b) {
                    return Ok(error);
                }
                Ok(match (&a, &b) {
                    (Operand::Ref(x), Operand::Ref(y)) if x.len() == 1 && y.len() == 1 => {
                        match (x[0].0 == y[0].0)
                            .then(|| x[0].1.intersection(&y[0].1))
                            .flatten()
                        {
                            Some(area) => Operand::Ref(vec![(x[0].0, area)]),
                            None => Operand::Value(Value::Error(ErrorValue::Null)),
                        }
                    }
                    _ => Operand::Value(Value::Error(ErrorValue::Value)),
                })
            }
            Expr::Spill(x) => self.spill(x),
            Expr::At(x) => {
                let operand = self.eval(x)?;
                Ok(Operand::Value(match operand {
                    Operand::Ref(areas) => match areas.as_slice() {
                        [(sheet, area)] if area.is_cell() => {
                            self.cell_value(*sheet, area.first_row, area.first_column)?
                        }
                        [(sheet, area)] => self.intersect_home(*sheet, *area)?,
                        _ => Value::Error(ErrorValue::Value),
                    },
                    Operand::Value(Value::Array(array)) => array.get(0, 0).clone(),
                    Operand::Value(value) => value,
                }))
            }
            Expr::Call { name, args } => self.call(name, args, self.is_root(expr)),
            Expr::Invoke { callee, args } => {
                let callable = self.callable(Some(callee))?;
                let operands = self.operands(args)?;
                self.apply(&callable, operands)
            }
        }
    }

    fn reference(&mut self, reference: &Reference) -> Res<Operand> {
        let Some(area) = reference.area.resolve(self.offset.0, self.offset.1) else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Ref)));
        };
        let home = self.home.sheet as usize;
        let missing = || Ok(Operand::Value(Value::Error(ErrorValue::Ref)));
        match &reference.scope {
            Scope::Home => Ok(Operand::Ref(vec![(home, area)])),
            Scope::Sheet(name) => match self.sheet_named(name) {
                Some(sheet) => Ok(Operand::Ref(vec![(sheet, area)])),
                None => missing(),
            },
            Scope::Span(first, last) => match (self.sheet_named(first), self.sheet_named(last)) {
                (Some(a), Some(b)) => Ok(Operand::Ref(
                    (a.min(b)..=a.max(b)).map(|sheet| (sheet, area)).collect(),
                )),
                _ => missing(),
            },
            Scope::Deleted => missing(),
            Scope::External(..) => Err(Abort(SkipReason::ExternalReference)),
        }
    }

    fn name(&mut self, name: &NameRef) -> Res<Operand> {
        if matches!(name.scope, Scope::Home) && !self.locals.is_empty() {
            let wanted = name.name.to_lowercase();
            if let Some((_, local)) = self.locals.iter().rev().find(|(n, _)| *n == wanted) {
                return match local {
                    Local::Operand(operand) => Ok(operand.clone()),
                    Local::Omitted => Ok(Operand::Value(Value::Empty)),
                    Local::Lambda(_) => Err(Abort(SkipReason::Unsupported(
                        "a LAMBDA that is a value".to_owned(),
                    ))),
                };
            }
        }
        let scope = match &name.scope {
            Scope::Home => NameScope::Cell(self.home.sheet as usize),
            Scope::Sheet(sheet) => NameScope::Sheet(sheet),
            Scope::External(..) => return Err(Abort(SkipReason::ExternalReference)),
            _ => return Ok(Operand::Value(Value::Error(ErrorValue::Ref))),
        };
        let Some(defined) = self.run.source.name(scope, &name.name) else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Name)));
        };
        let Some(formula) = self.run.name_formula(&defined.formula) else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Name)));
        };
        if has_relative(&formula.root) {
            return Err(Abort(SkipReason::Unsupported(
                "a name with a relative reference".to_owned(),
            )));
        }
        if self.names_depth >= MAX_NAME_DEPTH {
            return Ok(Operand::Value(Value::Error(ErrorValue::Name)));
        }
        self.names_depth += 1;
        let offset = std::mem::take(&mut self.offset);
        let result = self.eval(&formula.root);
        self.offset = offset;
        self.names_depth -= 1;
        result
    }

    fn table(&mut self, table: &TableRef) -> Res<Operand> {
        let found = match &table.table {
            Some(name) => self.run.source.table(name),
            None => {
                let home = self.home;
                self.run
                    .source
                    .table_at(home.sheet as usize, home.row, home.column)
            }
        };
        let Some(info) = found else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Ref)));
        };
        Ok(match table_area(&info, table, self.home) {
            Ok(area) => Operand::Ref(vec![(info.sheet, area)]),
            Err(error) => Operand::Value(Value::Error(error)),
        })
    }

    fn spill(&mut self, x: &Expr) -> Res<Operand> {
        let Operand::Ref(areas) = self.eval(x)? else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Ref)));
        };
        let [(sheet, area)] = areas.as_slice() else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Ref)));
        };
        let anchor = CellAddress::new(*sheet, area.first_row, area.first_column);
        if self.run.pending.contains(anchor) {
            if self.needs.is_empty() {
                self.needs
                    .push((anchor.sheet, Area::cell(anchor.row, anchor.column)));
            }
            return Ok(Operand::Value(Value::Error(ErrorValue::GettingData)));
        }
        let extent = match self.run.spills.get(&anchor) {
            Some(extent) => *extent,
            None => self.run.calc.entries.get(&anchor).and_then(|e| e.spill),
        };
        match extent {
            Some(extent) => {
                self.touch(*sheet, extent)?;
                Ok(Operand::Ref(vec![(*sheet, extent)]))
            }
            None => Ok(Operand::Value(Value::Error(ErrorValue::Ref))),
        }
    }

    // Operators -------------------------------------------------------------

    /// A chain of binary operators, read down its left side so that a long
    /// sum is a loop, not a recursion.
    fn binary(&mut self, expr: &Expr) -> Res<Operand> {
        let mut spine = Vec::new();
        let mut current = expr;
        while let Expr::Binary { op, l, r } = current {
            spine.push((*op, &**r));
            current = l;
        }
        let last = self.is_root(expr);
        let first = self.eval(current)?;
        let mut acc = self.scalar_of(first)?;
        let system = self.conv();
        let count = spine.len();
        for (at, (op, right)) in spine.into_iter().rev().enumerate() {
            let right = self.eval(right)?;
            let right = self.scalar_of(right)?;
            let result = apply(op, &acc, &right, system);
            // The last operation of the formula snaps a sum that cancels.
            acc = if last && at + 1 == count {
                snap(op, &acc, &right, result, system)
            } else {
                result
            };
        }
        Ok(Operand::Value(acc))
    }

    // Calls -----------------------------------------------------------------

    fn call(&mut self, name: &str, args: &[Option<Expr>], root: bool) -> Res<Operand> {
        let calc = self.run.calc;
        if !self.locals.is_empty()
            && let Some(Local::Lambda(closure)) = self.local(&name.to_ascii_lowercase())
        {
            let callable = Callable::Closure(closure.clone());
            let operands = self.operands(args)?;
            return self.apply(&callable, operands);
        }
        let Some(def) = calc.registry.get(name) else {
            return Err(Abort(SkipReason::UnknownFunction(name.to_owned())));
        };
        if args.len() < def.min || args.len() > def.max {
            return Err(Abort(SkipReason::Unsupported(format!(
                "{name} with {} arguments",
                args.len()
            ))));
        }
        match &def.body {
            Body::Lazy(body) => body(self, args),
            Body::Eager(body) => {
                let value = self.eager(def, *body, args, root)?;
                Ok(Operand::Value(value))
            }
        }
    }

    fn eager(
        &mut self,
        def: &FunctionDef,
        body: crate::registry::Eager,
        args: &[Option<Expr>],
        root: bool,
    ) -> Res<Value> {
        enum Staged {
            Fixed(Arg),
            Lifted(Arc<ArrayValue>, ArgKind),
        }
        let system = self.conv();
        let mut staged = Vec::with_capacity(args.len());
        let mut failed: Option<ErrorValue> = None;
        for (position, arg) in args.iter().enumerate() {
            let kind = def.kind(position);
            let Some(expr) = arg else {
                staged.push(Staged::Fixed(Arg::Missing));
                continue;
            };
            let item = match kind {
                ArgKind::Range => {
                    let operand = self.eval(expr)?;
                    Staged::Fixed(self.items_of(operand)?)
                }
                // A plain cell's TRANSPOSE reads its range through the
                // implicit intersection, as Excel shows it (`@D1:D3`).
                ArgKind::Array if self.plain && def.name == "TRANSPOSE" => {
                    let saved = std::mem::replace(&mut self.array_mode, false);
                    let value = self.eval(expr).and_then(|operand| self.scalar_of(operand));
                    self.array_mode = saved;
                    Staged::Fixed(Arg::Array(Arc::new(ArrayValue {
                        rows: 1,
                        columns: 1,
                        data: vec![value?],
                    })))
                }
                ArgKind::Array => {
                    let saved = std::mem::replace(&mut self.array_mode, true);
                    let operand = self.eval(expr);
                    let value = operand.and_then(|operand| self.array_value(operand));
                    self.array_mode = saved;
                    match value? {
                        Value::Array(array) => Staged::Fixed(Arg::Array(array)),
                        single => Staged::Fixed(Arg::Array(Arc::new(ArrayValue {
                            rows: 1,
                            columns: 1,
                            data: vec![single],
                        }))),
                    }
                }
                _ => {
                    let operand = self.eval(expr)?;
                    match self.scalar_of(operand)? {
                        Value::Array(array) if kind != ArgKind::Any => Staged::Lifted(array, kind),
                        value => match coerce(kind, value, system) {
                            Ok(arg) => Staged::Fixed(arg),
                            Err(error) => {
                                failed.get_or_insert(error);
                                Staged::Fixed(Arg::Missing)
                            }
                        },
                    }
                }
            };
            staged.push(item);
        }
        if let Some(error) = failed {
            return Ok(Value::Error(error));
        }
        let (mut rows, mut columns) = (0, 0);
        for item in &staged {
            if let Staged::Lifted(array, _) = item {
                rows = rows.max(array.rows);
                columns = columns.max(array.columns);
            }
        }
        if rows == 0 {
            let fixed: Vec<Arg> = staged
                .into_iter()
                .map(|item| match item {
                    Staged::Fixed(arg) => arg,
                    Staged::Lifted(..) => unreachable!("no lifted argument"),
                })
                .collect();
            self.run.env.set_final(root);
            let value = body(&self.run.env, &fixed);
            self.run.env.set_final(false);
            return Ok(value);
        }
        let mut data = Vec::with_capacity(rows * columns);
        for row in 0..rows {
            for column in 0..columns {
                let mut element = Vec::with_capacity(staged.len());
                let mut error = None;
                for item in &staged {
                    match item {
                        Staged::Fixed(arg) => element.push(arg.clone()),
                        Staged::Lifted(array, kind) => {
                            match coerce(*kind, array.broadcast(row, column), system) {
                                Ok(arg) => element.push(arg),
                                Err(e) => {
                                    error.get_or_insert(e);
                                    element.push(Arg::Missing);
                                }
                            }
                        }
                    }
                }
                data.push(match error {
                    Some(error) => Value::Error(error),
                    None => body(&self.run.env, &element),
                });
            }
        }
        Ok(Value::array(rows, columns, data))
    }
}

/// A scalar as a body takes it, or the error that is the call's result.
fn coerce(kind: ArgKind, value: Value, system: Conv) -> Result<Arg, ErrorValue> {
    match kind {
        ArgKind::Number => number_of_at(&value, system).map(Arg::Number),
        ArgKind::Lenient => Ok(Arg::Value(value)),
        _ => match value {
            Value::Error(error) => Err(error),
            value => Ok(Arg::Value(value)),
        },
    }
}

fn array_constant(rows: &[Vec<Expr>]) -> Value {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut data = Vec::with_capacity(rows.len() * columns);
    for row in rows {
        for at in 0..columns {
            data.push(match row.get(at) {
                Some(Expr::Number(number)) => Value::Number(*number),
                Some(Expr::Text(text)) => Value::Text(text.clone()),
                Some(Expr::Bool(boolean)) => Value::Bool(*boolean),
                Some(Expr::Error(error)) => Value::Error(*error),
                _ => Value::Error(ErrorValue::Na),
            });
        }
    }
    Value::array(rows.len(), columns, data)
}

/// Whether a name's formula holds a reference that moves with its cell.
pub(crate) fn has_relative(expr: &Expr) -> bool {
    match expr {
        Expr::Ref(reference) => reference.area.is_relative(),
        Expr::Prefix { x, .. } | Expr::Percent(x) | Expr::Spill(x) | Expr::At(x) => has_relative(x),
        Expr::Binary { l, r, .. } | Expr::RangeOp(l, r) | Expr::Intersect(l, r) => {
            has_relative(l) || has_relative(r)
        }
        Expr::Union(items) => items.iter().any(has_relative),
        Expr::Call { args, .. } => args.iter().flatten().any(has_relative),
        Expr::Invoke { callee, args } => {
            has_relative(callee) || args.iter().flatten().any(has_relative)
        }
        _ => false,
    }
}

// Scalar rules ------------------------------------------------------------

/// A value as a number: empty is 0, a boolean 0 or 1, text what
/// [`text_to_number`] reads.
#[allow(dead_code)] // for the functions of piece 3 that have no year at hand
pub(crate) fn number_of(value: &Value, system: DateSystem) -> Result<f64, ErrorValue> {
    number_of_at(
        value,
        Conv {
            system,
            year: crate::value::current_year(),
        },
    )
}

/// What a conversion reads of the calculation: the date system and the year
/// a date without one takes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Conv {
    pub system: DateSystem,
    pub year: i32,
}

pub(crate) fn number_of_at(value: &Value, conv: Conv) -> Result<f64, ErrorValue> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Empty => Ok(0.0),
        Value::Bool(boolean) => Ok(f64::from(u8::from(*boolean))),
        Value::Text(text) => {
            text_to_number_at(text, conv.system, conv.year).ok_or(ErrorValue::Value)
        }
        Value::Error(error) => Err(*error),
        Value::Array(_) => Err(ErrorValue::Value),
    }
}

pub(crate) fn text_of(value: &Value) -> Result<String, ErrorValue> {
    match value {
        Value::Text(text) => Ok(text.clone()),
        Value::Number(number) => Ok(number_to_text(*number)),
        Value::Bool(true) => Ok("TRUE".to_owned()),
        Value::Bool(false) => Ok("FALSE".to_owned()),
        Value::Empty => Ok(String::new()),
        Value::Error(error) => Err(*error),
        Value::Array(_) => Err(ErrorValue::Value),
    }
}

/// `f` on a value, or on each element of an array.
fn map_array(value: &Value, f: &dyn Fn(&Value) -> Value) -> Value {
    match value {
        Value::Array(array) => Value::array(
            array.rows,
            array.columns,
            array.data.iter().map(f).collect(),
        ),
        single => f(single),
    }
}

/// A binary operator on two values or arrays: elementwise, a dimension of 1
/// repeated, `#N/A` where one is short.
pub(crate) fn apply(op: BinaryOp, a: &Value, b: &Value, system: Conv) -> Value {
    match (a, b) {
        (Value::Array(_), _) | (_, Value::Array(_)) => {
            let shape = |value: &Value| match value {
                Value::Array(array) => (array.rows, array.columns),
                _ => (1, 1),
            };
            let (rows, columns) = (shape(a).0.max(shape(b).0), shape(a).1.max(shape(b).1));
            let at = |value: &Value, row, column| match value {
                Value::Array(array) => array.broadcast(row, column),
                single => single.clone(),
            };
            let mut data = Vec::with_capacity(rows * columns);
            for row in 0..rows {
                for column in 0..columns {
                    data.push(scalar(op, &at(a, row, column), &at(b, row, column), system));
                }
            }
            Value::array(rows, columns, data)
        }
        (a, b) => scalar(op, a, b, system),
    }
}

fn scalar(op: BinaryOp, a: &Value, b: &Value, system: Conv) -> Value {
    if let Value::Error(error) = a {
        return Value::Error(*error);
    }
    if let Value::Error(error) = b {
        return Value::Error(*error);
    }
    use BinaryOp::*;
    match op {
        Concat => match (text_of(a), text_of(b)) {
            (Ok(x), Ok(y)) => Value::Text(x + &y),
            (Err(error), _) | (_, Err(error)) => Value::Error(error),
        },
        Eq | Ne | Lt | Le | Gt | Ge => {
            let order = compare(a, b);
            Value::Bool(match op {
                Eq => order.is_eq(),
                Ne => order.is_ne(),
                Lt => order.is_lt(),
                Le => order.is_le(),
                Gt => order.is_gt(),
                _ => order.is_ge(),
            })
        }
        _ => {
            let (x, y) = match (number_of_at(a, system), number_of_at(b, system)) {
                (Ok(x), Ok(y)) => (x, y),
                (Err(error), _) | (_, Err(error)) => return Value::Error(error),
            };
            arithmetic(op, x, y)
        }
    }
}

fn arithmetic(op: BinaryOp, x: f64, y: f64) -> Value {
    let result = match op {
        BinaryOp::Add => x + y,
        BinaryOp::Sub => x - y,
        BinaryOp::Mul => x * y,
        BinaryOp::Div => {
            if y == 0.0 {
                return Value::Error(ErrorValue::DivZero);
            }
            x / y
        }
        _ => {
            if x == 0.0 && y == 0.0 {
                return Value::Error(ErrorValue::Num);
            }
            if x == 0.0 && y < 0.0 {
                return Value::Error(ErrorValue::DivZero);
            }
            if x < 0.0 && y.fract() != 0.0 {
                // A real root of an odd order: `(-8)^(1/3)` is -2 (oracle Q1).
                let order = 1.0 / y;
                if (order - order.round()).abs() > 1e-9 || order.round() % 2.0 == 0.0 {
                    return Value::Error(ErrorValue::Num);
                }
                -(-x).powf(y)
            } else {
                x.powf(y)
            }
        }
    };
    if result.is_finite() {
        Value::Number(result + 0.0)
    } else {
        Value::Error(ErrorValue::Num)
    }
}

/// The result of the last operation of a formula, a sum or a difference
/// that cancels to within 2^-49 of its larger operand (a few units of the
/// last place) snaps to zero: `=0.5-0.4-0.1` is 0 and `=1*(0.5-0.4-0.1)` is
/// not (oracle Q7).
fn snap(op: BinaryOp, a: &Value, b: &Value, result: Value, conv: Conv) -> Value {
    let (Value::Number(r), Ok(x), Ok(y)) = (&result, number_of_at(a, conv), number_of_at(b, conv))
    else {
        return result;
    };
    match op {
        BinaryOp::Add => Value::Number(near_zero(*r, x, y)),
        BinaryOp::Sub => Value::Number(near_zero(*r, x, -y)),
        _ => result,
    }
}

/// `result` of `x + y`, zero when the operands cancel to within 2^-49.
pub(crate) fn near_zero(result: f64, x: f64, y: f64) -> f64 {
    if result != 0.0 && x != 0.0 && y != 0.0 && (x < 0.0) != (y < 0.0) {
        let largest = x.abs().max(y.abs());
        if result.abs() <= largest * 2f64.powi(-49) {
            return 0.0;
        }
    }
    result
}

/// The error an operand of `:` or of an intersection is, the left one first.
fn operand_error(a: &Operand, b: &Operand) -> Option<Operand> {
    [a, b].into_iter().find_map(|operand| match operand {
        Operand::Value(Value::Error(error)) => Some(Operand::Value(Value::Error(*error))),
        _ => None,
    })
}

/// The area a structured reference names in `info`, read from the cell `home`
/// (what `[#This Row]` crosses).
pub(crate) fn table_area(
    info: &TableInfo,
    table: &TableRef,
    home: CellAddress,
) -> Result<Area, ErrorValue> {
    let find = |wanted: &str| {
        info.columns
            .iter()
            .position(|column| column.to_lowercase() == wanted.to_lowercase())
    };
    let (first_column, last_column) = match &table.columns {
        None => (info.data.first_column, info.data.last_column),
        Some((first, last)) => match (find(first), find(last)) {
            (Some(a), Some(b)) => (
                info.data.first_column + a.min(b) as u32,
                info.data.first_column + a.max(b) as u32,
            ),
            _ => return Err(ErrorValue::Ref),
        },
    };
    let items: &[TableItem] = if table.items.is_empty() {
        &[TableItem::Data]
    } else {
        &table.items
    };
    let mut rows: Option<(u32, u32)> = None;
    for item in items {
        let span = match item {
            TableItem::Data => Some((info.data.first_row, info.data.last_row)),
            TableItem::Headers => info.header.map(|h| (h.first_row, h.last_row)),
            TableItem::Totals => info.totals.map(|t| (t.first_row, t.last_row)),
            TableItem::All => Some((
                info.header.map_or(info.data.first_row, |h| h.first_row),
                info.totals.map_or(info.data.last_row, |t| t.last_row),
            )),
            TableItem::ThisRow => {
                let row = home.row;
                (home.sheet as usize == info.sheet
                    && (info.data.first_row..=info.data.last_row).contains(&row))
                .then_some((row, row))
            }
        };
        let Some((first, last)) = span else {
            return Err(if *item == TableItem::ThisRow {
                ErrorValue::Value
            } else {
                ErrorValue::Ref
            });
        };
        rows = Some(rows.map_or((first, last), |(a, b)| (a.min(first), b.max(last))));
    }
    let (first_row, last_row) = rows.expect("an item");
    Ok(Area {
        first_row,
        last_row,
        first_column,
        last_column,
    })
}
