//! Conditional formats: the rules that give a cell a `dxf` (cell value, text,
//! blanks, errors, duplicates, top and bottom, average, and the cells a
//! formula rule marks, which the facade calculated), colour scales, data bars
//! and icon sets. The rules are evaluated once for a sheet by [`evaluate`];
//! the style overlay hands the cells their formats and the source draws the
//! bars and icons. The layout has no formula evaluator.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use oxoffice_layout::{Color, PathElement, PositionedElement, Rect};
use oxoffice_xlsx_oxml::conditional::{
    BarAxis, CfKind, CfRule, CfValue, Cfvo, ColorScale, DataBar, Dxf, FormulaRule, IconSet, Operand,
};
use oxoffice_xlsx_oxml::resolved_style::{Color as StyleColor, ColorSource, Fill, ResolvedStyle};
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::geometry::SheetGeometry;
use crate::icons;
use crate::ink::color_of;
use crate::input::{CellInput, SheetInput, ValueKind};
use crate::items::{ItemSource, Services, SheetItem, StyleOverlay};
use crate::view::SheetView;

/// A bar to draw in a cell.
#[derive(Clone, Debug)]
pub(crate) struct Bar {
    pub row: u32,
    pub column: u32,
    pub rule: DataBar,
    /// The value as a fraction of the bar's range: the position of the
    /// cell's value, and of the axis, from 0 to 1 over the range.
    pub value: f64,
    pub axis: f64,
    /// The number of cells of the rule's range that hold a negative.
    pub negatives: bool,
    /// The first and last row of the range: the axis runs along them.
    pub rows: (u32, u32),
}

/// An icon to draw in a cell: which set and which of its icons.
#[derive(Clone, Debug)]
pub(crate) struct Icon {
    pub row: u32,
    pub column: u32,
    pub set: String,
    pub index: usize,
    pub count: usize,
}

/// What the rules of a sheet do to its cells.
#[derive(Default)]
pub(crate) struct Evaluated {
    pub dxfs: HashMap<(u32, u32), Dxf>,
    pub bars: Vec<Bar>,
    pub icons: Vec<Icon>,
    /// What was left out, as diagnostics.
    pub notes: Vec<String>,
}

type Shared = Rc<RefCell<Evaluated>>;

/// The value a rule reads of a cell.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Number(f64),
    Text(String),
    Bool,
    Error,
    Blank,
}

fn value_of(cell: Option<&CellInput>) -> Value {
    match cell {
        None => Value::Blank,
        Some(cell) => match (cell.kind, cell.number) {
            (ValueKind::Number, Some(number)) => Value::Number(number),
            (ValueKind::Boolean, _) => Value::Bool,
            (ValueKind::Error, _) => Value::Error,
            (ValueKind::Empty, _) => Value::Blank,
            (_, _) if cell.text.is_empty() => Value::Blank,
            _ => Value::Text(cell.text.clone()),
        },
    }
}

fn compare(value: &Value, operator: &str, operands: &[Operand]) -> bool {
    let order = |operand: &Operand| -> Option<std::cmp::Ordering> {
        match (value, operand) {
            (Value::Number(a), Operand::Number(b)) => a.partial_cmp(b),
            (Value::Text(a), Operand::Text(b)) => Some(a.to_lowercase().cmp(&b.to_lowercase())),
            // An empty cell is 0 for a number and "" for a text.
            (Value::Blank, Operand::Number(b)) => 0.0f64.partial_cmp(b),
            (Value::Blank, Operand::Text(b)) => Some("".cmp(b.to_lowercase().as_str())),
            // Text is above numbers.
            (Value::Text(_), Operand::Number(_)) => Some(std::cmp::Ordering::Greater),
            (Value::Number(_), Operand::Text(_)) => Some(std::cmp::Ordering::Less),
            _ => None,
        }
    };
    use std::cmp::Ordering::{Equal, Greater, Less};
    let first = operands.first().and_then(order);
    match operator {
        "equal" => first == Some(Equal),
        "notEqual" => first.is_some_and(|o| o != Equal),
        "greaterThan" => first == Some(Greater),
        "lessThan" => first == Some(Less),
        "greaterThanOrEqual" => matches!(first, Some(Greater | Equal)),
        "lessThanOrEqual" => matches!(first, Some(Less | Equal)),
        "between" | "notBetween" => {
            let (low, high) = (
                operands.first().and_then(order),
                operands.get(1).and_then(order),
            );
            let inside = matches!(low, Some(Greater | Equal)) && matches!(high, Some(Less | Equal));
            if low.is_none() || high.is_none() {
                false
            } else {
                inside == (operator == "between")
            }
        }
        _ => false,
    }
}

/// The value a `cfvo` names among the sorted numbers of a range.
fn resolve(cfvo: &Cfvo, sorted: &[f64]) -> Option<f64> {
    let (low, high) = (*sorted.first()?, *sorted.last()?);
    Some(match &cfvo.value {
        CfValue::Min => low,
        CfValue::Max => high,
        CfValue::Number(number) => *number,
        CfValue::Percent(percent) => low + (high - low) * percent / 100.0,
        CfValue::Percentile(percent) => {
            let position = (sorted.len() - 1) as f64 * percent / 100.0;
            let (below, above) = (position.floor() as usize, position.ceil() as usize);
            sorted[below] + (sorted[above] - sorted[below]) * (position - position.floor())
        }
        CfValue::Formula(_) | CfValue::PercentFormula(_) | CfValue::PercentileFormula(_) => {
            return None;
        }
    })
}

