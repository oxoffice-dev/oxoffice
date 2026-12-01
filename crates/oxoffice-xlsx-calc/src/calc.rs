//! The dependency graph and the scheduler.
//!
//! Edges are areas: a formula's precedents are the areas of its references,
//! names and table references, and the cells that read an area are found
//! through a per-sheet interval index. An edit dirties the closure of its
//! cells over dependents; the formulas of the closure are calculated on
//! demand, on an explicit stack, each after the formulas it reads; a result
//! equal to the stored value does not dirty what reads it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use oxoffice_numfmt::DateTime;
use oxoffice_xlsx_formula::{ErrorValue, Expr, Formula, MAX_COLUMNS, MAX_ROWS, Scope};

use crate::cellset::{CellSet, Dep, DepIndex};
use crate::eval::{Abort, Eval, Operand, Run, has_relative, table_area};
use crate::registry::{Env, Registry};
use crate::value::{ArrayValue, MAX_ARRAY, Value};
use crate::{Area, CellAddress, FormulaKind, FormulaSource, NameScope, Source};

/// Why a formula keeps its old value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// A function the registry lacks.
    UnknownFunction(String),
    ExternalReference,
    DataTable,
    /// In a circular reference.
    Cycle,
    /// A result of more than 4,000,000 elements.
    TooLarge,
    /// A spill that something the evaluator cannot see stands in.
    SpillBlocked,
    /// Iterative calculation is on and is not computed.
    Iteration,
    /// Reads a cell that is skipped.
    DependsOnSkipped,
    /// Anything else the evaluator does not do (a called LAMBDA, a name
    /// with a relative reference, a formula it cannot read).
    Unsupported(String),
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SkipReason::UnknownFunction(name) => write!(f, "{name} is not computed yet"),
            SkipReason::ExternalReference => f.write_str("it reads another workbook"),
            SkipReason::DataTable => f.write_str("a data table is not computed"),
            SkipReason::Cycle => f.write_str("it is in a circular reference"),
            SkipReason::TooLarge => f.write_str("its result holds over 4,000,000 values"),
            SkipReason::SpillBlocked => f.write_str("its spill meets something not seen"),
            SkipReason::Iteration => f.write_str("iterative calculation is not computed"),
            SkipReason::DependsOnSkipped => f.write_str("it reads a formula that is skipped"),
            SkipReason::Unsupported(what) => write!(f, "{what} is not computed"),
        }
    }
}

/// How a calculation runs.
#[derive(Clone, Debug, Default)]
pub struct CalcOptions {
    /// The time `TODAY` and `NOW` read; the system's when `None`.
    pub now: Option<DateTime>,
    /// The offset from UTC of the system's time.
    pub utc_offset_minutes: i32,
    /// Seeds `RAND`; time-based when `None`.
    pub seed: Option<u64>,
    /// Calculate every formula, trusting no stored value.
    pub everything: bool,
}

/// A formula that keeps its old value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub cell: CellAddress,
    pub reason: SkipReason,
}

/// What a spilling formula did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpillResult {
    pub anchor: CellAddress,
    /// The range it filled before.
    pub old: Option<Area>,
    /// The range it fills now; `None` when the spill is blocked (`#SPILL!`
    /// in the anchor) or skipped.
    pub new: Option<Area>,
}

/// What a recalculation changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// The cells whose value is not the stored one, row-major: formulas,
    /// the cells they spilled over, and cells an old spill leaves empty.
    pub values: Vec<(CellAddress, Value)>,
    pub spills: Vec<SpillResult>,
    /// Every formula that keeps its old value, from this and earlier runs.
    pub skipped: Vec<Skipped>,
    pub cycles: Vec<Vec<CellAddress>>,
    /// The formulas that were calculated (the others were not dirtied, or
    /// read nothing that changed).
    pub computed: usize,
}

#[derive(Clone, Debug)]
pub(crate) enum EntryKind {
    Plain,
    /// An array formula over a fixed range.
    Array(Area),
    /// A dynamic array formula: it spills.
    Dynamic,
}

/// The formula of a cell.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub tree: usize,
    /// How far the cell is from the cell the tree was written for.
    pub offset: (i64, i64),
    pub kind: EntryKind,
    /// The range a dynamic formula fills.
    pub spill: Option<Area>,
    pub generation: u32,
    pub dynamic_generation: u32,
    /// What the last calculation read that the text does not name.
    pub dynamic_reads: Vec<(usize, Area)>,
}

/// A parsed formula, shared by a group.
#[derive(Clone, Debug)]
pub(crate) struct Tree {
    pub formula: Result<Formula, String>,
    pub volatile: bool,
    /// Reads cells its text does not name.
    pub dynamic: bool,
    /// The data table's skip.
    pub data_table: bool,
}

