//! Conditional formats, read and written (piece 7 of #724): rules that
//! format the cells of a range when a test holds (a value compared, a
//! formula, a text, duplicates, the top ten, an average) and rules that
//! colour them by value (colour scales, data bars). The format of a rule is
//! a `dxf` of the styles part, reused when an identical one exists.

use oxoffice_numfmt::{Locale, builtin_code, is_locale_independent};
use oxoffice_xlsx_formula::{to_displayed, to_stored};
use oxoffice_xlsx_oxml::styles::StyleList;
use oxoffice_xlsx_oxml::worksheet::{SheetIndex, children_named, replace_children};
use oxoffice_xlsx_oxml::{Element, Node, qualified, xstring};

use crate::areas::Areas;
use crate::format::{BORDER_ORDER, FONT_ORDER, StylePatch, argb, key, place_child};
use crate::validation::Operator;
use crate::{Error, Result, Workbook, WorksheetMut};

/// How a text rule matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextMatch {
    Contains,
    NotContains,
    BeginsWith,
    EndsWith,
}

impl TextMatch {
    pub fn as_str(self) -> &'static str {
        match self {
            TextMatch::Contains => "containsText",
            TextMatch::NotContains => "notContainsText",
            TextMatch::BeginsWith => "beginsWith",
            TextMatch::EndsWith => "endsWith",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "containsText" | "contains" => TextMatch::Contains,
            "notContainsText" | "notContains" => TextMatch::NotContains,
            "beginsWith" => TextMatch::BeginsWith,
            "endsWith" => TextMatch::EndsWith,
            _ => return None,
        })
    }
}

/// The test of a conditional format.
///
/// Values and formulas are written as in a cell, with or without the `=`:
/// `0`, `"abc"`, `$B$1`, `TODAY()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The cell's value against one or two values.
    CellIs {
        operator: Operator,
        value1: String,
        value2: Option<String>,
    },
    /// A formula, relative to the top-left cell of the range, that is true
    /// where the format applies. For a range of several areas that cell is
    /// the top-left of all of them together (the smallest row, the smallest
    /// column), as Excel reads it; the text rules are written for it too.
    Expression {
        formula: String,
    },
    /// The cell's text.
    Text {
        matching: TextMatch,
        text: String,
    },
    Duplicates,
    Unique,
    /// The `rank` highest values (`percent`: the highest percent of them),
    /// or the lowest with `bottom`.
    Top {
        rank: u32,
        percent: bool,
        bottom: bool,
    },
    /// Above the average, or below with `below`; `equal` takes the average
    /// in.
    Average {
        below: bool,
        equal: bool,
    },
    /// A gradient of two or three colours (`RRGGBB`), lowest value first,
    /// anchored on `thresholds`: one per colour, all of the kind
    /// `threshold_type` (`num`, `percent`, `percentile` or `formula`), the
    /// first possibly `min` and the last `max` (the lowest and highest
    /// value). Empty for Excel's default anchors (`min`, the 50th
    /// percentile for three colours, `max`), with the default type
    /// `percent`.
    ColorScale {
        colors: Vec<String>,
        threshold_type: String,
        thresholds: Vec<String>,
    },
    /// A bar of this colour (`RRGGBB`) in the cell, from the first of the
    /// two `thresholds` to the second, as for a colour scale; empty for
    /// `min` to `max`.
    DataBar {
        color: String,
        threshold_type: String,
        thresholds: Vec<String>,
    },
    /// An icon in the cell by value: `icons` is one of the sets of
    /// ECMA-376 (`3Arrows`, `3TrafficLights1`, `4Rating`, `5Quarters`...),
    /// `thresholds` the values from which the second icon, the third...
    /// show (one fewer than the icons; empty for the even percents Excel
    /// starts with), all of the kind `threshold_type` (`percent`, `num`,
    /// `percentile` or `formula`). `reverse` swaps the order of the icons;
    /// `show_value` false shows the icon alone.
    IconSet {
        icons: String,
        threshold_type: String,
        thresholds: Vec<String>,
        reverse: bool,
        show_value: bool,
    },
    /// A rule of a kind this library does not write (dates dates
    /// occurring, errors, blanks...): read, and kept by every edit.
    Other {
        kind: String,
    },
}

/// A conditional format: the cells it covers, its rule and its format.
#[derive(Clone, Debug, PartialEq)]
pub struct ConditionalFormat {
    /// The cells, as the file writes them (`B2:B10`, `B2:B4 B8:B10`).
    pub range: String,
    /// The order rules apply in: lower first, unique in the sheet.
    pub priority: u32,
    pub stop_if_true: bool,
    pub rule: Rule,
    /// What the rule changes: font effects and colour, fill, border, number
    /// format; empty for a colour scale or a data bar.
    pub style: StylePatch,
}

impl Rule {
    /// The rule's keys of [`ConditionalFormat::to_json_value`]: `rule` (the
    /// `cfRule` type) and its own.
    fn to_json_value(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Rule::CellIs {
                operator,
                value1,
                value2,
            } => {
                json!({"rule": "cellIs", "operator": operator.as_str(), "value": value1, "value2": value2})
            }
            Rule::Expression { formula } => json!({"rule": "expression", "formula": formula}),
            Rule::Text { matching, text } => json!({"rule": matching.as_str(), "text": text}),
            Rule::Duplicates => json!({"rule": "duplicateValues"}),
            Rule::Unique => json!({"rule": "uniqueValues"}),
            Rule::Top {
                rank,
                percent,
                bottom,
            } => json!({"rule": "top10", "rank": rank, "percent": percent, "bottom": bottom}),
            Rule::Average { below, equal } => {
                json!({"rule": "aboveAverage", "below": below, "equal": equal})
            }
            Rule::ColorScale {
                colors,
                threshold_type,
                thresholds,
            } => json!({
                "rule": "colorScale", "colors": colors, "threshold_type": threshold_type,
                "thresholds": thresholds
            }),
            Rule::DataBar {
                color,
                threshold_type,
                thresholds,
            } => json!({
                "rule": "dataBar", "color": color, "threshold_type": threshold_type,
                "thresholds": thresholds
            }),
            Rule::IconSet {
                icons,
                threshold_type,
                thresholds,
                reverse,
                show_value,
            } => json!({
                "rule": "iconSet", "icons": icons, "threshold_type": threshold_type,
                "thresholds": thresholds, "reverse": reverse, "show_value": show_value
            }),
            Rule::Other { kind } => json!({"rule": "other", "kind": kind}),
        }
    }
}