fn solid(color: &StyleColor) -> Fill {
    Fill::Pattern {
        pattern: "solid".to_owned(),
        foreground: Some(color.clone()),
        background: None,
    }
}

fn mix(a: &StyleColor, b: &StyleColor, t: f64) -> StyleColor {
    let parse = |color: &StyleColor| -> [f64; 3] {
        let hex = color.rgb.as_deref().unwrap_or("000000");
        let channel = |at: usize| f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap_or(0));
        [channel(0), channel(2), channel(4)]
    };
    let (x, y) = (parse(a), parse(b));
    let at = |i: usize| (x[i] + (y[i] - x[i]) * t).round() as u8;
    StyleColor {
        rgb: Some(format!("{:02X}{:02X}{:02X}", at(0), at(1), at(2))),
        source: ColorSource::Rgb,
        tint: 0.0,
    }
}

/// The cells a rule looks at: the cells of its ranges the sheet holds and, for
/// a rule that reads empty cells, the empty ones inside `bounds`.
fn cells_of<'a>(
    input: &'a SheetInput,
    ranges: &[CellRange],
    bounds: &[CellRange],
    with_blanks: bool,
) -> Vec<(u32, u32, Option<&'a CellInput>)> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for range in ranges {
        let first = input
            .cells
            .partition_point(|cell| cell.row < range.first.row);
        for cell in input.cells[first..]
            .iter()
            .take_while(|cell| cell.row <= range.last.row)
        {
            if range.contains(CellRef::new(cell.row, cell.column))
                && seen.insert((cell.row, cell.column))
            {
                out.push((cell.row, cell.column, Some(cell)));
            }
        }
        if with_blanks {
            for bound in bounds {
                let rows =
                    range.first.row.max(bound.first.row)..=range.last.row.min(bound.last.row);
                let columns = range.first.column.max(bound.first.column)
                    ..=range.last.column.min(bound.last.column);
                for row in rows {
                    for column in columns.clone() {
                        if seen.insert((row, column)) {
                            out.push((row, column, None));
                        }
                    }
                }
            }
        }
    }
    out
}

fn numbers(cells: &[(u32, u32, Option<&CellInput>)]) -> Vec<f64> {
    let mut numbers: Vec<f64> = cells
        .iter()
        .filter_map(|(_, _, cell)| match value_of(*cell) {
            Value::Number(number) => Some(number),
            _ => None,
        })
        .collect();
    numbers.sort_by(f64::total_cmp);
    numbers
}

/// Evaluates every rule of a sheet against its cells.
pub(crate) fn evaluate(input: &SheetInput, bounds: &[CellRange]) -> Evaluated {
    let mut out = Evaluated::default();
    let mut rules: Vec<(&[CellRange], &CfRule)> = input
        .conditional_formats
        .iter()
        .flat_map(|format| {
            format
                .rules
                .iter()
                .map(|rule| (format.ranges.as_slice(), rule))
        })
        .collect();
    rules.sort_by_key(|(_, rule)| rule.priority);
    let mut stopped: BTreeSet<(u32, u32)> = BTreeSet::new();
    for (ranges, rule) in rules {
        let with_blanks = matches!(rule.kind, CfKind::Blanks(_) | CfKind::CellIs { .. });
        let cells = cells_of(input, ranges, bounds, with_blanks);
        let mut matched: Vec<(u32, u32)> = Vec::new();
        match &rule.kind {
            CfKind::CellIs { operator, operands } => {
                for (row, column, cell) in &cells {
                    let value = value_of(*cell);
                    if compare(&value, operator, operands) {
                        matched.push((*row, *column));
                    }
                }
            }
            CfKind::Text { operator, text } => {
                let needle = text.to_lowercase();
                for (row, column, cell) in &cells {
                    let Some(cell) = cell else { continue };
                    let hay = cell.text.to_lowercase();
                    let hit = match operator.as_str() {
                        "containsText" => hay.contains(&needle),
                        "notContainsText" => !hay.contains(&needle),
                        "beginsWith" => hay.starts_with(&needle),
                        _ => hay.ends_with(&needle),
                    };
                    if hit && cell.kind != ValueKind::Empty {
                        matched.push((*row, *column));
                    }
                }
            }
            CfKind::Blanks(want) => {
                for (row, column, cell) in &cells {
                    if (value_of(*cell) == Value::Blank) == *want {
                        matched.push((*row, *column));
                    }
                }
            }
            CfKind::Errors(want) => {
                for (row, column, cell) in &cells {
                    if (value_of(*cell) == Value::Error) == *want {
                        matched.push((*row, *column));
                    }
                }
            }
            CfKind::Duplicates(want) => {
                let key = |cell: Option<&CellInput>| match value_of(cell) {
                    Value::Number(number) => Some(format!("n{number}")),
                    Value::Text(text) => Some(format!("t{}", text.to_lowercase())),
                    _ => None,
                };
                let mut counts: HashMap<String, usize> = HashMap::new();
                for (_, _, cell) in &cells {
                    if let Some(key) = key(*cell) {
                        *counts.entry(key).or_default() += 1;
                    }
                }
                for (row, column, cell) in &cells {
                    if let Some(key) = key(*cell)
                        && (counts[&key] > 1) == *want
                    {
                        matched.push((*row, *column));
                    }
                }
            }
            CfKind::Top {
                rank,
                bottom,
                percent,
            } => {
                let sorted = numbers(&cells);
                let count = if *percent {
                    ((sorted.len() as f64 * f64::from(*rank) / 100.0).floor() as usize).max(1)
                } else {
                    *rank as usize
                }
                .min(sorted.len());
                if count > 0 {
                    let threshold = if *bottom {
                        sorted[count - 1]
                    } else {
                        sorted[sorted.len() - count]
                    };
                    for (row, column, cell) in &cells {
                        if let Value::Number(number) = value_of(*cell)
                            && (if *bottom {
                                number <= threshold
                            } else {
                                number >= threshold
                            })
                        {
                            matched.push((*row, *column));
                        }
                    }
                }
            }
            CfKind::Average {
                above,
                equal,
                std_dev,
            } => {
                let sorted = numbers(&cells);
                if !sorted.is_empty() {
                    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
                    let deviation = if sorted.len() > 1 {
                        (sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
                            / (sorted.len() - 1) as f64)
                            .sqrt()
                    } else {
                        0.0
                    };
                    let shift = f64::from(*std_dev) * deviation;
                    for (row, column, cell) in &cells {
                        if let Value::Number(number) = value_of(*cell) {
                            let hit = if *above {
                                let limit = mean + shift;
                                number > limit || (*equal && number == limit)
                            } else {
                                let limit = mean - shift;
                                number < limit || (*equal && number == limit)
                            };
                            if hit {
                                matched.push((*row, *column));
                            }
                        }
                    }
                }
            }
            CfKind::ColorScale(scale) => colour_scale(scale, &cells, &stopped, &mut out),
            CfKind::DataBar(bar) => data_bar(bar.as_ref(), &cells, ranges, &mut out),
            CfKind::IconSet(set) => icon_set(set, &cells, &mut out),
            // Calculated by the facade, which has the evaluator.
            CfKind::Matched(cells) => {
                matched.extend(cells.iter().copied().filter(|(row, column)| {
                    ranges
                        .iter()
                        .any(|range| range.contains(CellRef::new(*row, *column)))
                }))
            }
            CfKind::Formula(FormulaRule { kind, .. }) | CfKind::NeedsFormulas(kind) => {
                let at = ranges
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" ");
                out.notes.push(format!(
                    "the conditional format of {at} ({kind}) is not applied"
                ));
            }
        }
        if let Some(dxf) = &rule.dxf {
            for at in matched {
                if stopped.contains(&at) {
                    continue;
                }
                let slot = out.dxfs.entry(at).or_default();
                *slot = std::mem::take(slot).or(dxf);
                if rule.stop_if_true {
                    stopped.insert(at);
                }
            }
        }
    }
    out
}