/// The graph of a workbook's formulas and what is dirty in it.
#[derive(Clone, Debug)]
pub struct Calc {
    pub(crate) registry: Arc<Registry>,
    pub(crate) entries: HashMap<CellAddress, Entry>,
    /// The formulas that fill a range (array and dynamic array formulas):
    /// where to look for the formula a cell of such a range is part of.
    pub(crate) fills: HashSet<CellAddress>,
    trees: Vec<Tree>,
    shared: HashMap<CellAddress, usize>,
    index: DepIndex,
    /// Entries whose precedents are not in the index yet.
    unindexed: Vec<CellAddress>,
    seeds: HashSet<CellAddress>,
    /// Edges of the index that no entry reads any more.
    garbage: usize,
    skipped: HashMap<CellAddress, SkipReason>,
    skipped_set: CellSet,
    generation: u32,
}

impl Calc {
    /// Parses every formula of `source` once (a shared group once) and
    /// indexes what each reads. Uses the tier-1 functions.
    pub fn build(source: &dyn Source) -> Calc {
        Calc::build_with(source, Arc::new(Registry::tier1()))
    }

    pub fn build_with(source: &dyn Source, registry: Arc<Registry>) -> Calc {
        let mut calc = Calc {
            registry,
            entries: HashMap::new(),
            fills: HashSet::new(),
            trees: Vec::new(),
            shared: HashMap::new(),
            index: DepIndex::default(),
            unindexed: Vec::new(),
            seeds: HashSet::new(),
            garbage: 0,
            skipped: HashMap::new(),
            skipped_set: CellSet::default(),
            generation: 0,
        };
        source.formulas(&mut |at, formula| calc.insert(at, formula));
        calc.index_new(source);
        calc
    }

    fn insert(&mut self, at: CellAddress, formula: FormulaSource) {
        let (tree, offset) = match &formula.kind {
            FormulaKind::Shared { master } => {
                let tree = match self.shared.get(master) {
                    Some(&tree) => tree,
                    None => {
                        let tree = self.add_tree(&formula.text, false);
                        self.shared.insert(*master, tree);
                        tree
                    }
                };
                (
                    tree,
                    (
                        i64::from(at.row) - i64::from(master.row),
                        i64::from(at.column) - i64::from(master.column),
                    ),
                )
            }
            kind => (
                self.add_tree(&formula.text, matches!(kind, FormulaKind::DataTable)),
                (0, 0),
            ),
        };
        let (kind, spill) = match formula.kind {
            // An array formula fills its range as a spill fills its own.
            FormulaKind::Array { range } => (EntryKind::Array(range), Some(range)),
            FormulaKind::Dynamic { range } => (EntryKind::Dynamic, range),
            _ => (EntryKind::Plain, None),
        };
        self.generation += 1;
        if !matches!(kind, EntryKind::Plain) {
            self.fills.insert(at);
        }
        self.entries.insert(
            at,
            Entry {
                tree,
                offset,
                kind,
                spill,
                generation: self.generation,
                dynamic_generation: 0,
                dynamic_reads: Vec::new(),
            },
        );
        self.unindexed.push(at);
    }

    fn add_tree(&mut self, text: &str, data_table: bool) -> usize {
        let tree = parse_tree(&self.registry, text, data_table);
        self.trees.push(tree);
        self.trees.len() - 1
    }

    /// Evaluates `formula`, written as a conditional format or a validation
    /// writes one (no `=`, relative references read from `base`), in each of
    /// `cells`: a reference moves by the distance from `base` to the cell, as
    /// in a shared formula. Nothing is calculated but the formula itself, from
    /// the values `source` stores; a cell this graph skipped is skipped for
    /// the formula that reads it. The graph is not changed.
    pub fn evaluate_in(
        &self,
        source: &dyn Source,
        options: &CalcOptions,
        formula: &str,
        base: CellAddress,
        cells: &[CellAddress],
    ) -> Vec<Result<Value, SkipReason>> {
        let tree = parse_tree(&self.registry, formula, false);
        let mut run = Run::new(source, self, environment(source, options));
        run.skipped = self.skipped.clone();
        run.skipped_set = self.skipped_set.clone();
        cells
            .iter()
            .map(|&at| {
                let entry = Entry {
                    tree: 0,
                    offset: (
                        i64::from(at.row) - i64::from(base.row),
                        i64::from(at.column) - i64::from(base.column),
                    ),
                    kind: EntryKind::Plain,
                    spill: None,
                    generation: 0,
                    dynamic_generation: 0,
                    dynamic_reads: Vec::new(),
                };
                let mut eval = Eval::new(&mut run, at, &entry, &tree);
                let result = match &tree.formula {
                    Ok(formula) => eval
                        .eval_root(&formula.root)
                        .and_then(|operand| result_value(&mut eval, operand)),
                    Err(message) => Err(Abort(SkipReason::Unsupported(format!(
                        "a formula that cannot be read ({message})"
                    )))),
                };
                match result {
                    Err(Abort(reason)) => Err(reason),
                    // Nothing is pending: a need cannot be waited for.
                    Ok(_) if !eval.needs.is_empty() => Err(SkipReason::Unsupported(
                        "a dependency it cannot wait for".to_owned(),
                    )),
                    Ok(value) => Ok(value),
                }
            })
            .collect()
    }