impl ConditionalFormat {
    /// The format as the JSON record `xlsx objects --json` and `diff --form`
    /// give: the rule's keys (`rule` and its own), `range`, `priority`,
    /// `stop_if_true` and `style` (the font effects and colour, fill,
    /// borders and number format it sets, `null` for a part it leaves).
    pub fn to_json_value(&self) -> serde_json::Value {
        let style = &self.style;
        let mut record = self.rule.to_json_value();
        let object = record.as_object_mut().expect("a rule record is an object");
        object.insert("range".to_owned(), serde_json::json!(self.range));
        object.insert("priority".to_owned(), serde_json::json!(self.priority));
        object.insert(
            "stop_if_true".to_owned(),
            serde_json::json!(self.stop_if_true),
        );
        object.insert(
            "style".to_owned(),
            serde_json::json!({
                "bold": style.bold,
                "italic": style.italic,
                "underline": style.underline,
                "strike": style.strike,
                "font_color": style.font_color,
                "fill": style.fill,
                "border_left": style.border_left,
                "border_left_color": style.border_left_color,
                "border_right": style.border_right,
                "border_right_color": style.border_right_color,
                "border_top": style.border_top,
                "border_top_color": style.border_top_color,
                "border_bottom": style.border_bottom,
                "border_bottom_color": style.border_bottom_color,
                "number_format": style.number_format,
            }),
        );
        record
    }
}

/// What a conditional format takes besides its rule and its style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConditionalFormatOptions {
    /// The rules after this one, in priority order, do not apply to a cell
    /// where this one does (Excel's "Stop If True"). Not for a colour scale,
    /// a data bar or an icon set, where Excel greys the option out.
    pub stop_if_true: bool,
}