fn colour_scale(
    scale: &ColorScale,
    cells: &[(u32, u32, Option<&CellInput>)],
    stopped: &BTreeSet<(u32, u32)>,
    out: &mut Evaluated,
) {
    let sorted = numbers(cells);
    let stops: Option<Vec<f64>> = scale
        .values
        .iter()
        .map(|cfvo| resolve(cfvo, &sorted))
        .collect();
    let Some(stops) = stops else { return };
    for (row, column, cell) in cells {
        let Value::Number(number) = value_of(*cell) else {
            continue;
        };
        if stopped.contains(&(*row, *column)) {
            continue;
        }
        let colour = if number <= stops[0] {
            scale.colors[0].clone()
        } else if number >= stops[stops.len() - 1] {
            scale.colors[stops.len() - 1].clone()
        } else {
            let segment = stops.iter().rposition(|stop| *stop <= number).unwrap_or(0);
            let (low, high) = (stops[segment], stops[segment + 1]);
            let t = if high > low {
                (number - low) / (high - low)
            } else {
                0.0
            };
            mix(&scale.colors[segment], &scale.colors[segment + 1], t)
        };
        let dxf = Dxf {
            fill: Some(solid(&colour)),
            ..Dxf::default()
        };
        let slot = out.dxfs.entry((*row, *column)).or_default();
        *slot = std::mem::take(slot).or(&dxf);
    }
}

fn data_bar(
    bar: &DataBar,
    cells: &[(u32, u32, Option<&CellInput>)],
    ranges: &[CellRange],
    out: &mut Evaluated,
) {
    let sorted = numbers(cells);
    let (Some(low), Some(high)) = (resolve(&bar.min, &sorted), resolve(&bar.max, &sorted)) else {
        return;
    };
    let high = high.max(low);
    let negatives = sorted.first().is_some_and(|v| *v < 0.0);
    let rows = (
        ranges.iter().map(|r| r.first.row).min().unwrap_or(0),
        ranges.iter().map(|r| r.last.row).max().unwrap_or(0),
    );
    let span = (high - low).max(f64::MIN_POSITIVE);
    // Where zero sits over the range, from 0 (low) to 1 (high).
    let axis = if bar.axis == BarAxis::None || !negatives {
        0.0
    } else {
        (0.0 - low) / span
    };
    for (row, column, cell) in cells {
        let Value::Number(number) = value_of(*cell) else {
            continue;
        };
        out.bars.push(Bar {
            row: *row,
            column: *column,
            rule: bar.clone(),
            value: ((number.clamp(low, high)) - low) / span,
            axis,
            negatives,
            rows,
        });
        if !bar.show_value {
            hide_value(out, *row, *column);
        }
    }
}

fn hide_value(out: &mut Evaluated, row: u32, column: u32) {
    let dxf = Dxf {
        number_format: Some(";;;".to_owned()),
        ..Dxf::default()
    };
    let slot = out.dxfs.entry((row, column)).or_default();
    *slot = std::mem::take(slot).or(&dxf);
}

