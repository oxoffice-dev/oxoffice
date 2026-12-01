//! The plain data of conditional formats and table styles the render reads:
//! a rule with what it needs to be evaluated, and a differential format
//! (`dxf`) that changes how a cell is drawn. Colours are resolved to RGB by
//! the facade, which fills these from the sheet and the styles part.

use crate::resolved_style::{BorderSide, Color, Fill, ResolvedStyle};

/// A differential format: the properties it sets, applied over a cell's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dxf {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    /// `Some(None)` removes an underline.
    pub underline: Option<Option<String>>,
    pub strike: Option<bool>,
    pub font_color: Option<Color>,
    pub number_format: Option<String>,
    pub fill: Option<Fill>,
    pub left: Option<BorderSide>,
    pub right: Option<BorderSide>,
    pub top: Option<BorderSide>,
    pub bottom: Option<BorderSide>,
    /// The lines between the cells of a table style's part (`vertical`,
    /// `horizontal`).
    pub vertical: Option<BorderSide>,
    pub horizontal: Option<BorderSide>,
}

impl Dxf {
    /// Whether the format sets nothing.
    pub fn is_empty(&self) -> bool {
        *self == Dxf::default()
    }

    /// The properties this format sets and `other` also sets keep this
    /// format's value (the rule of lower priority number wins): `other`
    /// fills in what is left.
    pub fn or(mut self, other: &Dxf) -> Dxf {
        macro_rules! keep {
            ($($field:ident),*) => {
                $(if self.$field.is_none() { self.$field = other.$field.clone(); })*
            };
        }
        keep!(
            bold,
            italic,
            underline,
            strike,
            font_color,
            number_format,
            fill,
            left,
            right,
            top,
            bottom,
            vertical,
            horizontal
        );
        self
    }

    /// `base` with this format applied.
    pub fn apply(&self, base: &ResolvedStyle) -> ResolvedStyle {
        let mut style = base.clone();
        if let Some(bold) = self.bold {
            style.font.bold = bold;
        }
        if let Some(italic) = self.italic {
            style.font.italic = italic;
        }
        if let Some(underline) = &self.underline {
            style.font.underline = underline.clone();
        }
        if let Some(strike) = self.strike {
            style.font.strike = strike;
        }
        if let Some(color) = &self.font_color {
            style.font.color = Some(color.clone());
        }
        if let Some(code) = &self.number_format {
            style.number_format = code.clone();
            style.built_in_format = None;
        }
        if let Some(fill) = &self.fill {
            style.fill = fill.clone();
        }
        for (side, set) in [
            (&mut style.border.left, &self.left),
            (&mut style.border.right, &self.right),
            (&mut style.border.top, &self.top),
            (&mut style.border.bottom, &self.bottom),
        ] {
            if let Some(set) = set {
                *side = set.clone();
            }
        }
        style
    }
}

/// How a `cfvo` finds its value.
#[derive(Clone, Debug, PartialEq)]
pub enum CfValue {
    Min,
    Max,
    Number(f64),
    Percent(f64),
    Percentile(f64),
    /// A formula: the facade calculates it into a number, or the rule is
    /// left out.
    Formula(String),
    /// A percent that is a formula (a cell of another sheet): calculated
    /// into a [`CfValue::Percent`].
    PercentFormula(String),
    /// A percentile that is a formula: calculated into a
    /// [`CfValue::Percentile`].
    PercentileFormula(String),
}