    /// Puts the precedents of the formulas added since in the index.
    fn index_new(&mut self, source: &dyn Source) {
        let mut names = HashMap::new();
        for at in std::mem::take(&mut self.unindexed) {
            let Some(entry) = self.entries.get(&at) else {
                continue;
            };
            let dep = Dep {
                cell: at,
                generation: entry.generation,
                dynamic_generation: 0,
            };
            for (sheet, area) in self.precedents(source, at, entry, &mut names) {
                self.index.insert(sheet as u32, area, dep);
            }
        }
    }

    /// The areas a formula reads as its text names them.
    fn precedents(
        &self,
        source: &dyn Source,
        at: CellAddress,
        entry: &Entry,
        names: &mut HashMap<String, Option<Arc<Formula>>>,
    ) -> Vec<(usize, Area)> {
        let mut out = Vec::new();
        if let Ok(formula) = &self.trees[entry.tree].formula {
            let mut walk = Walk {
                source,
                home: at,
                offset: entry.offset,
                names,
                out: &mut out,
            };
            walk.expr(&formula.root, 0);
        }
        out
    }

    /// Notes that the cells changed: the next calculation starts from them.
    pub fn mark_dirty(&mut self, cells: &[CellAddress]) {
        self.seeds.extend(cells.iter().copied());
    }

    /// Replaces the formula of a cell (`None` removes it), which is dirty
    /// from now on. The facade rebuilds with [`Calc::build`] when a name, a
    /// table or the sheet order changes.
    pub fn update(&mut self, at: CellAddress, formula: Option<&str>) {
        self.update_source(
            at,
            formula.map(|text| FormulaSource {
                text: text.into(),
                kind: FormulaKind::Plain,
            }),
        );
    }

    /// As [`Calc::update`], with the kind of the formula.
    pub fn update_source(&mut self, at: CellAddress, formula: Option<FormulaSource>) {
        self.garbage += usize::from(self.entries.remove(&at).is_some());
        self.fills.remove(&at);
        if self.skipped_set.remove(at) {
            self.skipped.remove(&at);
        }
        if let Some(formula) = formula {
            self.insert(at, formula);
        }
        self.seeds.insert(at);
    }

    #[cfg(test)]
    pub(crate) fn index_edges(&self) -> usize {
        self.index.len()
    }

    #[cfg(test)]
    pub(crate) fn trees_len(&self) -> usize {
        self.trees.len()
    }

    /// Whether the cell is a formula that keeps an old value.
    pub fn is_skipped(&self, at: CellAddress) -> bool {
        self.skipped_set.contains(at) && self.entries.contains_key(&at)
    }

    /// Whether the cell holds a formula this graph knows.
    pub fn has_formula(&self, at: CellAddress) -> bool {
        self.entries.contains_key(&at)
    }

    /// The formulas that keep an old value, as the last calculation left
    /// them.
    pub fn skipped(&self) -> Vec<Skipped> {
        let mut skipped: Vec<Skipped> = self
            .skipped
            .iter()
            .filter(|(cell, _)| self.entries.contains_key(cell))
            .map(|(cell, reason)| Skipped {
                cell: *cell,
                reason: reason.clone(),
            })
            .collect();
        skipped.sort_by_key(|item| item.cell);
        skipped
    }

    /// Calculates what the edits dirtied, and the volatile formulas.
    pub fn recalculate(&mut self, source: &dyn Source, options: &CalcOptions) -> Outcome {
        self.run(source, options, true)
    }

    /// Calculates what the edits dirtied, as the automatic calculation after
    /// an edit does: the volatile formulas are left alone.
    pub fn recalculate_dirty(&mut self, source: &dyn Source, options: &CalcOptions) -> Outcome {
        self.run(source, options, false)
    }