fn icon_set(set: &IconSet, cells: &[(u32, u32, Option<&CellInput>)], out: &mut Evaluated) {
    let sorted = numbers(cells);
    let count = set.values.len();
    let thresholds: Option<Vec<f64>> = set
        .values
        .iter()
        .map(|cfvo| resolve(cfvo, &sorted))
        .collect();
    let Some(thresholds) = thresholds else { return };
    for (row, column, cell) in cells {
        let Value::Number(number) = value_of(*cell) else {
            continue;
        };
        let mut index = 0;
        for (at, threshold) in thresholds.iter().enumerate().skip(1) {
            let gte = set.values[at].gte;
            if number > *threshold || (gte && number == *threshold) {
                index = at;
            }
        }
        if set.reverse {
            index = count - 1 - index;
        }
        out.icons.push(Icon {
            row: *row,
            column: *column,
            set: set.name.clone(),
            index,
            count,
        });
        if !set.show_value {
            hide_value(out, *row, *column);
        }
    }
}

/// Gives each cell the formats the rules of its sheet say.
pub struct CondFormats {
    shared: Shared,
}

/// The bars and icons of a sheet.
pub struct CondSource {
    shared: Shared,
    table_notes: crate::table_style::Notes,
}

/// The two parts of the conditional formats, sharing one evaluation.
pub fn conditional_formats() -> (crate::table_style::TableStyles, CondFormats, CondSource) {
    let shared: Shared = Rc::new(RefCell::new(Evaluated::default()));
    let notes: crate::table_style::Notes = Rc::new(RefCell::new(Vec::new()));
    (
        crate::table_style::TableStyles::new(notes.clone()),
        CondFormats {
            shared: shared.clone(),
        },
        CondSource {
            shared,
            table_notes: notes,
        },
    )
}

impl StyleOverlay for CondFormats {
    fn begin_sheet(&mut self, input: &SheetInput, _geometry: &SheetGeometry) {
        let bounds = crate::printed_ranges(input);
        *self.shared.borrow_mut() = if input.conditional_formats.is_empty() {
            Evaluated::default()
        } else {
            evaluate(input, &bounds)
        };
    }

    fn apply(&self, row: u32, column: u32, base: Option<&ResolvedStyle>) -> Option<ResolvedStyle> {
        let shared = self.shared.borrow();
        let dxf = shared.dxfs.get(&(row, column))?;
        Some(dxf.apply(&base.cloned().unwrap_or_default()))
    }
}

impl CondSource {
    fn cell_box(sheet: &SheetView<'_>, row: u32, column: u32) -> Rect {
        let g = sheet.geometry;
        Rect {
            x: g.x(column),
            y: g.y(row),
            width: g.column_width(column),
            height: g.row_height(row),
        }
    }
}

impl ItemSource for CondSource {
    fn begin_sheet(&mut self, _sheet: &SheetView<'_>, services: &mut Services<'_, '_>) {
        for note in &self.shared.borrow().notes {
            services.diagnostics.push(note.clone());
        }
        for note in self.table_notes.borrow_mut().drain(..) {
            services.diagnostics.push(note);
        }
    }

    fn items(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        let shared = self.shared.borrow();
        let single = |row: u32, column: u32| {
            CellRange::new(CellRef::new(row, column), CellRef::new(row, column))
        };
        let mut axes: BTreeSet<(u32, u32, u32)> = BTreeSet::new();
        for bar in &shared.bars {
            if !cells.contains(CellRef::new(bar.row, bar.column)) {
                continue;
            }
            let cell = Self::cell_box(sheet, bar.row, bar.column);
            if cell.width <= 0.0 || cell.height <= 0.0 {
                continue;
            }
            let range = single(bar.row, bar.column);
            draw_bar(bar, cell, range, sheet.input.right_to_left, out);
            if bar.negatives && bar.rule.axis != BarAxis::None {
                axes.insert((bar.column, bar.rows.0, bar.rows.1));
            }
        }
        for (column, first, last) in axes {
            let top = sheet.geometry.y(first.max(cells.first.row));
            let bottom = sheet.geometry.y(last.min(cells.last.row) + 1);
            let sample = shared
                .bars
                .iter()
                .find(|bar| bar.column == column && bar.negatives);
            let Some(sample) = sample else { continue };
            let cell = Self::cell_box(sheet, first, column);
            let axis_x = axis_position(sample, cell).floor();
            let color = color_of(sample.rule.axis_color.as_ref()).unwrap_or(Color::BLACK);
            // A dashed line of 3 points on and 1 off, on a phase of the page.
            let mut y = (top / 4.0).floor() * 4.0 - 2.0;
            while y < bottom {
                let (from, to) = (y.max(top), (y + 3.0).min(bottom));
                if to > from {
                    out.push(SheetItem {
                        bounds: Rect {
                            x: axis_x,
                            y: from,
                            width: 1.0,
                            height: to - from,
                        },
                        cells: CellRange::new(
                            CellRef::new(first.max(cells.first.row), column),
                            CellRef::new(last.min(cells.last.row), column),
                        ),
                        element: PositionedElement::FilledRect {
                            rect: Rect {
                                x: axis_x,
                                y: from,
                                width: 1.0,
                                height: to - from,
                            },
                            color,
                        },
                    });
                }
                y += 4.0;
            }
        }
        for icon in &shared.icons {
            if !cells.contains(CellRef::new(icon.row, icon.column)) {
                continue;
            }
            let cell = Self::cell_box(sheet, icon.row, icon.column);
            if cell.width < 14.0 || cell.height <= 0.0 {
                continue;
            }
            // An icon stands at the cell's left, where the number does not
            // (it is right aligned): on a mirrored sheet, which is reflected
            // whole, that is the cell's right end.
            let at = Rect {
                x: if sheet.input.right_to_left {
                    cell.x + cell.width - 13.0
                } else {
                    cell.x + 1.0
                },
                y: cell.y + cell.height - 13.0,
                width: 12.0,
                height: 12.0,
            };
            let range = single(icon.row, icon.column);
            for shape in icons::shapes(&icon.set, icon.index, icon.count, at) {
                out.push(SheetItem {
                    bounds: at,
                    cells: range,
                    element: PositionedElement::Path(PathElement {
                        path: shape.path,
                        fill: shape.fill.map(oxoffice_layout::Paint::Solid),
                        stroke: shape.stroke.map(|color| {
                            oxoffice_layout::Stroke::new(oxoffice_layout::Paint::Solid(color), 1.0)
                        }),
                    }),
                });
            }
        }
        let _ = services;
    }
}