/// A `cfvo`: a value of a scale, a bar or an icon set.
#[derive(Clone, Debug, PartialEq)]
pub struct Cfvo {
    pub value: CfValue,
    /// `gte`: an icon threshold is reached at the value (default true).
    pub gte: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorScale {
    /// Two or three values.
    pub values: Vec<Cfvo>,
    pub colors: Vec<Color>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAxis {
    Automatic,
    Middle,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataBar {
    pub min: Cfvo,
    pub max: Cfvo,
    pub color: Color,
    /// As a percent of the cell's width, 10 and 90 by default.
    pub min_length: f64,
    pub max_length: f64,
    pub show_value: bool,
    pub gradient: bool,
    pub border: Option<Color>,
    pub negative_fill: Option<Color>,
    pub negative_border: Option<Color>,
    pub axis: BarAxis,
    pub axis_color: Option<Color>,
    pub right_to_left: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IconSet {
    /// `3Arrows`, `4Rating`...
    pub name: String,
    pub values: Vec<Cfvo>,
    pub reverse: bool,
    pub show_value: bool,
}

/// An operand of a `cellIs` rule or a text or number the rule compares to.
#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    Number(f64),
    Text(String),
}

/// What a rule tests.
#[derive(Clone, Debug, PartialEq)]
pub enum CfKind {
    /// `operator` as written (`greaterThan`, `between`...).
    CellIs {
        operator: String,
        operands: Vec<Operand>,
    },
    /// `containsText`, `notContainsText`, `beginsWith`, `endsWith`.
    Text {
        operator: String,
        text: String,
    },
    Blanks(bool),
    Errors(bool),
    Duplicates(bool),
    Top {
        rank: u32,
        bottom: bool,
        percent: bool,
    },
    Average {
        above: bool,
        equal: bool,
        std_dev: u32,
    },
    ColorScale(ColorScale),
    DataBar(Box<DataBar>),
    IconSet(IconSet),
    /// A rule a formula decides (`expression`, `timePeriod`, a `cellIs` with
    /// a formula for an operand): the layout has no evaluator, so the facade
    /// calculates it and hands the layout [`CfKind::Matched`].
    Formula(FormulaRule),
    /// The cells a [`CfKind::Formula`] rule marks, calculated by the facade.
    Matched(Vec<(u32, u32)>),
    /// A rule left out, named by its type and why: a kind the render does
    /// not know, a rule that is cut short, or a formula that cannot be
    /// calculated.
    NeedsFormulas(String),
}

/// What a formula rule says, as the file writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct FormulaRule {
    /// The rule's `type`: `expression`, `timePeriod` or `cellIs`.
    pub kind: String,
    /// The `operator` of a `cellIs`.
    pub operator: Option<String>,
    /// The `formula` children, as stored (no `=`), relative to the top-left
    /// cell of the rule's ranges together.
    pub formulas: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CfRule {
    pub kind: CfKind,
    pub priority: i64,
    pub stop_if_true: bool,
    pub dxf: Option<Dxf>,
}

/// A `conditionalFormatting`: its ranges and its rules.
#[derive(Clone, Debug, PartialEq)]
pub struct ConditionalFormat {
    pub ranges: Vec<crate::CellRange>,
    pub rules: Vec<CfRule>,
}

/// A part of a table style a `dxf` formats.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TableElement {
    WholeTable,
    HeaderRow,
    TotalRow,
    FirstColumn,
    LastColumn,
    FirstRowStripe,
    SecondRowStripe,
    FirstColumnStripe,
    SecondColumnStripe,
}

/// A table style the workbook defines in `styles.xml`.
#[derive(Clone, Debug, PartialEq)]
pub struct TableStyleDef {
    pub name: String,
    pub elements: Vec<(TableElement, Dxf)>,
}

/// A table of a sheet, as far as the render reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct TableInput {
    pub range: crate::CellRange,
    pub style: crate::table::TableStyleInfo,
    pub header_rows: u32,
    pub totals_rows: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_format_with_a_code_stops_the_style_following_the_locale() {
        let base = ResolvedStyle {
            number_format: "m/d/yy".to_owned(),
            built_in_format: Some(14),
            ..ResolvedStyle::default()
        };
        let coded = Dxf {
            number_format: Some("0.0".to_owned()),
            ..Dxf::default()
        };
        let applied = coded.apply(&base);
        assert_eq!(
            (applied.number_format.as_str(), applied.built_in_format),
            ("0.0", None)
        );
        let bold = Dxf {
            bold: Some(true),
            ..Dxf::default()
        };
        assert_eq!(bold.apply(&base).built_in_format, Some(14));
    }
}