fn stored(formula: &str) -> Result<String> {
    let text = formula.strip_prefix('=').unwrap_or(formula);
    to_stored(text).map_err(|error| {
        Error::InvalidArgument(format!(
            "`{formula}` is not a formula Excel reads as written: {error}"
        ))
    })
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// The icon sets ECMA-376 names in `ST_IconSetType` and the number of icons
/// of each. The sets only Excel 2010 knows (`3Stars`, `3Triangles`,
/// `5Boxes`, `NoIcons`) are not here: they live in the extension list.
const ICON_SETS: [(&str, usize); 17] = [
    ("3Arrows", 3),
    ("3ArrowsGray", 3),
    ("3Flags", 3),
    ("3TrafficLights1", 3),
    ("3TrafficLights2", 3),
    ("3Signs", 3),
    ("3Symbols", 3),
    ("3Symbols2", 3),
    ("4Arrows", 4),
    ("4ArrowsGray", 4),
    ("4RedToBlack", 4),
    ("4Rating", 4),
    ("4TrafficLights", 4),
    ("5Arrows", 5),
    ("5ArrowsGray", 5),
    ("5Rating", 5),
    ("5Quarters", 5),
];

/// The kinds of threshold a rule anchors on.
const THRESHOLD_TYPES: [&str; 4] = ["percent", "num", "percentile", "formula"];

fn check_threshold_type(threshold_type: &str) -> Result<()> {
    if THRESHOLD_TYPES.contains(&threshold_type) {
        Ok(())
    } else {
        Err(Error::InvalidArgument(format!(
            "a threshold is percent, num, percentile or formula, not {threshold_type:?}"
        )))
    }
}

/// A finite number, as a threshold writes it.
fn finite(value: &str) -> Option<&str> {
    let value = value.trim();
    value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .map(|_| value)
}

/// The `val` a threshold of `threshold_type` writes: a formula as Excel
/// stores it (refused when Excel would not read it); for a numeric type a
/// finite number, or a reference or formula that starts with `=` (Excel
/// writes `$B$1` under `num` when one types `=$B$1`).
fn stored_threshold(threshold_type: &str, value: &str) -> Result<String> {
    let formula = |text: &str| {
        let body = text.strip_prefix('=').unwrap_or(text);
        if body.trim().is_empty() {
            return Err(Error::InvalidArgument(format!(
                "a {threshold_type} threshold needs a formula, not {value:?}"
            )));
        }
        stored(text)
    };
    if threshold_type == "formula" {
        return formula(value);
    }
    if let Some(number) = finite(value) {
        return Ok(number.to_owned());
    }
    if value.trim_start().starts_with('=') {
        return formula(value.trim_start());
    }
    Err(Error::InvalidArgument(format!(
        "a {threshold_type} threshold is a finite number or a formula that starts with =, not {value:?}"
    )))
}

/// A threshold as [`stored_threshold`] takes it back: a formula as
/// displayed; under a numeric type a number as written, anything else with
/// its `=`.
fn displayed_threshold(threshold_type: &str, value: &str) -> String {
    if threshold_type == "formula" {
        to_displayed(value)
    } else if finite(value).is_some() {
        value.to_owned()
    } else {
        format!("={}", to_displayed(value))
    }
}

/// A `cfvo` of `kind`, with its value.
fn cfvo(prefix: &str, kind: &str, value: Option<&str>) -> Element {
    let mut cfvo = Element::new(&qualified(prefix, "cfvo"));
    cfvo.tag.set("type", Some(kind));
    cfvo.tag.set("val", value);
    cfvo
}

/// The anchors (`cfvo` kind and value) of a colour scale or a data bar:
/// `defaults` when `thresholds` is empty, else one per default, each of
/// `threshold_type`, the first possibly `min` and the last `max`.
fn anchors(
    what: &str,
    threshold_type: &str,
    thresholds: &[String],
    defaults: &[(&str, Option<&str>)],
) -> Result<Vec<(String, Option<String>)>> {
    check_threshold_type(threshold_type)?;
    if thresholds.is_empty() {
        if threshold_type != "percent" {
            return Err(Error::InvalidArgument(format!(
                "{what} anchored on {threshold_type} values needs {} thresholds",
                defaults.len()
            )));
        }
        return Ok(defaults
            .iter()
            .map(|(kind, value)| ((*kind).to_owned(), value.map(str::to_owned)))
            .collect());
    }
    if thresholds.len() != defaults.len() {
        return Err(Error::InvalidArgument(format!(
            "{what} takes {} thresholds, not {}",
            defaults.len(),
            thresholds.len()
        )));
    }
    let last = thresholds.len() - 1;
    thresholds
        .iter()
        .enumerate()
        .map(|(at, value)| {
            let bound = value.trim();
            if bound.eq_ignore_ascii_case("min") || bound.eq_ignore_ascii_case("max") {
                let kind = bound.to_ascii_lowercase();
                let wanted = if kind == "min" { 0 } else { last };
                if at != wanted {
                    return Err(Error::InvalidArgument(format!(
                        "{kind} is the {} threshold of {what}, not threshold {}",
                        if kind == "min" { "first" } else { "last" },
                        at + 1
                    )));
                }
                return Ok((kind, None));
            }
            let value = stored_threshold(threshold_type, value)?;
            Ok((threshold_type.to_owned(), Some(value)))
        })
        .collect()
}

/// The `cfRule` of `rule` over `areas`, with its `dxfId`, `priority`.
fn rule_element(
    prefix: &str,
    rule: &Rule,
    anchor: &str,
    dxf: Option<u32>,
    priority: u32,
    stop_if_true: bool,
) -> Result<Element> {
    let mut element = Element::new(&qualified(prefix, "cfRule"));
    let formulas = |formulas: Vec<String>| {
        formulas
            .into_iter()
            .map(|text| {
                let mut formula = Element::new(&qualified(prefix, "formula"));
                formula.children.push(Node::Text(text));
                Node::Element(formula)
            })
            .collect::<Vec<_>>()
    };
    let (kind, extra): (&str, Vec<(&str, String)>) = match rule {
        Rule::CellIs {
            operator,
            value1,
            value2,
        } => {
            let mut values = vec![stored(value1)?];
            match (operator, value2) {
                (Operator::Between | Operator::NotBetween, Some(second)) => {
                    values.push(stored(second)?);
                }
                (Operator::Between | Operator::NotBetween, None) => {
                    return Err(Error::InvalidArgument(format!(
                        "{} needs two values",
                        operator.as_str()
                    )));
                }
                (_, Some(_)) => {
                    return Err(Error::InvalidArgument(format!(
                        "{} takes one value, not two",
                        operator.as_str()
                    )));
                }
                _ => {}
            }
            element.children = formulas(values);
            ("cellIs", vec![("operator", operator.as_str().to_owned())])
        }
        Rule::Expression { formula } => {
            element.children = formulas(vec![stored(formula)?]);
            ("expression", Vec::new())
        }
        Rule::Text { matching, text } => {
            if text.is_empty() {
                return Err(Error::InvalidArgument(
                    "a text rule needs a text".to_owned(),
                ));
            }
            let quoted = quote(text);
            let test = match matching {
                TextMatch::Contains => format!("NOT(ISERROR(SEARCH({quoted},{anchor})))"),
                TextMatch::NotContains => format!("ISERROR(SEARCH({quoted},{anchor}))"),
                TextMatch::BeginsWith => format!("LEFT({anchor},LEN({quoted}))={quoted}"),
                TextMatch::EndsWith => format!("RIGHT({anchor},LEN({quoted}))={quoted}"),
            };
            element.children = formulas(vec![test]);
            let operator = match matching {
                TextMatch::Contains => "containsText",
                TextMatch::NotContains => "notContains",
                TextMatch::BeginsWith => "beginsWith",
                TextMatch::EndsWith => "endsWith",
            };
            (
                matching.as_str(),
                vec![("operator", operator.to_owned()), ("text", text.clone())],
            )
        }
        Rule::Duplicates => ("duplicateValues", Vec::new()),
        Rule::Unique => ("uniqueValues", Vec::new()),
        Rule::Top {
            rank,
            percent,
            bottom,
        } => {
            let most = if *percent { 100 } else { 1000 };
            if !(1..=most).contains(rank) {
                return Err(Error::InvalidArgument(format!(
                    "a rank is from 1 to {most}, not {rank}"
                )));
            }
            let mut extra = Vec::new();
            if *percent {
                extra.push(("percent", "1".to_owned()));
            }
            if *bottom {
                extra.push(("bottom", "1".to_owned()));
            }
            extra.push(("rank", rank.to_string()));
            ("top10", extra)
        }
        Rule::Average { below, equal } => {
            let mut extra = Vec::new();
            if *below {
                extra.push(("aboveAverage", "0".to_owned()));
            }
            if *equal {
                extra.push(("equalAverage", "1".to_owned()));
            }
            ("aboveAverage", extra)
        }
        Rule::ColorScale {
            colors,
            threshold_type,
            thresholds,
        } => {
            if !(2..=3).contains(&colors.len()) {
                return Err(Error::InvalidArgument(format!(
                    "a colour scale has two or three colours, not {}",
                    colors.len()
                )));
            }
            let mut scale = Element::new(&qualified(prefix, "colorScale"));
            let defaults: &[(&str, Option<&str>)] = if colors.len() == 2 {
                &[("min", None), ("max", None)]
            } else {
                &[("min", None), ("percentile", Some("50")), ("max", None)]
            };
            let what = format!("a colour scale of {} colours", colors.len());
            for (kind, value) in anchors(&what, threshold_type, thresholds, defaults)? {
                scale
                    .children
                    .push(Node::Element(cfvo(prefix, &kind, value.as_deref())));
            }
            for color in colors {
                let mut element = Element::new(&qualified(prefix, "color"));
                element.tag.set("rgb", Some(&argb(color, "a colour")?));
                scale.children.push(Node::Element(element));
            }
            element.children.push(Node::Element(scale));
            ("colorScale", Vec::new())
        }
        Rule::DataBar {
            color,
            threshold_type,
            thresholds,
        } => {
            let mut bar = Element::new(&qualified(prefix, "dataBar"));
            let defaults: &[(&str, Option<&str>)] = &[("min", None), ("max", None)];
            for (kind, value) in anchors("a data bar", threshold_type, thresholds, defaults)? {
                bar.children
                    .push(Node::Element(cfvo(prefix, &kind, value.as_deref())));
            }
            let mut element_color = Element::new(&qualified(prefix, "color"));
            element_color
                .tag
                .set("rgb", Some(&argb(color, "a colour")?));
            bar.children.push(Node::Element(element_color));
            element.children.push(Node::Element(bar));
            ("dataBar", Vec::new())
        }
        Rule::IconSet {
            icons,
            threshold_type,
            thresholds,
            reverse,
            show_value,
        } => {
            let Some((name, count)) = ICON_SETS
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(icons))
            else {
                return Err(Error::InvalidArgument(format!(
                    "{icons:?} is not an icon set: {}",
                    ICON_SETS.map(|(name, _)| name).join(", ")
                )));
            };
            check_threshold_type(threshold_type)?;
            let defaults: Vec<String>;
            let thresholds = if thresholds.is_empty() {
                if threshold_type != "percent" {
                    return Err(Error::InvalidArgument(format!(
                        "the {count} icons of {name} need {} thresholds of type {threshold_type}",
                        count - 1
                    )));
                }
                defaults = (1..*count)
                    .map(|i| ((i * 100 + count / 2) / count).to_string())
                    .collect();
                &defaults
            } else {
                thresholds
            };
            if thresholds.len() != count - 1 {
                return Err(Error::InvalidArgument(format!(
                    "{name} has {count} icons: give {} thresholds, not {}",
                    count - 1,
                    thresholds.len()
                )));
            }
            let thresholds = thresholds
                .iter()
                .map(|value| stored_threshold(threshold_type, value))
                .collect::<Result<Vec<_>>>()?;
            let mut set = Element::new(&qualified(prefix, "iconSet"));
            set.tag.set("iconSet", Some(name));
            set.tag.set("showValue", (!show_value).then_some("0"));
            set.tag.set("reverse", reverse.then_some("1"));
            let first = Some(("percent", "0".to_owned()));
            let others = thresholds
                .into_iter()
                .map(|value| (threshold_type.as_str(), value));
            for (kind, value) in first.into_iter().chain(others) {
                let mut cfvo = Element::new(&qualified(prefix, "cfvo"));
                cfvo.tag.set("type", Some(kind));
                cfvo.tag.set("val", Some(&value));
                set.children.push(Node::Element(cfvo));
            }
            element.children.push(Node::Element(set));
            ("iconSet", Vec::new())
        }
        Rule::Other { kind } => {
            return Err(Error::Refused(format!(
                "a rule of kind {kind:?} is read, not written"
            )));
        }
    };
    let tag = &mut element.tag;
    tag.set("type", Some(kind));
    tag.set("dxfId", dxf.map(|id| id.to_string()).as_deref());
    tag.set("priority", Some(&priority.to_string()));
    tag.set("stopIfTrue", stop_if_true.then_some("1"));
    for name in [
        "aboveAverage",
        "percent",
        "bottom",
        "operator",
        "text",
        "rank",
        "equalAverage",
    ] {
        if let Some((_, value)) = extra.iter().find(|(key, _)| *key == name) {
            tag.set(name, Some(value));
        }
    }
    Ok(element)
}