    fn run(&mut self, source: &dyn Source, options: &CalcOptions, volatile: bool) -> Outcome {
        self.index_new(source);
        self.index.settle();
        let seeds: Vec<CellAddress> = {
            let mut seeds: Vec<_> = std::mem::take(&mut self.seeds).into_iter().collect();
            seeds.sort();
            seeds
        };
        let mut forced: HashSet<CellAddress> = HashSet::new();
        let mut order: Vec<CellAddress> = Vec::new();
        let mut visited: HashSet<CellAddress> = HashSet::new();
        let mut queue: VecDeque<CellAddress> = VecDeque::new();
        let mut changed_seeds = Vec::new();
        if options.everything {
            order = self.entries.keys().copied().collect();
            order.sort();
            forced.extend(order.iter().copied());
            visited.extend(order.iter().copied());
        } else {
            for &seed in &seeds {
                if self.entries.contains_key(&seed) {
                    // A formula is calculated; its result says if it changed.
                    if visited.insert(seed) {
                        order.push(seed);
                        forced.insert(seed);
                    }
                } else {
                    changed_seeds.push(seed);
                }
                queue.push_back(seed);
            }
            if volatile {
                let mut cells: Vec<CellAddress> = self
                    .entries
                    .iter()
                    .filter(|(_, entry)| self.trees[entry.tree].volatile)
                    .map(|(cell, _)| *cell)
                    .collect();
                cells.sort();
                for cell in cells {
                    if visited.insert(cell) {
                        order.push(cell);
                        forced.insert(cell);
                    }
                    queue.push_back(cell);
                }
            }
            let mut found = Vec::new();
            while let Some(cell) = queue.pop_front() {
                found.clear();
                self.dependents(cell, &mut found);
                if let Some(extent) = self.entries.get(&cell).and_then(|entry| entry.spill) {
                    self.dependents_in(extent, cell.sheet, &mut found);
                }
                for dep in found.drain(..) {
                    if visited.insert(dep) {
                        order.push(dep);
                        queue.push_back(dep);
                    }
                }
            }
        }

        let taken_skipped = std::mem::take(&mut self.skipped);
        let taken_set = std::mem::take(&mut self.skipped_set);
        let env = environment(source, options);
        let calc: &Calc = self;
        let mut run = Run::new(source, calc, env);
        run.skipped = taken_skipped;
        run.skipped_set = taken_set;
        for seed in &changed_seeds {
            run.changed.insert(*seed);
        }
        for cell in &order {
            run.pending.insert(*cell);
            if let Some(extent) = calc.entries.get(cell).and_then(|e| e.spill) {
                run.pending_spills.push((*cell, extent));
            }
        }
        let mut scheduler = Scheduler {
            forced,
            order,
            cycles: Vec::new(),
            spills: Vec::new(),
            computed: 0,
            reads: HashMap::new(),
            names: HashMap::new(),
        };
        let mut at = 0;
        while at < scheduler.order.len() {
            let cell = scheduler.order[at];
            at += 1;
            if run.pending.contains(cell) {
                scheduler.drive(&mut run, cell);
            }
        }
        let Scheduler {
            cycles,
            spills,
            reads,
            computed,
            ..
        } = scheduler;
        let mut values: Vec<(CellAddress, Value)> = Vec::new();
        for (&sheet, cells) in &run.values {
            for (&(row, column), value) in cells {
                let at = CellAddress { sheet, row, column };
                if run.differs.contains(at) {
                    values.push((at, value.clone()));
                }
            }
        }
        values.sort_by_key(|(at, _)| *at);
        let Run {
            skipped,
            skipped_set,
            spills: extents,
            ..
        } = run;
        self.skipped = skipped;
        self.skipped_set = skipped_set;
        for (anchor, extent) in extents {
            if let Some(entry) = self.entries.get_mut(&anchor) {
                entry.spill = extent;
            }
        }
        let mut dependent_edges = Vec::new();
        for (cell, areas) in reads {
            if let Some(entry) = self.entries.get_mut(&cell) {
                // The same reads again: the edges in the index stand.
                if entry.dynamic_reads == areas {
                    continue;
                }
                self.garbage += entry.dynamic_reads.len();
                entry.dynamic_generation += 1;
                entry.dynamic_reads = areas.clone();
                let dep = Dep {
                    cell,
                    generation: entry.generation,
                    dynamic_generation: entry.dynamic_generation,
                };
                dependent_edges.push((dep, areas));
            }
        }
        for (dep, areas) in dependent_edges {
            for (sheet, area) in areas {
                self.index.insert_dynamic(sheet as u32, area, dep);
            }
        }
        // Edges nothing reads any more are dropped once they are many.
        if self.garbage > 4096 && self.garbage > self.entries.len() {
            let entries = &self.entries;
            self.index.retain(|dep| valid(entries, dep));
            self.garbage = 0;
        }
        Outcome {
            values,
            spills,
            skipped: self.skipped(),
            cycles,
            computed,
        }
    }

    /// The formulas that read a cell of `area`, valid ones only.
    fn dependents_in(&self, area: Area, sheet: u32, out: &mut Vec<CellAddress>) {
        let mut deps = Vec::new();
        self.index.dependents_in(sheet, area, &mut deps);
        out.extend(
            deps.into_iter()
                .filter(|dep| self.valid(dep))
                .map(|dep| dep.cell),
        );
    }

    fn valid(&self, dep: &Dep) -> bool {
        valid(&self.entries, dep)
    }

    /// The formulas that read `at`, valid ones only.
    fn dependents(&self, at: CellAddress, out: &mut Vec<CellAddress>) {
        let mut deps = Vec::new();
        self.index.dependents(at, &mut deps);
        out.extend(
            deps.into_iter()
                .filter(|dep| self.valid(dep))
                .map(|dep| dep.cell),
        );
    }
}

/// Whether an edge of the index is still one an entry reads.
fn valid(entries: &HashMap<CellAddress, Entry>, dep: &Dep) -> bool {
    entries.get(&dep.cell).is_some_and(|entry| {
        entry.generation == dep.generation
            && (dep.dynamic_generation == 0 || dep.dynamic_generation == entry.dynamic_generation)
    })
}

/// The most cells of a range a spill or an array formula walks: an old range
/// the file gives that is larger is not (such a formula is skipped).
fn walkable(area: Area) -> bool {
    u64::from(area.rows()) * u64::from(area.columns()) <= MAX_ARRAY as u64
}

fn cells_of(area: Area, sheet: u32) -> impl Iterator<Item = CellAddress> {
    (area.first_row..=area.last_row).flat_map(move |row| {
        (area.first_column..=area.last_column).map(move |column| CellAddress { sheet, row, column })
    })
}