/// Where a data bar's axis lies in its cell (`x` of the dash).
fn axis_position(bar: &Bar, cell: Rect) -> f64 {
    let (left, right) = (cell.x + 2.0, cell.x + cell.width - 2.0);
    match bar.rule.axis {
        BarAxis::Middle => cell.x + cell.width / 2.0,
        _ => left + (right - left) * bar.axis,
    }
}

/// `mirrored`: the sheet is set right to left, so its layout is mirrored whole
/// at the end: a bar that starts from the right (what `context` gives there,
/// and `rightToLeft`) is drawn as a left to right one.
fn draw_bar(bar: &Bar, cell: Rect, range: CellRange, mirrored: bool, out: &mut Vec<SheetItem>) {
    let rule = &bar.rule;
    let from_right = rule.right_to_left && !mirrored;
    let (left, right) = (cell.x + 2.0, cell.x + cell.width - 2.0);
    let (top, height) = (cell.y + 2.0, cell.height - 4.0);
    if height <= 0.0 || right <= left {
        return;
    }
    let fill_of = |color: &StyleColor| color_of(Some(color));
    let (x0, x1, negative) = if bar.negatives && rule.axis != BarAxis::None {
        // Both sides of an axis, the same length for the same magnitude.
        let axis = match rule.axis {
            BarAxis::Middle => cell.x + cell.width / 2.0,
            _ => left + (right - left) * bar.axis,
        };
        let value_at = bar.value; // 0..1 over low..high
        let zero = bar.axis;
        let (neg_room, pos_room) = (axis - 0.5 - left, right - (axis + 0.5));
        let scale = if rule.axis == BarAxis::Middle {
            // The same scale on both sides: the larger magnitude fills its side.
            let low_mag = zero;
            let high_mag = 1.0 - zero;
            let largest = low_mag.max(high_mag).max(f64::MIN_POSITIVE);
            (neg_room.min(pos_room), largest)
        } else {
            (1.0, 1.0)
        };
        if value_at >= zero {
            let length = if rule.axis == BarAxis::Middle {
                (value_at - zero) / scale.1 * scale.0
            } else {
                (value_at - zero) * (right - left)
            };
            (axis + 0.5, axis + 0.5 + length, false)
        } else {
            let length = if rule.axis == BarAxis::Middle {
                (zero - value_at) / scale.1 * scale.0
            } else {
                (zero - value_at) * (right - left)
            };
            (axis - 0.5 - length, axis - 0.5, true)
        }
    } else {
        let min = rule.min_length / 100.0;
        let max = rule.max_length / 100.0;
        let length = (right - left) * (min + (max - min) * bar.value);
        // Excel's bars end on a whole point.
        if from_right {
            ((right - length).floor(), right, false)
        } else {
            (left, (left + length).ceil(), false)
        }
    };
    if x1 - x0 < 0.5 {
        return;
    }
    let (fill, border) = if negative {
        (
            rule.negative_fill.as_ref().unwrap_or(&rule.color),
            rule.negative_border.as_ref().or(rule.border.as_ref()),
        )
    } else {
        (&rule.color, rule.border.as_ref())
    };
    let Some(fill) = fill_of(fill) else { return };
    let rect = Rect {
        x: x0,
        y: top,
        width: x1 - x0,
        height,
    };
    let push = |rect: Rect, element: PositionedElement, out: &mut Vec<SheetItem>| {
        out.push(SheetItem {
            bounds: rect,
            cells: range,
            element,
        });
    };
    if rule.gradient {
        let end = Color {
            a: 1.0,
            ..mix_color(fill, 0.75)
        };
        let paint = oxoffice_layout::Paint::Linear {
            start: oxoffice_layout::Point { x: x0, y: top },
            end: oxoffice_layout::Point { x: x1, y: top },
            stops: vec![
                oxoffice_layout::GradientStop {
                    offset: 0.0,
                    color: fill,
                },
                oxoffice_layout::GradientStop {
                    offset: 1.0,
                    color: end,
                },
            ],
            extend: (true, true),
        };
        push(
            rect,
            PositionedElement::Path(PathElement {
                path: oxoffice_layout::path::Path::rect(rect),
                fill: Some(paint),
                stroke: None,
            }),
            out,
        );
    } else {
        push(
            rect,
            PositionedElement::FilledRect { rect, color: fill },
            out,
        );
    }
    if let Some(border) = border.and_then(fill_of) {
        let sides = [
            Rect {
                x: x0,
                y: top,
                width: x1 - x0,
                height: 1.0,
            },
            Rect {
                x: x0,
                y: top + height - 1.0,
                width: x1 - x0,
                height: 1.0,
            },
            Rect {
                x: x0,
                y: top + 1.0,
                width: 1.0,
                height: height - 2.0,
            },
            Rect {
                x: x1 - 1.0,
                y: top + 1.0,
                width: 1.0,
                height: height - 2.0,
            },
        ];
        for side in sides {
            push(
                side,
                PositionedElement::FilledRect {
                    rect: side,
                    color: border,
                },
                out,
            );
        }
    }
}