/// The kind of a `cfRule` and its parts, as a [`Rule`].
fn read_rule(rule: &Element) -> Rule {
    let tag = &rule.tag;
    let kind = tag.get("type").unwrap_or_default();
    let formula = |at: usize| {
        rule.elements_named("formula")
            .nth(at)
            .map(|formula| to_displayed(&formula.text()))
    };
    let other = || Rule::Other { kind: kind.clone() };
    match kind.as_str() {
        "cellIs" => match (
            tag.get("operator")
                .and_then(|operator| Operator::parse(&operator)),
            formula(0),
        ) {
            (Some(operator), Some(value1)) => Rule::CellIs {
                operator,
                value1,
                value2: formula(1),
            },
            _ => other(),
        },
        "expression" => formula(0).map_or_else(other, |formula| Rule::Expression { formula }),
        "containsText" | "notContainsText" | "beginsWith" | "endsWith" => {
            match (TextMatch::parse(&kind), tag.get("text")) {
                (Some(matching), Some(text)) => Rule::Text { matching, text },
                _ => other(),
            }
        }
        "duplicateValues" => Rule::Duplicates,
        "uniqueValues" => Rule::Unique,
        "top10" => Rule::Top {
            rank: tag.u32("rank").unwrap_or(10),
            percent: tag.bool("percent").unwrap_or(false),
            bottom: tag.bool("bottom").unwrap_or(false),
        },
        "aboveAverage" if tag.get("stdDev").is_none() => Rule::Average {
            below: tag
                .get("aboveAverage")
                .as_deref()
                .is_some_and(|v| matches!(v, "0" | "false")),
            equal: tag.bool("equalAverage").unwrap_or(false),
        },
        "colorScale" => {
            let Some(scale) = rule.child("colorScale") else {
                return other();
            };
            let colors: Vec<String> = scale
                .elements_named("color")
                .filter_map(|color| color.tag.get("rgb"))
                .map(|rgb| rgb.get(2..).unwrap_or(&rgb).to_owned())
                .collect();
            let wanted = scale.elements_named("color").count();
            if !(2..=3).contains(&colors.len()) || colors.len() != wanted {
                return other();
            }
            let defaults: &[(&str, Option<&str>)] = if colors.len() == 2 {
                &[("min", None), ("max", None)]
            } else {
                &[("min", None), ("percentile", Some("50")), ("max", None)]
            };
            match read_anchors(scale, defaults) {
                Some((threshold_type, thresholds)) => Rule::ColorScale {
                    colors,
                    threshold_type,
                    thresholds,
                },
                None => other(),
            }
        }
        "dataBar" => {
            let Some(bar) = rule.child("dataBar") else {
                return other();
            };
            let Some(rgb) = bar.child("color").and_then(|color| color.tag.get("rgb")) else {
                return other();
            };
            match read_anchors(bar, &[("min", None), ("max", None)]) {
                Some((threshold_type, thresholds)) => Rule::DataBar {
                    color: rgb.get(2..).unwrap_or(&rgb).to_owned(),
                    threshold_type,
                    thresholds,
                },
                None => other(),
            }
        }
        "iconSet" => {
            let Some(set) = rule.child("iconSet") else {
                return other();
            };
            let icons = set
                .tag
                .get("iconSet")
                .unwrap_or_else(|| "3TrafficLights1".to_owned());
            let cfvos: Vec<(String, String)> = set
                .elements_named("cfvo")
                .map(|cfvo| {
                    (
                        cfvo.tag.get("type").unwrap_or_default(),
                        cfvo.tag.get("val").unwrap_or_default(),
                    )
                })
                .collect();
            // What the library writes: the first threshold is 0 percent and every
            // one counts "greater or equal"; anything else stays as it is.
            let plain = cfvos
                .first()
                .is_some_and(|(kind, value)| kind == "percent" && value == "0")
                && set
                    .elements_named("cfvo")
                    .all(|cfvo| cfvo.tag.get("gte").is_none() && cfvo.tag.get("val").is_some());
            let known = plain
                && ICON_SETS
                    .iter()
                    .any(|(name, count)| *name == icons && *count == cfvos.len());
            let kind = cfvos
                .get(1)
                .map(|(kind, _)| kind.clone())
                .unwrap_or_default();
            let uniform = cfvos[1.min(cfvos.len())..]
                .iter()
                .all(|(other, _)| *other == kind);
            if known
                && uniform
                && ["percent", "num", "percentile", "formula"].contains(&kind.as_str())
            {
                Rule::IconSet {
                    icons,
                    threshold_type: kind,
                    thresholds: cfvos[1..]
                        .iter()
                        .map(|(kind, value)| displayed_threshold(kind, value))
                        .collect(),
                    reverse: set.tag.bool("reverse").unwrap_or(false),
                    show_value: set.tag.bool("showValue").unwrap_or(true),
                }
            } else {
                other()
            }
        }
        _ => other(),
    }
}