/// A formula read, with what its text says about how it is calculated.
fn parse_tree(registry: &Registry, text: &str, data_table: bool) -> Tree {
    let formula = Formula::parse(text).map_err(|error| error.to_string());
    let (mut volatile, mut dynamic) = (false, false);
    if let Ok(formula) = &formula {
        analyse(&formula.root, registry, &mut volatile, &mut dynamic);
    }
    Tree {
        formula,
        volatile,
        dynamic,
        data_table,
    }
}

/// Whether a formula is volatile, and whether it reads cells it does not
/// name.
fn analyse(expr: &Expr, registry: &Registry, volatile: &mut bool, dynamic: &mut bool) {
    match expr {
        Expr::Call { name, args } => {
            if let Some(function) = registry.get(name) {
                *volatile |= function.volatile;
                *dynamic |= function.dynamic;
            }
            for arg in args.iter().flatten() {
                analyse(arg, registry, volatile, dynamic);
            }
        }
        Expr::Spill(x) => {
            *dynamic = true;
            analyse(x, registry, volatile, dynamic);
        }
        Expr::Prefix { x, .. } | Expr::Percent(x) | Expr::At(x) => {
            analyse(x, registry, volatile, dynamic)
        }
        Expr::Binary { l, r, .. } | Expr::RangeOp(l, r) | Expr::Intersect(l, r) => {
            analyse(l, registry, volatile, dynamic);
            analyse(r, registry, volatile, dynamic);
        }
        Expr::Union(items) => items
            .iter()
            .for_each(|item| analyse(item, registry, volatile, dynamic)),
        Expr::Invoke { callee, args } => {
            analyse(callee, registry, volatile, dynamic);
            for arg in args.iter().flatten() {
                analyse(arg, registry, volatile, dynamic);
            }
        }
        _ => {}
    }
}

/// The areas an expression names.
struct Walk<'a> {
    source: &'a dyn Source,
    home: CellAddress,
    offset: (i64, i64),
    names: &'a mut HashMap<String, Option<Arc<Formula>>>,
    out: &'a mut Vec<(usize, Area)>,
}

impl Walk<'_> {
    fn sheet_named(&self, name: &str) -> Option<usize> {
        let names = self.source.sheet_names();
        names.iter().position(|sheet| sheet == name).or_else(|| {
            let lower = name.to_lowercase();
            names.iter().position(|sheet| sheet.to_lowercase() == lower)
        })
    }

    fn expr(&mut self, expr: &Expr, depth: usize) {
        match expr {
            Expr::Ref(reference) => {
                let Some(area) = reference.area.resolve(self.offset.0, self.offset.1) else {
                    return;
                };
                match &reference.scope {
                    Scope::Home => self.out.push((self.home.sheet as usize, area)),
                    Scope::Sheet(name) => {
                        if let Some(sheet) = self.sheet_named(name) {
                            self.out.push((sheet, area));
                        }
                    }
                    Scope::Span(first, last) => {
                        if let (Some(a), Some(b)) =
                            (self.sheet_named(first), self.sheet_named(last))
                        {
                            self.out
                                .extend((a.min(b)..=a.max(b)).map(|sheet| (sheet, area)));
                        }
                    }
                    Scope::Deleted | Scope::External(..) => {}
                }
            }
            Expr::Name(name) if depth < 4 => {
                let scope = match &name.scope {
                    Scope::Home => NameScope::Cell(self.home.sheet as usize),
                    Scope::Sheet(sheet) => NameScope::Sheet(sheet),
                    _ => return,
                };
                let Some(defined) = self.source.name(scope, &name.name) else {
                    return;
                };
                let formula = self
                    .names
                    .entry(defined.formula.clone())
                    .or_insert_with(|| Formula::parse(&defined.formula).ok().map(Arc::new))
                    .clone();
                if let Some(formula) = formula
                    && !has_relative(&formula.root)
                {
                    let offset = std::mem::take(&mut self.offset);
                    self.expr(&formula.root, depth + 1);
                    self.offset = offset;
                }
            }
            Expr::TableRef(table) => {
                if let Some(info) = table
                    .table
                    .as_ref()
                    .and_then(|name| self.source.table(name))
                    && let Ok(area) = table_area(&info, table, self.home)
                {
                    self.out.push((info.sheet, area));
                }
            }
            Expr::Prefix { x, .. } | Expr::Percent(x) | Expr::Spill(x) | Expr::At(x) => {
                self.expr(x, depth)
            }
            Expr::Binary { l, r, .. } | Expr::RangeOp(l, r) | Expr::Intersect(l, r) => {
                // Read down the left side: a long sum is a loop.
                let mut stack = vec![&**r];
                let mut current = &**l;
                while let Expr::Binary { l, r, .. } = current {
                    stack.push(r);
                    current = l;
                }
                self.expr(current, depth);
                while let Some(next) = stack.pop() {
                    self.expr(next, depth);
                }
            }
            Expr::Union(items) => items.iter().for_each(|item| self.expr(item, depth)),
            Expr::Call { args, .. } => {
                for arg in args.iter().flatten() {
                    self.expr(arg, depth);
                }
            }
            Expr::Invoke { callee, args } => {
                self.expr(callee, depth);
                for arg in args.iter().flatten() {
                    self.expr(arg, depth);
                }
            }
            _ => {}
        }
    }
}