fn mix_color(color: Color, toward_white: f64) -> Color {
    Color {
        r: color.r + (1.0 - color.r) * toward_white,
        g: color.g + (1.0 - color.g) * toward_white,
        b: color.b + (1.0 - color.b) * toward_white,
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxoffice_xlsx_oxml::conditional::ConditionalFormat;
    use std::sync::Arc;

    fn number(row: u32, value: f64) -> CellInput {
        CellInput {
            row,
            column: 0,
            text: value.to_string(),
            kind: ValueKind::Number,
            number: Some(value),
            style: Arc::new(ResolvedStyle::default()),
            ..CellInput::default()
        }
    }

    fn text(row: u32, value: &str) -> CellInput {
        CellInput {
            row,
            column: 0,
            text: value.to_owned(),
            kind: ValueKind::Text,
            style: Arc::new(ResolvedStyle::default()),
            ..CellInput::default()
        }
    }

    fn bold() -> Dxf {
        Dxf {
            bold: Some(true),
            ..Dxf::default()
        }
    }

    fn rule(kind: CfKind, priority: i64) -> CfRule {
        CfRule {
            kind,
            priority,
            stop_if_true: false,
            dxf: Some(bold()),
        }
    }

    /// The rows a rule marks in a column of cells.
    fn marked(cells: Vec<CellInput>, kind: CfKind) -> Vec<u32> {
        let input = SheetInput {
            cells,
            conditional_formats: vec![ConditionalFormat {
                ranges: vec![CellRange::parse("A1:A8").unwrap()],
                rules: vec![rule(kind, 1)],
            }],
            ..SheetInput::default()
        };
        let bounds = [CellRange::parse("A1:A8").unwrap()];
        let mut rows: Vec<u32> = evaluate(&input, &bounds)
            .dxfs
            .keys()
            .map(|(row, _)| *row)
            .collect();
        rows.sort_unstable();
        rows
    }

    #[test]
    fn each_kind_of_rule_marks_the_cells_excel_marks() {
        let values = |list: &[f64]| -> Vec<CellInput> {
            list.iter()
                .enumerate()
                .map(|(row, value)| number(row as u32, *value))
                .collect()
        };
        let cell_is = |operator: &str, operands: &[f64]| CfKind::CellIs {
            operator: operator.to_owned(),
            operands: operands.iter().map(|n| Operand::Number(*n)).collect(),
        };
        let words = || {
            vec![
                text(0, "Alpha"),
                text(1, "beta"),
                text(2, "alphabet"),
                text(3, "ALPHA"),
            ]
        };
        for (name, cells, kind, expected) in [
            (
                "greater than",
                values(&[5.0, 25.0, 20.0, 30.0]),
                cell_is("greaterThan", &[20.0]),
                vec![1, 3],
            ),
            (
                "cells a formula rule matched, calculated by the facade",
                Vec::new(),
                CfKind::Matched(vec![(0, 0), (4, 0)]),
                vec![0, 4],
            ),
            (
                "between, ends included",
                values(&[5.0, 10.0, 15.0, 20.0]),
                cell_is("between", &[10.0, 15.0]),
                vec![1, 2],
            ),
            (
                "begins with, any case",
                words(),
                CfKind::Text {
                    operator: "beginsWith".to_owned(),
                    text: "al".to_owned(),
                },
                vec![0, 2, 3],
            ),
            (
                "duplicates, any case",
                words(),
                CfKind::Duplicates(true),
                vec![0, 3],
            ),
            (
                "unique numbers",
                values(&[1.0, 2.0, 2.0, 3.0]),
                CfKind::Duplicates(false),
                vec![0, 3],
            ),
            (
                "top 2 keeps the ties",
                values(&[1.0, 9.0, 9.0, 5.0, 7.0]),
                CfKind::Top {
                    rank: 2,
                    bottom: false,
                    percent: false,
                },
                vec![1, 2],
            ),
            (
                "bottom 25 percent",
                values(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]),
                CfKind::Top {
                    rank: 25,
                    bottom: true,
                    percent: true,
                },
                vec![0, 1],
            ),
            (
                "above average",
                values(&[1.0, 2.0, 3.0, 10.0]),
                CfKind::Average {
                    above: true,
                    equal: false,
                    std_dev: 0,
                },
                vec![3],
            ),
            (
                "less than 5: an empty cell is 0",
                values(&[5.0, 1.0]),
                cell_is("lessThan", &[5.0]),
                (1..8).collect(),
            ),
            (
                "greater than a number: a text is above it",
                vec![number(0, 5.0), text(1, "x")],
                cell_is("greaterThan", &[100.0]),
                vec![1],
            ),
            (
                "not containing, any case",
                words(),
                CfKind::Text {
                    operator: "notContainsText".to_owned(),
                    text: "ALPHA".to_owned(),
                },
                vec![1],
            ),
            (
                "bottom 2 takes the second lowest as its limit",
                values(&[1.0, 9.0, 8.0, 5.0, 7.0]),
                CfKind::Top {
                    rank: 2,
                    bottom: true,
                    percent: false,
                },
                vec![0, 3],
            ),
            (
                "top 2 takes the second highest as its limit",
                values(&[1.0, 9.0, 8.0, 5.0, 7.0]),
                CfKind::Top {
                    rank: 2,
                    bottom: false,
                    percent: false,
                },
                vec![1, 2],
            ),
            (
                "above or equal to the average",
                values(&[1.0, 2.0, 3.0, 2.0]),
                CfKind::Average {
                    above: true,
                    equal: true,
                    std_dev: 0,
                },
                vec![1, 2, 3],
            ),
            (
                "below the average, not equal",
                values(&[1.0, 2.0, 3.0, 2.0]),
                CfKind::Average {
                    above: false,
                    equal: false,
                    std_dev: 0,
                },
                vec![0],
            ),
            (
                "above the average by a standard deviation",
                values(&[0.0, 10.0, 20.0, 30.0, 40.0]),
                CfKind::Average {
                    above: true,
                    equal: false,
                    std_dev: 1,
                },
                vec![4],
            ),
            (
                "above the average without a deviation",
                values(&[0.0, 10.0, 20.0, 30.0, 40.0]),
                CfKind::Average {
                    above: true,
                    equal: false,
                    std_dev: 0,
                },
                vec![3, 4],
            ),
            (
                "blanks inside the range",
                vec![number(0, 1.0), number(2, 3.0)],
                CfKind::Blanks(true),
                (3..8).chain([1]).collect::<Vec<_>>(),
            ),
        ] {
            let mut got = marked(cells, kind);
            got.sort_unstable();
            let mut want = expected;
            want.sort_unstable();
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn the_lowest_priority_number_wins_a_property_and_stop_if_true_ends_the_rules() {
        let red = StyleColor {
            rgb: Some("FF0000".to_owned()),
            source: ColorSource::Rgb,
            tint: 0.0,
        };
        let blue = StyleColor {
            rgb: Some("0000FF".to_owned()),
            ..red.clone()
        };
        let greater = |n: f64| CfKind::CellIs {
            operator: "greaterThan".to_owned(),
            operands: vec![Operand::Number(n)],
        };
        let fill = |color: &StyleColor| Dxf {
            fill: Some(solid(color)),
            ..Dxf::default()
        };
        let input = |stop: bool| SheetInput {
            cells: vec![number(0, 50.0)],
            conditional_formats: vec![ConditionalFormat {
                ranges: vec![CellRange::parse("A1").unwrap()],
                rules: vec![
                    CfRule {
                        kind: greater(10.0),
                        priority: 2,
                        stop_if_true: false,
                        dxf: Some(Dxf {
                            bold: Some(true),
                            ..fill(&blue)
                        }),
                    },
                    CfRule {
                        kind: greater(30.0),
                        priority: 1,
                        stop_if_true: stop,
                        dxf: Some(fill(&red)),
                    },
                ],
            }],
            ..SheetInput::default()
        };
        let bounds = [CellRange::parse("A1").unwrap()];
        let fills = |input: &SheetInput| evaluate(input, &bounds).dxfs[&(0, 0)].clone();
        // Priority 1 (red) wins the fill, priority 2 adds the bold.
        let both = fills(&input(false));
        assert_eq!(both.fill, Some(solid(&red)));
        assert_eq!(both.bold, Some(true));
        // With stopIfTrue on priority 1 nothing after it applies.
        let only = fills(&input(true));
        assert_eq!((only.fill, only.bold), (Some(solid(&red)), None));
    }

    #[test]
    fn a_colour_scale_is_linear_between_its_values_and_an_icon_set_steps_at_its_thresholds() {
        let scale = ColorScale {
            values: vec![
                Cfvo {
                    value: CfValue::Min,
                    gte: true,
                },
                Cfvo {
                    value: CfValue::Max,
                    gte: true,
                },
            ],
            colors: ["000000", "FF0000"]
                .iter()
                .map(|hex| StyleColor {
                    rgb: Some((*hex).to_owned()),
                    source: ColorSource::Rgb,
                    tint: 0.0,
                })
                .collect(),
        };
        let cells: Vec<CellInput> = [0.0, 50.0, 100.0]
            .iter()
            .enumerate()
            .map(|(row, v)| number(row as u32, *v))
            .collect();
        let refs: Vec<(u32, u32, Option<&CellInput>)> = cells
            .iter()
            .map(|cell| (cell.row, cell.column, Some(cell)))
            .collect();
        let mut out = Evaluated::default();
        colour_scale(&scale, &refs, &BTreeSet::new(), &mut out);
        let fill_of = |row: u32| match &out.dxfs[&(row, 0)].fill {
            Some(Fill::Pattern {
                foreground: Some(color),
                ..
            }) => color.rgb.clone().unwrap(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            [fill_of(0), fill_of(1), fill_of(2)],
            ["000000", "800000", "FF0000"]
        );
        let set = IconSet {
            name: "3Arrows".to_owned(),
            values: [0.0, 33.0, 67.0]
                .iter()
                .map(|p| Cfvo {
                    value: CfValue::Percent(*p),
                    gte: true,
                })
                .collect(),
            reverse: false,
            show_value: false,
        };
        let mut out = Evaluated::default();
        icon_set(&set, &refs, &mut out);
        assert_eq!(
            out.icons.iter().map(|icon| icon.index).collect::<Vec<_>>(),
            [0, 1, 2]
        );
        // showValue="0" hides the number: its format is `;;;`.
        assert_eq!(out.dxfs[&(0, 0)].number_format.as_deref(), Some(";;;"));
    }

    fn colour(hex: &str) -> StyleColor {
        StyleColor {
            rgb: Some(hex.to_owned()),
            source: ColorSource::Rgb,
            tint: 0.0,
        }
    }

    fn rows(cells: &[f64]) -> Vec<CellInput> {
        cells
            .iter()
            .enumerate()
            .map(|(row, value)| number(row as u32, *value))
            .collect()
    }

    fn refs(cells: &[CellInput]) -> Vec<(u32, u32, Option<&CellInput>)> {
        cells
            .iter()
            .map(|cell| (cell.row, cell.column, Some(cell)))
            .collect()
    }

    fn cfvo(value: CfValue) -> Cfvo {
        Cfvo { value, gte: true }
    }

    fn fill_of(out: &Evaluated, row: u32) -> Option<String> {
        match &out.dxfs.get(&(row, 0))?.fill {
            Some(Fill::Pattern {
                foreground: Some(color),
                ..
            }) => color.rgb.clone(),
            _ => None,
        }
    }

    #[test]
    fn a_three_colour_scale_goes_through_its_percentile_and_skips_cells_a_rule_stopped() {
        let scale = ColorScale {
            values: vec![
                cfvo(CfValue::Min),
                cfvo(CfValue::Percentile(50.0)),
                cfvo(CfValue::Max),
            ],
            colors: vec![colour("000000"), colour("FF0000"), colour("FFFFFF")],
        };
        let cells = rows(&[0.0, 10.0, 20.0, 30.0]);
        let mut out = Evaluated::default();
        colour_scale(&scale, &refs(&cells), &BTreeSet::new(), &mut out);
        // The 50th percentile of 0, 10, 20, 30 is 15: 10 is two thirds of the way to red,
        // 20 a third of the way from red to white.
        assert_eq!(
            [0, 1, 2, 3].map(|row| fill_of(&out, row).unwrap()),
            ["000000", "AA0000", "FF5555", "FFFFFF"]
        );
        // A cell a stopIfTrue rule stopped keeps no colour.
        let mut out = Evaluated::default();
        colour_scale(&scale, &refs(&cells), &BTreeSet::from([(1, 0)]), &mut out);
        assert!(fill_of(&out, 1).is_none() && fill_of(&out, 2).is_some());
    }

    #[test]
    fn an_icon_set_steps_at_its_thresholds_reverses_and_a_bar_hides_its_value_and_clamps() {
        let set = |gte: bool, reverse: bool| IconSet {
            name: "3Arrows".to_owned(),
            values: vec![
                cfvo(CfValue::Percent(0.0)),
                Cfvo {
                    value: CfValue::Percent(33.0),
                    gte,
                },
                Cfvo {
                    value: CfValue::Percent(67.0),
                    gte,
                },
            ],
            reverse,
            show_value: true,
        };
        let cells = rows(&[0.0, 33.0, 67.0, 100.0]);
        let index = |gte, reverse| {
            let mut out = Evaluated::default();
            icon_set(&set(gte, reverse), &refs(&cells), &mut out);
            out.icons.iter().map(|icon| icon.index).collect::<Vec<_>>()
        };
        // A threshold is reached at its value with `gte`, passed above it without.
        assert_eq!(index(true, false), [0, 1, 2, 2]);
        assert_eq!(index(false, false), [0, 0, 1, 2]);
        assert_eq!(index(true, true), [2, 1, 0, 0]);
        // A bar: values over low..high (a value beyond is clamped), zero at the axis, and
        // the number hidden when the rule says so.
        let bar = |min: CfValue, max: CfValue| DataBar {
            min: cfvo(min),
            max: cfvo(max),
            color: colour("638EC6"),
            min_length: 0.0,
            max_length: 100.0,
            show_value: false,
            gradient: false,
            border: None,
            negative_fill: None,
            negative_border: None,
            axis: BarAxis::Middle,
            axis_color: None,
            right_to_left: false,
        };
        let cells = rows(&[-42.0, 0.0, 35.0]);
        let mut out = Evaluated::default();
        data_bar(
            &bar(CfValue::Min, CfValue::Max),
            &refs(&cells),
            &[CellRange::parse("A1:A3").unwrap()],
            &mut out,
        );
        let values: Vec<f64> = out.bars.iter().map(|bar| bar.value).collect();
        assert_eq!(values, [0.0, 42.0 / 77.0, 1.0]);
        assert!(
            out.bars
                .iter()
                .all(|bar| bar.negatives && (bar.axis - 42.0 / 77.0).abs() < 1e-9)
        );
        assert!((0..3).all(|row| out.dxfs[&(row, 0)].number_format.as_deref() == Some(";;;")));
        let cells = rows(&[-5.0, 150.0]);
        let mut out = Evaluated::default();
        data_bar(
            &bar(CfValue::Number(0.0), CfValue::Number(100.0)),
            &refs(&cells),
            &[CellRange::parse("A1:A2").unwrap()],
            &mut out,
        );
        assert_eq!(
            out.bars.iter().map(|bar| bar.value).collect::<Vec<_>>(),
            [0.0, 1.0]
        );
    }
}