/// The threshold type and thresholds of the `cfvo` of a colour scale or a
/// data bar, as [`anchors`] takes them: none (type `percent`) when they are
/// exactly `defaults`; `None` when they are not what `anchors` writes (a
/// count that does not match, `min` or `max` inside, typed anchors of two
/// kinds, a kind it does not know).
fn read_anchors(
    parent: &Element,
    defaults: &[(&str, Option<&str>)],
) -> Option<(String, Vec<String>)> {
    let found: Vec<(String, Option<String>)> = parent
        .elements_named("cfvo")
        .map(|cfvo| {
            (
                cfvo.tag.get("type").unwrap_or_default(),
                cfvo.tag.get("val"),
            )
        })
        .collect();
    if found.len() != defaults.len() {
        return None;
    }
    let is_default = found
        .iter()
        .zip(defaults)
        .all(|((kind, value), (want, val))| {
            kind == want && (*want == "min" || *want == "max" || value.as_deref() == *val)
        });
    if is_default {
        return Some(("percent".to_owned(), Vec::new()));
    }
    let last = found.len() - 1;
    let mut threshold_type: Option<String> = None;
    let mut thresholds = Vec::new();
    for (at, (kind, value)) in found.into_iter().enumerate() {
        match kind.as_str() {
            "min" if at == 0 => thresholds.push("min".to_owned()),
            "max" if at == last => thresholds.push("max".to_owned()),
            known if THRESHOLD_TYPES.contains(&known) => {
                if threshold_type.as_deref().is_some_and(|seen| seen != known) {
                    return None;
                }
                threshold_type = Some(kind.clone());
                thresholds.push(displayed_threshold(known, &value?));
            }
            _ => return None,
        }
    }
    Some((
        threshold_type.unwrap_or_else(|| "percent".to_owned()),
        thresholds,
    ))
}

/// The colour a `dxf` colour element names, `RRGGBB`.
fn rgb_of(color: &Element) -> Option<String> {
    let rgb = color.tag.get("rgb")?;
    Some(rgb.get(2..).unwrap_or(&rgb).to_owned())
}

/// A `dxf` as a patch: the effects, colour, fill, the sides of the border and
/// the number format it holds.
fn read_dxf(dxf: &Element) -> StylePatch {
    let mut patch = StylePatch::default();
    if let Some(font) = dxf.child("font") {
        let flag = |name: &str| {
            font.child(name)
                .map(|e| !matches!(e.tag.get("val").as_deref(), Some("0" | "false")))
        };
        patch.bold = flag("b");
        patch.italic = flag("i");
        patch.strike = flag("strike");
        patch.underline = font
            .child("u")
            .map(|u| u.tag.get("val").as_deref() != Some("none"));
        patch.font_color = font.child("color").and_then(rgb_of);
    }
    if let Some(pattern) = dxf.child("fill").and_then(|fill| fill.child("patternFill")) {
        patch.fill = pattern
            .child("bgColor")
            .or_else(|| pattern.child("fgColor"))
            .and_then(rgb_of);
    }
    patch.number_format = dxf
        .child("numFmt")
        .and_then(|format| format.tag.get("formatCode"))
        .map(|code| xstring::decode(&code).into_owned());
    if let Some(border) = dxf.child("border") {
        // The sides the format writes, as `dxf_for` writes them: a side with no
        // style is `none`, an automatic colour is none.
        let side = |local: &str| {
            let side = border.child(local)?;
            let style = side.tag.get("style").unwrap_or_else(|| "none".to_owned());
            let color = side.child("color").and_then(rgb_of);
            Some((style, color))
        };
        for (local, style, color) in [
            ("left", &mut patch.border_left, &mut patch.border_left_color),
            (
                "right",
                &mut patch.border_right,
                &mut patch.border_right_color,
            ),
            ("top", &mut patch.border_top, &mut patch.border_top_color),
            (
                "bottom",
                &mut patch.border_bottom,
                &mut patch.border_bottom_color,
            ),
        ] {
            if let Some((read_style, read_color)) = side(local) {
                *style = Some(read_style);
                *color = read_color;
            }
        }
    }
    patch
}