static CLOCK: std::sync::OnceLock<fn() -> f64> = std::sync::OnceLock::new();

/// Gives the calculation a clock, as seconds since 1970-01-01 UTC, for the
/// platforms that have none of their own: a browser's WebAssembly cannot read
/// the system time (`SystemTime::now` panics there), so its bindings pass the
/// page's. It is used wherever a calculation reads the time without
/// [`CalcOptions::now`] or [`CalcOptions::seed`], which includes the
/// recalculation after each edit. Only the first call counts.
pub fn set_clock(clock: fn() -> f64) {
    let _ = CLOCK.set(clock);
}

/// Seconds since 1970-01-01 UTC: the clock set with [`set_clock`], else the
/// system's; `None` where there is neither (WebAssembly in a browser, before
/// a clock is set), and the epoch and a fixed seed stand in.
fn unix_seconds() -> Option<f64> {
    if let Some(clock) = CLOCK.get() {
        return Some(clock());
    }
    if cfg!(all(target_arch = "wasm32", target_os = "unknown")) {
        return None;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_secs_f64())
}

fn environment(source: &dyn Source, options: &CalcOptions) -> Env {
    let now = options
        .now
        .unwrap_or_else(|| system_time(options.utc_offset_minutes));
    let seed = options
        .seed
        .unwrap_or_else(|| unix_seconds().map_or(1, |seconds| (seconds * 1e9) as u64));
    Env::new(source.date_system(), now, seed)
}

/// The system clock as a date and time, shifted by `offset_minutes` from UTC.
pub fn system_time(offset_minutes: i32) -> DateTime {
    let seconds =
        unix_seconds().map_or(0, |seconds| seconds as i64) + i64::from(offset_minutes) * 60;
    let (days, within) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    DateTime {
        year,
        month,
        day,
        hour: (within / 3600) as u32,
        minute: (within / 60 % 60) as u32,
        second: (within % 60) as u32,
        millisecond: 0,
    }
}

// The scheduler -------------------------------------------------------------

struct Scheduler {
    forced: HashSet<CellAddress>,
    /// The formulas to calculate, in the order of the closure; late dirty
    /// ones are added.
    order: Vec<CellAddress>,
    cycles: Vec<Vec<CellAddress>>,
    spills: Vec<SpillResult>,
    computed: usize,
    reads: HashMap<CellAddress, Vec<(usize, Area)>>,
    names: HashMap<String, Option<Arc<Formula>>>,
}

enum Step {
    Done,
    /// The areas of the first read that found a cell to wait for.
    Needs(Vec<(u32, Area)>),
}