impl Workbook {
    /// The id of a `dxf` that says what `patch` says: an identical one the
    /// styles part has, else one appended.
    fn dxf_for(&mut self, patch: &StylePatch) -> Result<u32> {
        patch.check()?;
        if patch.font_name.is_some()
            || patch.font_size.is_some()
            || patch.horizontal.is_some()
            || patch.vertical.is_some()
            || patch.wrap_text.is_some()
            || patch.shrink_to_fit.is_some()
            || patch.indent.is_some()
            || patch.text_rotation.is_some()
            || patch.reading_order.is_some()
            || patch.border_diagonal.is_some()
            || patch.border_diagonal_up.is_some()
            || patch.border_diagonal_down.is_some()
        {
            return Err(Error::Refused(
                "a conditional format changes font effects and colour, fill, the sides of the border and number format: not the font, its size, the alignment or a diagonal border".to_owned(),
            ));
        }
        if patch.font_vertical_align.is_some()
            || patch.locked.is_some()
            || patch.hidden.is_some()
            || !patch.reset.is_empty()
            || patch.fill.as_deref() == Some("none")
            || patch.font_color.as_deref() == Some("auto")
        {
            return Err(Error::Refused(
                "a conditional format writes colours, not \"none\" or \"auto\", nor a font vertical alignment, the protection of a cell or a reset".to_owned(),
            ));
        }
        self.styles_xml()?.ok_or_else(|| {
            Error::Refused("the workbook has no styles part, where a format is written".to_owned())
        })?;
        let Some(Ok(Some(styles))) = self.read.styles_xml.get_mut() else {
            unreachable!("the styles were just read");
        };
        let prefix = styles.prefix().to_owned();
        let element = |local: &str| Element::new(&qualified(&prefix, local));
        let mut dxf = element("dxf");
        if patch.bold.is_some()
            || patch.italic.is_some()
            || patch.strike.is_some()
            || patch.underline.is_some()
            || patch.font_color.is_some()
        {
            let mut font = element("font");
            for (local, set) in [
                ("b", patch.bold),
                ("i", patch.italic),
                ("strike", patch.strike),
            ] {
                if let Some(on) = set {
                    let mut flag = element(local);
                    flag.tag.set("val", (!on).then_some("0"));
                    place_child(&mut font, flag, &FONT_ORDER);
                }
            }
            if let Some(on) = patch.underline {
                let mut underline = element("u");
                underline.tag.set("val", (!on).then_some("none"));
                place_child(&mut font, underline, &FONT_ORDER);
            }
            if let Some(color) = &patch.font_color {
                let mut element = element("color");
                element.tag.set("rgb", Some(&argb(color, "font_color")?));
                place_child(&mut font, element, &FONT_ORDER);
            }
            dxf.children.push(Node::Element(font));
        }
        if let Some(code) = &patch.number_format {
            let mut format = element("numFmt");
            // A dxf's number format is its own (id and code): the workbook's
            // list of formats for cells is not touched.
            let id = {
                let mut highest = 163;
                let mut found = None;
                for custom in styles.num_fmts() {
                    if let Some(id) = custom.id() {
                        highest = highest.max(id);
                        if xstring::decode(&custom.code()) == code.as_str() && found.is_none() {
                            found = Some(id);
                        }
                    }
                }
                for dxf in styles.list(StyleList::Dxfs).iter() {
                    if let Some(own) = dxf.child("numFmt") {
                        let id = own.tag.u32("numFmtId").unwrap_or(0);
                        highest = highest.max(id);
                        let same = own
                            .tag
                            .get("formatCode")
                            .is_some_and(|text| xstring::decode(&text) == code.as_str());
                        if same && found.is_none() {
                            found = Some(id);
                        }
                    }
                }
                found
                    .or_else(|| {
                        (0..50).find(|&id| {
                            is_locale_independent(id)
                                && builtin_code(id, Locale::EnUs) == Some(code.as_str())
                        })
                    })
                    .unwrap_or(highest + 1)
            };
            format.tag.set("numFmtId", Some(&id.to_string()));
            format.tag.set("formatCode", Some(&xstring::encode(code)));
            dxf.children.push(Node::Element(format));
        }
        if let Some(color) = &patch.fill {
            let mut background = element("bgColor");
            background.tag.set("rgb", Some(&argb(color, "fill")?));
            let mut pattern = element("patternFill");
            pattern.children.push(Node::Element(background));
            let mut fill = element("fill");
            fill.children.push(Node::Element(pattern));
            dxf.children.push(Node::Element(fill));
        }
        if patch.touches_border() {
            let mut border = element("border");
            for (local, written) in ["left", "right", "top", "bottom"]
                .into_iter()
                .zip(patch.border_sides())
            {
                let Some((style, rgb)) = written else {
                    continue;
                };
                let mut side = element(local);
                if style != "none" {
                    side.tag.set("style", Some(style));
                    let mut color = element("color");
                    match rgb {
                        Some(rgb) => color.tag.set("rgb", Some(&argb(rgb, "border_color")?)),
                        None => color.tag.set("auto", Some("1")),
                    }
                    side.children.push(Node::Element(color));
                }
                place_child(&mut border, side, &BORDER_ORDER);
            }
            dxf.children.push(Node::Element(border));
        }
        let wanted = key(&dxf);
        if let Some(found) = styles
            .list(StyleList::Dxfs)
            .iter()
            .position(|existing| key(existing) == wanted)
        {
            return Ok(found as u32);
        }
        let added = styles.push(StyleList::Dxfs, dxf) as u32;
        // The formats resolved before this one do not hold its dxf.
        self.read.styles = Default::default();
        Ok(added)
    }
}

/// The highest `priority` of a `cfRule` (any prefix) under `element`.
fn highest_priority(element: &Element) -> u32 {
    let own = if element.tag.is("cfRule") {
        element.tag.u32("priority").unwrap_or(0)
    } else {
        0
    };
    element.elements().map(highest_priority).fold(own, u32::max)
}

/// One `conditionalFormatting` element of the sheet, with the bytes it was
/// read from while no edit changed it.
struct Group {
    element: Element,
    original: Vec<u8>,
    changed: bool,
}

impl Group {
    fn areas(&self) -> Option<Areas> {
        self.element
            .tag
            .get("sqref")
            .and_then(|sqref| Areas::parse(&sqref).ok())
    }

    fn bytes(&self) -> Vec<u8> {
        if self.changed {
            self.element.to_xml()
        } else {
            self.original.clone()
        }
    }
}

impl crate::Worksheet<'_> {
    /// The conditional formats of the sheet, one per rule, in the order of
    /// the file.
    pub fn conditional_formats(&self) -> Vec<ConditionalFormat> {
        let Ok(bytes) = self.workbook.sheet_bytes(self.position) else {
            return Vec::new();
        };
        let Ok(index) = SheetIndex::build(&bytes) else {
            return Vec::new();
        };
        let dxfs = self.workbook.styles_xml().ok().flatten();
        let mut found = Vec::new();
        for block in children_named(&bytes, &index, "conditionalFormatting") {
            let Ok(group) = Element::parse(block) else {
                continue;
            };
            let range = group.tag.get("sqref").unwrap_or_default();
            for rule in group.elements_named("cfRule") {
                let style = rule
                    .tag
                    .u32("dxfId")
                    .and_then(|id| dxfs?.list(StyleList::Dxfs).get(id as usize))
                    .map(read_dxf)
                    .unwrap_or_default();
                found.push(ConditionalFormat {
                    range: range.clone(),
                    priority: rule.tag.u32("priority").unwrap_or(0),
                    stop_if_true: rule.tag.bool("stopIfTrue").unwrap_or(false),
                    rule: read_rule(rule),
                    style,
                });
            }
        }
        found
    }
}

impl WorksheetMut<'_> {
    /// The conditional formats of the sheet, one per rule, in the order of
    /// the file.
    pub fn conditional_formats(&self) -> Vec<ConditionalFormat> {
        self.read().conditional_formats()
    }

    fn malformed_cf(&self, error: oxoffice_xlsx_oxml::OxmlError) -> Error {
        Error::MalformedPart {
            part: self.read().entry().part.clone(),
            message: error.to_string(),
        }
    }

    fn groups(&self, bytes: &[u8], index: &SheetIndex) -> Result<Vec<Group>> {
        children_named(bytes, index, "conditionalFormatting")
            .into_iter()
            .map(|block| {
                Ok(Group {
                    element: Element::parse(block).map_err(|error| self.malformed_cf(error))?,
                    original: block.to_vec(),
                    changed: false,
                })
            })
            .collect()
    }

    fn write_groups(&mut self, bytes: &[u8], index: &SheetIndex, groups: Vec<Group>) -> Result<()> {
        let blocks: Vec<Vec<u8>> = groups
            .into_iter()
            .filter(|group| group.element.elements().next().is_some())
            .map(|group| group.bytes())
            .collect();
        let updated = replace_children(bytes, index, "conditionalFormatting", &blocks)
            .map_err(|error| self.malformed_cf(error))?;
        self.workbook.put_sheet_bytes(self.position, updated);
        Ok(())
    }

    /// Adds a conditional format: `rule` over the cells of `range`, showing
    /// `style` where it holds. Its priority is the largest of the sheet plus
    /// one, so it applies after the others; the format is a `dxf` of the
    /// styles part, reused when an identical one exists. A colour scale and a
    /// data bar take no style.
    ///
    /// Refused, with nothing changed: a formula Excel would not read, a
    /// formula or threshold naming a sheet the workbook lacks or an unquoted
    /// sheet name that needs quotes, a
    /// style with a font name, size or alignment, a style for a colour
    /// scale or a data bar, a rule of kind `Other`. See
    /// [`WorksheetMut::add_conditional_format_with`] for the rule's options.
    pub fn add_conditional_format(
        &mut self,
        range: &str,
        rule: Rule,
        style: StylePatch,
    ) -> Result<()> {
        self.add_conditional_format_with(range, rule, style, ConditionalFormatOptions::default())
    }

    /// [`WorksheetMut::add_conditional_format`] with the options of the
    /// rule: `stop_if_true` writes `stopIfTrue="1"`, so that the rules after
    /// this one do not also format the cells it formats. Refused, with
    /// nothing changed, for a colour scale, a data bar or an icon set.
    pub fn add_conditional_format_with(
        &mut self,
        range: &str,
        rule: Rule,
        style: StylePatch,
        options: ConditionalFormatOptions,
    ) -> Result<()> {
        self.require_worksheet("conditional formats")?;
        let areas = Areas::parse(range)?;
        let bytes = self.workbook.sheet_bytes(self.position)?;
        let index = SheetIndex::build(&bytes).map_err(|error| self.malformed_cf(error))?;
        let prefix = index.prefix.clone().unwrap_or_default();
        let colours = matches!(
            rule,
            Rule::ColorScale { .. } | Rule::DataBar { .. } | Rule::IconSet { .. }
        );
        if colours && style != StylePatch::default() {
            return Err(Error::Refused(
                "a colour scale and a data bar take no style: they colour the cells by value"
                    .to_owned(),
            ));
        }
        if colours && options.stop_if_true {
            return Err(Error::Refused(
                "a colour scale, a data bar and an icon set cannot stop the rules after them: Excel greys that option out"
                    .to_owned(),
            ));
        }
        let mut groups = self.groups(&bytes, &index)?;
        let mut priority = groups
            .iter()
            .flat_map(|group| group.element.elements_named("cfRule"))
            .filter_map(|rule| rule.tag.u32("priority"))
            .max()
            .unwrap_or(0);
        // The rules only the extension list holds (x14) count too.
        for block in children_named(&bytes, &index, "extLst") {
            if let Ok(list) = Element::parse(block) {
                priority = priority.max(highest_priority(&list));
            }
        }
        let priority = priority + 1;
        // Everything that can refuse is built before the styles part changes.
        let anchor = areas.anchor().to_string();
        let probe = rule_element(
            &prefix,
            &rule,
            &anchor,
            None,
            priority,
            options.stop_if_true,
        )?;
        self.workbook.check_element_sheets(&probe)?;
        let dxf = if colours || style == StylePatch::default() {
            None
        } else {
            Some(self.workbook.dxf_for(&style)?)
        };
        let element = rule_element(&prefix, &rule, &anchor, dxf, priority, options.stop_if_true)?;
        match groups.iter_mut().find(|group| {
            group
                .areas()
                .is_some_and(|existing| existing.same_set(&areas))
        }) {
            Some(group) => {
                group.element.children.push(Node::Element(element));
                group.changed = true;
            }
            None => {
                let mut group = Element::new(&qualified(&prefix, "conditionalFormatting"));
                group.tag.set("sqref", Some(&areas.text()));
                group.children.push(Node::Element(element));
                groups.push(Group {
                    element: group,
                    original: Vec::new(),
                    changed: true,
                });
            }
        }
        self.write_groups(&bytes, &index, groups)
    }

    /// Removes the conditional formats of exactly the cells of `range`: all
    /// of them, or the one of `priority`.
    pub fn remove_conditional_format(&mut self, range: &str, priority: Option<u32>) -> Result<()> {
        self.require_worksheet("conditional formats")?;
        let areas = Areas::parse(range)?;
        let bytes = self.workbook.sheet_bytes(self.position)?;
        let index = SheetIndex::build(&bytes).map_err(|error| self.malformed_cf(error))?;
        let mut groups = self.groups(&bytes, &index)?;
        let mut removed = 0;
        let mut overlapping = None;
        for group in &mut groups {
            let Some(existing) = group.areas() else {
                continue;
            };
            if !existing.same_set(&areas) {
                if existing.overlaps(&areas) {
                    overlapping = Some(existing.text());
                }
                continue;
            }
            if let Some(rule) = group.element.elements_named("cfRule").find(|rule| {
                rule.child("extLst").is_some()
                    && priority.is_none_or(|wanted| rule.tag.u32("priority") == Some(wanted))
            }) {
                return Err(Error::Refused(format!(
                    "the rule of priority {} on {range} has a part in the sheet's extension list (a data bar with its own options, an icon set): Excel would repair the sheet if only one half went",
                    rule.tag.u32("priority").unwrap_or(0)
                )));
            }
            let before = group.element.children.len();
            group.element.children.retain(|node| {
                !matches!(node, Node::Element(rule) if rule.tag.is("cfRule")
                    && priority.is_none_or(|wanted| rule.tag.u32("priority") == Some(wanted)))
            });
            if group.element.children.len() != before {
                removed += before - group.element.children.len();
                group.changed = true;
            }
        }
        if removed == 0 {
            return Err(match overlapping {
                Some(other) => Error::Refused(format!(
                    "{range} is part of the conditional format of {other}: remove the rules of exactly that range"
                )),
                None => Error::InvalidArgument(format!(
                    "no conditional format{} is set on {range}",
                    priority.map_or(String::new(), |p| format!(" of priority {p}"))
                )),
            });
        }
        self.write_groups(&bytes, &index, groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(xml: &str) -> Rule {
        read_rule(&Element::parse(xml.as_bytes()).unwrap())
    }

    fn scale(cfvos: &str) -> Rule {
        rule(&format!(
            r#"<cfRule type="colorScale" priority="1"><colorScale>{cfvos}<color rgb="FFF8696B"/><color rgb="FFFFFFFF"/><color rgb="FF63BE7B"/></colorScale></cfRule>"#
        ))
    }

    fn anchors_of(rule: &Rule) -> Option<(&str, Vec<&str>)> {
        match rule {
            Rule::ColorScale {
                threshold_type,
                thresholds,
                ..
            }
            | Rule::DataBar {
                threshold_type,
                thresholds,
                ..
            } => Some((
                threshold_type.as_str(),
                thresholds.iter().map(String::as_str).collect(),
            )),
            _ => None,
        }
    }

    #[test]
    fn a_colour_scale_reads_its_anchors_and_none_for_excel_defaults() {
        let defaults =
            scale(r#"<cfvo type="min"/><cfvo type="percentile" val="50"/><cfvo type="max"/>"#);
        assert_eq!(anchors_of(&defaults), Some(("percent", vec![])));
        let numbers = scale(
            r#"<cfvo type="num" val="-3"/><cfvo type="num" val="0"/><cfvo type="num" val="3"/>"#,
        );
        assert_eq!(anchors_of(&numbers), Some(("num", vec!["-3", "0", "3"])));
        let mixed = scale(
            r#"<cfvo type="min" val="0"/><cfvo type="num" val="0"/><cfvo type="max" val="0"/>"#,
        );
        assert_eq!(anchors_of(&mixed), Some(("num", vec!["min", "0", "max"])));
        // The 40th percentile is not the default 50th.
        let percentile =
            scale(r#"<cfvo type="min"/><cfvo type="percentile" val="40"/><cfvo type="max"/>"#);
        assert_eq!(
            anchors_of(&percentile),
            Some(("percentile", vec!["min", "40", "max"]))
        );
    }

    #[test]
    fn a_colour_scale_whose_anchors_mix_types_reads_as_another_rule() {
        let mixed = scale(
            r#"<cfvo type="num" val="0"/><cfvo type="percentile" val="50"/><cfvo type="max"/>"#,
        );
        assert_eq!(
            mixed,
            Rule::Other {
                kind: "colorScale".to_owned()
            }
        );
        let inner_max = scale(r#"<cfvo type="min"/><cfvo type="max"/><cfvo type="max"/>"#);
        assert!(matches!(inner_max, Rule::Other { .. }));
        let no_value = scale(r#"<cfvo type="min"/><cfvo type="num"/><cfvo type="max"/>"#);
        assert!(matches!(no_value, Rule::Other { .. }));
    }

    #[test]
    fn a_threshold_excel_writes_as_a_reference_reads_as_a_formula_the_writer_takes() {
        let reference =
            scale(r#"<cfvo type="min"/><cfvo type="num" val="$B$1"/><cfvo type="max"/>"#);
        assert_eq!(
            anchors_of(&reference),
            Some(("num", vec!["min", "=$B$1", "max"]))
        );
        assert_eq!(stored_threshold("num", "=$B$1").unwrap(), "$B$1");
        assert_eq!(stored_threshold("num", " 0.5 ").unwrap(), "0.5");
        assert_eq!(stored_threshold("formula", "=$B$1*2").unwrap(), "$B$1*2");
        for bad in ["NaN", "inf", "1e400", "", "abc"] {
            assert!(stored_threshold("num", bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_icon_set_and_a_formula_threshold_read_back_as_the_writer_takes_them() {
        let set = rule(concat!(
            r#"<cfRule type="iconSet" priority="1"><iconSet iconSet="3Arrows">"#,
            r#"<cfvo type="percent" val="0"/><cfvo type="num" val="$B$1"/><cfvo type="num" val="5"/>"#,
            "</iconSet></cfRule>"
        ));
        let Rule::IconSet {
            threshold_type,
            thresholds,
            ..
        } = &set
        else {
            panic!("{set:?}");
        };
        assert_eq!(
            (threshold_type.as_str(), thresholds.as_slice()),
            ("num", &["=$B$1".to_owned(), "5".to_owned()][..])
        );
        for value in thresholds {
            stored_threshold(threshold_type, value).unwrap();
        }
        // A future function is stored with its prefix and read without it.
        let stored = stored_threshold("formula", "=XLOOKUP(1,$A$1:$A$9,$B$1:$B$9)").unwrap();
        assert!(stored.starts_with("_xlfn.XLOOKUP("), "{stored}");
        let bar = rule(&format!(
            r#"<cfRule type="dataBar" priority="1"><dataBar><cfvo type="formula" val="{stored}"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar></cfRule>"#
        ));
        assert_eq!(
            anchors_of(&bar),
            Some(("formula", vec!["XLOOKUP(1,$A$1:$A$9,$B$1:$B$9)", "max"]))
        );
        // A typed threshold without its value is kept as another rule.
        let no_value = rule(concat!(
            r#"<cfRule type="iconSet" priority="1"><iconSet iconSet="3Arrows">"#,
            r#"<cfvo type="percent" val="0"/><cfvo type="num"/><cfvo type="num" val="5"/>"#,
            "</iconSet></cfRule>"
        ));
        assert!(matches!(no_value, Rule::Other { .. }), "{no_value:?}");
    }

    #[test]
    fn a_data_bar_reads_its_anchors() {
        let bar = |cfvos: &str| {
            rule(&format!(
                r#"<cfRule type="dataBar" priority="1"><dataBar>{cfvos}<color rgb="FF638EC6"/></dataBar></cfRule>"#
            ))
        };
        assert_eq!(
            anchors_of(&bar(r#"<cfvo type="min"/><cfvo type="max"/>"#)),
            Some(("percent", vec![]))
        );
        assert_eq!(
            anchors_of(&bar(r#"<cfvo type="num" val="0"/><cfvo type="max"/>"#)),
            Some(("num", vec!["0", "max"]))
        );
    }
}