// The most entries `Scheduler::drive` held to visit on this thread (the
// tests bound what waiting formulas keep).
#[cfg(test)]
thread_local! {
    pub(crate) static PEAK_TO_VISIT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a formula waits for, not yet visited: the pending cells of an area
/// from a cursor on. The area is one entry however many cells it holds, so
/// the formulas that wait for the same cells share them.
struct Visit {
    sheet: u32,
    area: Area,
    column: u32,
    row: u32,
}

impl Visit {
    /// Puts `needs` on `todo` so that the first is visited first.
    fn push_all(todo: &mut Vec<Visit>, needs: &[(u32, Area)]) {
        todo.extend(needs.iter().rev().map(|&(sheet, area)| Visit {
            sheet,
            area,
            column: area.first_column,
            row: area.first_row,
        }));
    }

    /// The next pending cell of the area, or `None` when it has none left.
    fn next(&mut self, pending: &CellSet) -> Option<CellAddress> {
        let cell = pending.first_in_area_from(self.sheet, self.area, self.column, self.row)?;
        self.column = cell.column;
        self.row = cell.row.saturating_add(1);
        Some(cell)
    }
}

impl Scheduler {
    /// Calculates `root` and what it needs, on an explicit stack.
    ///
    /// The stack is the chain of formulas each waiting for the next, so a
    /// cell found on it again is a cycle. What a formula still has to wait
    /// for is not on the stack: it is visited one cell at a time, from
    /// `todo`, so a cell the formula reads twice, or a cell another one it
    /// reads depends on, is never taken for an ancestor. `todo` keeps the
    /// areas, not cells, so a formula that waits for a range holds one entry,
    /// however many formulas wait for the same cells and however they lie.
    fn drive(&mut self, run: &mut Run<'_>, root: CellAddress) {
        // The chain, each cell with where its own needs start in `todo`.
        let mut stack: Vec<(CellAddress, usize)> = vec![(root, 0)];
        let mut on_stack: HashMap<CellAddress, usize> = HashMap::from([(root, 0)]);
        // The needs not visited yet, the next one in the last entry.
        let mut todo: Vec<Visit> = Vec::new();
        while let Some(&(top, base)) = stack.last() {
            if !run.pending.contains(top) {
                stack.pop();
                on_stack.remove(&top);
                todo.truncate(base);
                continue;
            }
            if todo.len() > base {
                let Some(visit) = todo.last_mut() else {
                    continue;
                };
                let Some(need) = visit.next(&run.pending) else {
                    todo.pop();
                    continue;
                };
                if let Some(&from) = on_stack.get(&need) {
                    let members: Vec<CellAddress> = stack[from..].iter().map(|f| f.0).collect();
                    for member in &members {
                        on_stack.remove(member);
                        self.finish(run, *member);
                        run.skip(*member, SkipReason::Cycle);
                        run.changed.insert(*member);
                    }
                    todo.truncate(stack[from].1);
                    stack.truncate(from);
                    self.cycles.push(members);
                } else if run.pending.contains(need) {
                    on_stack.insert(need, stack.len());
                    stack.push((need, todo.len()));
                }
                continue;
            }
            if !self.forced.contains(&top) && self.unaffected(run, top) {
                self.finish(run, top);
                continue;
            }
            if let Step::Needs(needs) = self.step(run, top) {
                if needs
                    .iter()
                    .any(|&(sheet, area)| run.pending.any_in_area(sheet, area))
                {
                    Visit::push_all(&mut todo, &needs);
                    #[cfg(test)]
                    PEAK_TO_VISIT.with(|peak| peak.set(peak.get().max(todo.len())));
                } else {
                    // A need that is not pending cannot be waited for.
                    self.finish(run, top);
                    run.skip(
                        top,
                        SkipReason::Unsupported("a dependency it cannot wait for".to_owned()),
                    );
                    run.changed.insert(top);
                }
            }
        }
    }

    /// Takes `cell` out of what is pending.
    fn finish(&mut self, run: &mut Run<'_>, cell: CellAddress) {
        run.pending.remove(cell);
        run.pending_spills.retain(|(anchor, _)| *anchor != cell);
    }

    /// Whether none of what `cell` reads can have changed.
    fn unaffected(&mut self, run: &Run<'_>, cell: CellAddress) -> bool {
        let Some(entry) = run.calc.entries.get(&cell) else {
            return true;
        };
        let reads = run
            .calc
            .precedents(run.source, cell, entry, &mut self.names);
        let dynamic = self.reads.get(&cell).unwrap_or(&entry.dynamic_reads);
        !reads.iter().chain(dynamic).any(|(sheet, area)| {
            let sheet = *sheet as u32;
            run.pending.any_in_area(sheet, *area)
                || run.changed.any_in_area(sheet, *area)
                || run.skipped_set.any_in_area(sheet, *area)
        }) && !run.pending_spills.iter().any(|(_, old)| {
            reads
                .iter()
                .any(|(s, a)| *s as u32 == cell.sheet && a.intersects(old))
        })
    }

    fn step(&mut self, run: &mut Run<'_>, at: CellAddress) -> Step {
        let calc = run.calc;
        let Some(entry) = calc.entries.get(&at) else {
            self.finish(run, at);
            return Step::Done;
        };
        let tree = &calc.trees[entry.tree];
        let (result, needs, reads) = {
            let mut eval = Eval::new(run, at, entry, tree);
            let result = match &tree.formula {
                _ if tree.data_table => Err(Abort(SkipReason::DataTable)),
                Ok(formula) => eval
                    .eval_root(&formula.root)
                    .and_then(|operand| result_value(&mut eval, operand)),
                Err(message) => Err(Abort(SkipReason::Unsupported(format!(
                    "a formula that cannot be read ({message})"
                )))),
            };
            (result, eval.needs, eval.reads)
        };
        if !needs.is_empty() {
            return Step::Needs(needs);
        }
        self.finish(run, at);
        if let Some(reads) = reads {
            self.reads.insert(at, reads);
        }
        match result {
            Err(Abort(reason)) => self.skipped(run, at, entry, reason),
            Ok(value) => {
                self.computed += 1;
                self.store(run, at, entry, value);
            }
        }
        Step::Done
    }

    fn skipped(&mut self, run: &mut Run<'_>, at: CellAddress, entry: &Entry, reason: SkipReason) {
        run.skip(at, reason);
        run.changed.insert(at);
        if let Some(old) = entry.spill.filter(|old| walkable(*old)) {
            // What the old spill left behind is out of date too.
            for cell in cells_of(old, at.sheet) {
                if cell != at {
                    run.skip(cell, SkipReason::DependsOnSkipped);
                    run.changed.insert(cell);
                }
            }
        }
    }

    /// Records the value of a cell calculated in this run.
    fn set(&mut self, run: &mut Run<'_>, at: CellAddress, value: Value) {
        let was_skipped = run.unskip(at);
        let old = run.stored(at);
        if !old.same_as(&value) {
            run.differs.insert(at);
        }
        if was_skipped || !old.same_as(&value) {
            run.changed.insert(at);
        }
        run.set_value(at, value);
    }

    fn store(&mut self, run: &mut Run<'_>, at: CellAddress, entry: &Entry, value: Value) {
        match (&entry.kind, value) {
            (EntryKind::Plain, Value::Array(array)) => {
                self.set(run, at, zeros(array).get(0, 0).clone());
            }
            (EntryKind::Plain, value) => self.set(run, at, value),
            (EntryKind::Array(range), value) => {
                let array = zeros(as_array(value));
                for row in range.first_row..=range.last_row {
                    for column in range.first_column..=range.last_column {
                        let element = array.broadcast(
                            (row - range.first_row) as usize,
                            (column - range.first_column) as usize,
                        );
                        self.set(
                            run,
                            CellAddress {
                                sheet: at.sheet,
                                row,
                                column,
                            },
                            element,
                        );
                    }
                }
            }
            (EntryKind::Dynamic, value) => self.spill(run, at, entry, zeros(as_array(value))),
        }
    }

    fn spill(&mut self, run: &mut Run<'_>, at: CellAddress, entry: &Entry, array: Arc<ArrayValue>) {
        let old = entry.spill;
        if array.data.len() > MAX_ARRAY {
            self.skipped(run, at, entry, SkipReason::TooLarge);
            return;
        }
        let first = Area::cell(at.row, at.column);
        let extent = Area {
            first_row: at.row,
            first_column: at.column,
            last_row: at.row.saturating_add(array.rows as u32 - 1),
            last_column: at.column.saturating_add(array.columns as u32 - 1),
        };
        let sheet = at.sheet as usize;
        let within_old = |cell: CellAddress| {
            old.is_some_and(|old| old.contains(cell.row, cell.column)) || cell == at
        };
        let blocked = extent.last_row >= MAX_ROWS
            || extent.last_column >= MAX_COLUMNS
            || run.spills.iter().any(|(anchor, other)| {
                *anchor != at && other.is_some_and(|o| o.intersects(&extent))
            })
            || (extent != first && run.source.merged(sheet, extent))
            || {
                let mut meets = false;
                if extent != first {
                    run.source.cells(sheet, extent, &mut |cell, _| {
                        meets |=
                            !within_old(cell) || run.calc.entries.contains_key(&cell) && cell != at;
                    });
                }
                meets
            };
        // The cells of the old range the new one leaves, emptied.
        let clear = |this: &mut Self, run: &mut Run<'_>, keep: Option<Area>| {
            if let Some(old) = old.filter(|old| walkable(*old)) {
                for cell in cells_of(old, at.sheet) {
                    if cell != at && !keep.is_some_and(|k| k.contains(cell.row, cell.column)) {
                        this.set(run, cell, Value::Empty);
                    }
                }
            }
        };
        if blocked {
            self.set(run, at, Value::Error(ErrorValue::Spill));
            clear(self, run, None);
            run.spills.insert(at, None);
            self.spills.push(SpillResult {
                anchor: at,
                old,
                new: None,
            });
            return;
        }
        for row in 0..array.rows {
            for column in 0..array.columns {
                let cell = CellAddress {
                    sheet: at.sheet,
                    row: at.row + row as u32,
                    column: at.column + column as u32,
                };
                self.set(run, cell, array.get(row, column).clone());
            }
        }
        clear(self, run, Some(extent));
        run.spills.insert(at, Some(extent));
        if old != Some(extent) {
            run.changed.insert(at);
        }
        self.late_dirty(run, extent, at);
        self.spills.push(SpillResult {
            anchor: at,
            old,
            new: Some(extent),
        });
    }

    /// The formulas that read a cell a spill now covers are calculated, or
    /// calculated again when they were: whether or not the closure of the
    /// edit reached them, and what reads them with them.
    fn late_dirty(&mut self, run: &mut Run<'_>, extent: Area, anchor: CellAddress) {
        let calc = run.calc;
        let mut queue: VecDeque<CellAddress> = VecDeque::new();
        let mut found = Vec::new();
        calc.dependents_in(extent, anchor.sheet, &mut found);
        queue.extend(found);
        let mut seen = HashSet::new();
        while let Some(cell) = queue.pop_front() {
            if cell == anchor || !seen.insert(cell) || run.pending.contains(cell) {
                continue;
            }
            run.pending.insert(cell);
            self.forced.insert(cell);
            self.order.push(cell);
            let mut next = Vec::new();
            calc.dependents(cell, &mut next);
            queue.extend(next);
        }
    }
}

/// A result array with `0` where an element is empty, as Excel stores it.
fn zeros(array: Arc<ArrayValue>) -> Arc<ArrayValue> {
    if !array.data.iter().any(|value| matches!(value, Value::Empty)) {
        return array;
    }
    let data = array
        .data
        .iter()
        .map(|value| match value {
            Value::Empty => Value::Number(0.0),
            other => other.clone(),
        })
        .collect();
    Arc::new(ArrayValue {
        rows: array.rows,
        columns: array.columns,
        data,
    })
}

fn as_array(value: Value) -> Arc<ArrayValue> {
    match value {
        Value::Array(array) => array,
        single => Arc::new(ArrayValue {
            rows: 1,
            columns: 1,
            data: vec![single],
        }),
    }
}

/// The value a formula's result is: a reference is read, an empty result
/// is 0.
fn result_value(eval: &mut Eval<'_, '_>, operand: Operand) -> Result<Value, Abort> {
    let value = eval.scalar_of(operand)?;
    Ok(match value {
        Value::Empty => Value::Number(0.0),
        value => value,
    })
}
