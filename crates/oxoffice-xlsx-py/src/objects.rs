//! Names, tables, validations and conditional formats for Python (piece 7
//! of #724): snapshots read by call, and the arguments of the writes.

use oxoffice_xlsx::{
    ConditionalFormat, DefinedName, ErrorStyle, NameOptions, Operator, Rule, StylePatch, Table,
    TableOptions, TextMatch, Validation, ValidationKind,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;

/// A defined name.
#[pyclass(
    name = "DefinedName",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyDefinedName {
    /// The name, as written (``"TaxRate"``).
    name: String,
    /// The sheet the name belongs to, ``None`` for a workbook name.
    scope: Option<String>,
    /// What it refers to, as Excel displays it.
    refers_to: String,
    /// Whether Excel keeps the name out of its Name Manager list.
    hidden: bool,
    /// The comment on the name, ``None`` when it has none.
    comment: Option<String>,
}

#[pymethods]
impl PyDefinedName {
    fn __repr__(&self) -> String {
        format!("<DefinedName {} = {}>", self.name, self.refers_to)
    }
}

impl From<&DefinedName> for PyDefinedName {
    fn from(name: &DefinedName) -> Self {
        PyDefinedName {
            name: name.name.clone(),
            scope: name.scope.clone(),
            refers_to: name.refers_to.clone(),
            hidden: name.hidden,
            comment: name.comment.clone(),
        }
    }
}

/// A column of a table.
#[pyclass(
    name = "TableColumn",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyTableColumn {
    /// The header text of the column.
    name: String,
    /// The formula every cell of the column holds (a calculated column), as stored.
    formula: Option<String>,
    /// What the totals row shows: ``sum``, ``average``, ``count``...
    total: Option<String>,
}

#[pymethods]
impl PyTableColumn {
    fn __repr__(&self) -> String {
        format!("<TableColumn {:?}>", self.name)
    }
}

/// A table: a range whose first row names its columns.
#[pyclass(
    name = "Table",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyTable {
    /// The name of the table (``"Orders"``).
    name: String,
    /// The name of the sheet that holds the table.
    sheet: String,
    /// The cells, header and totals row included: ``"A4:F17"``.
    range: String,
    /// Whether the table has a header row.
    header_row: bool,
    /// Whether the table has a totals row.
    totals_row: bool,
    /// The table style (``"TableStyleMedium2"``), ``None`` for none.
    style: Option<String>,
    /// The columns, as ``TableColumn``, left to right.
    columns: Vec<PyTableColumn>,
}

#[pymethods]
impl PyTable {
    fn __repr__(&self) -> String {
        format!("<Table {} {}!{}>", self.name, self.sheet, self.range)
    }
}

impl From<&Table> for PyTable {
    fn from(table: &Table) -> Self {
        PyTable {
            name: table.name.clone(),
            sheet: table.sheet.clone(),
            range: table.range.clone(),
            header_row: table.header_row,
            totals_row: table.totals_row,
            style: table.style.clone(),
            columns: table
                .columns
                .iter()
                .map(|column| PyTableColumn {
                    name: column.name.clone(),
                    formula: column.formula.clone(),
                    total: column.total.clone(),
                })
                .collect(),
        }
    }
}

/// A data validation rule.
#[pyclass(
    name = "Validation",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyValidation {
    /// The cells the rule covers, as the file writes them (``"B2:B10"``).
    range: String,
    /// The kind of rule: ``"any"``, ``"whole"``, ``"decimal"``, ``"list"``, ``"date"``, ``"time"``, ``"textLength"`` or ``"custom"``.
    #[pyo3(name = "type")]
    kind: &'static str,
    /// The comparison (``"between"``, ``"greaterThan"``...) for the kinds that compare; ``"between"`` when the file
    /// names none, as Excel reads it.
    operator: &'static str,
    /// The first bound, the list (``"a,b,c"``) or a formula after ``=``.
    value: String,
    /// The second bound of a ``between`` or ``notBetween`` rule, else ``None``.
    value2: Option<String>,
    /// Whether an empty cell is accepted.
    allow_blank: bool,
    /// Whether a list shows its in-cell dropdown.
    dropdown: bool,
    /// Whether the input message shows when the cell is selected.
    show_input: bool,
    /// Whether the error alert shows when a value is refused.
    show_error: bool,
    /// ``"stop"``, ``"warning"`` or ``"information"``: what the error alert allows.
    error_style: &'static str,
    /// The title of the input message, ``None`` when unset.
    input_title: Option<String>,
    /// The text of the input message, ``None`` when unset.
    input_message: Option<String>,
    /// The title of the error alert, ``None`` when unset.
    error_title: Option<String>,
    /// The text of the error alert, ``None`` when unset.
    error_message: Option<String>,
}

#[pymethods]
impl PyValidation {
    fn __repr__(&self) -> String {
        format!("<Validation {} {}>", self.range, self.kind)
    }
}

impl From<&Validation> for PyValidation {
    fn from(rule: &Validation) -> Self {
        PyValidation {
            range: rule.range.clone(),
            kind: rule.kind.as_str(),
            operator: rule.operator.as_str(),
            value: rule.value1.clone(),
            value2: rule.value2.clone(),
            allow_blank: rule.allow_blank,
            dropdown: rule.show_dropdown,
            show_input: rule.show_input_message,
            show_error: rule.show_error_message,
            error_style: rule.error_style.as_str(),
            input_title: rule.input_title.clone(),
            input_message: rule.input_message.clone(),
            error_title: rule.error_title.clone(),
            error_message: rule.error_message.clone(),
        }
    }
}

/// One rule of a conditional format and what it changes.
#[pyclass(
    name = "ConditionalFormat",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyConditionalFormat {
    /// The cells the rule covers, as the file writes them (``"B2:B10"``, ``"B2:B4 B8:B10"``).
    range: String,
    /// The order rules apply in: lower first, unique in the sheet.
    priority: u32,
    /// Whether the rules after this one do not format a cell where this one holds (Excel's "Stop If True").
    stop_if_true: bool,
    /// The kind of rule, as ``add_conditional_format`` takes it: ``"cellIs"``, ``"expression"``, ``"containsText"``, ``"top10"``, ``"colorScale"``...
    rule: String,
    /// The comparison of a ``cellIs`` rule (``"greaterThan"``, ``"between"``...), else ``None``.
    operator: Option<&'static str>,
    /// The value a ``cellIs`` rule compares with (a bound of ``between``), else ``None``.
    value: Option<String>,
    /// The second bound of a ``between`` or ``notBetween`` rule, else ``None``.
    value2: Option<String>,
    /// The formula of an ``expression`` rule, relative to the top-left cell of the range, else ``None``.
    formula: Option<String>,
    /// The text a ``containsText``, ``notContainsText``, ``beginsWith`` or ``endsWith`` rule looks for, else ``None``.
    text: Option<String>,
    /// How many cells a ``top10`` rule marks (a percent of them with ``percent``), else ``None``.
    rank: Option<u32>,
    /// Whether ``rank`` of a ``top10`` rule is a percent of the cells; ``None`` for another rule.
    percent: Option<bool>,
    /// Whether a ``top10`` rule marks the lowest cells rather than the highest; ``None`` for another rule.
    bottom: Option<bool>,
    /// Whether an ``aboveAverage`` rule marks the cells below the average; ``None`` for another rule.
    below: Option<bool>,
    /// Whether an ``aboveAverage`` rule also marks the cells equal to the average; ``None`` for another rule.
    equal: Option<bool>,
    /// The colours of a ``colorScale``, ``RRGGBB``, lowest first; ``None`` for another rule.
    colors: Option<Vec<String>>,
    /// The colour of a ``dataBar``, ``RRGGBB``; ``None`` for another rule.
    color: Option<String>,
    /// The icon set of an ``iconSet`` rule (``"3Arrows"``), else ``None``.
    icons: Option<String>,
    /// The values a colour scale, data bar or icon set is anchored on, as text, each of ``threshold_type``; ``None`` for another rule.
    thresholds: Option<Vec<String>>,
    /// How ``thresholds`` read: ``"percent"``, ``"num"``, ``"percentile"`` or ``"formula"``; ``None`` for a rule without thresholds.
    threshold_type: Option<String>,
    /// Whether an icon set shows its icons in reverse order; ``None`` for another rule.
    reverse: Option<bool>,
    /// Whether a data bar or an icon set also shows the cell's value; ``None`` for another rule.
    show_value: Option<bool>,
    style: Vec<(String, StyleValue)>,
}

#[derive(Clone, PartialEq)]
enum StyleValue {
    Flag(bool),
    Text(String),
}

impl<'py> IntoPyObject<'py> for StyleValue {
    type Target = PyAny;
    type Output = Bound<'py, PyAny>;
    type Error = std::convert::Infallible;

    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
        Ok(match self {
            StyleValue::Flag(flag) => flag.into_pyobject(py).unwrap().to_owned().into_any(),
            StyleValue::Text(text) => text.into_pyobject(py)?.into_any(),
        })
    }
}

#[pymethods]
impl PyConditionalFormat {
    /// What the rule changes: only the parts it sets, under the names ``add_conditional_format`` takes (the font
    /// effects and colour, ``fill``, ``number_format`` and the sides of the border, ``border_bottom`` with
    /// ``border_bottom_color``...), so that ``add_conditional_format(range, rule, **cf.style)`` writes the rule again.
    #[getter]
    fn style<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let dict = PyDict::new(py);
        for (key, value) in &self.style {
            dict.set_item(key, value.clone())?;
        }
        Ok(dict)
    }

    fn __repr__(&self) -> String {
        format!("<ConditionalFormat {} {}>", self.range, self.rule)
    }
}

impl From<&ConditionalFormat> for PyConditionalFormat {
    fn from(format: &ConditionalFormat) -> Self {
        let mut out = PyConditionalFormat {
            range: format.range.clone(),
            priority: format.priority,
            stop_if_true: format.stop_if_true,
            rule: String::new(),
            operator: None,
            value: None,
            value2: None,
            formula: None,
            text: None,
            rank: None,
            percent: None,
            bottom: None,
            below: None,
            equal: None,
            colors: None,
            color: None,
            icons: None,
            thresholds: None,
            threshold_type: None,
            reverse: None,
            show_value: None,
            style: Vec::new(),
        };
        match &format.rule {
            Rule::CellIs {
                operator,
                value1,
                value2,
            } => {
                out.rule = "cellIs".to_owned();
                out.operator = Some(operator.as_str());
                out.value = Some(value1.clone());
                out.value2 = value2.clone();
            }
            Rule::Expression { formula } => {
                out.rule = "expression".to_owned();
                out.formula = Some(formula.clone());
            }
            Rule::Text { matching, text } => {
                out.rule = matching.as_str().to_owned();
                out.text = Some(text.clone());
            }
            Rule::Duplicates => out.rule = "duplicateValues".to_owned(),
            Rule::Unique => out.rule = "uniqueValues".to_owned(),
            Rule::Top {
                rank,
                percent,
                bottom,
            } => {
                out.rule = "top10".to_owned();
                out.rank = Some(*rank);
                out.percent = Some(*percent);
                out.bottom = Some(*bottom);
            }
            Rule::Average { below, equal } => {
                out.rule = "aboveAverage".to_owned();
                out.below = Some(*below);
                out.equal = Some(*equal);
            }
            Rule::ColorScale {
                colors,
                threshold_type,
                thresholds,
            } => {
                out.rule = "colorScale".to_owned();
                out.colors = Some(colors.clone());
                out.threshold_type = Some(threshold_type.clone());
                out.thresholds = Some(thresholds.clone());
            }
            Rule::DataBar {
                color,
                threshold_type,
                thresholds,
            } => {
                out.rule = "dataBar".to_owned();
                out.color = Some(color.clone());
                out.threshold_type = Some(threshold_type.clone());
                out.thresholds = Some(thresholds.clone());
            }
            Rule::IconSet {
                icons,
                threshold_type,
                thresholds,
                reverse,
                show_value,
            } => {
                out.rule = "iconSet".to_owned();
                out.icons = Some(icons.clone());
                out.threshold_type = Some(threshold_type.clone());
                out.thresholds = Some(thresholds.clone());
                out.reverse = Some(*reverse);
                out.show_value = Some(*show_value);
            }
            Rule::Other { kind } => out.rule = format!("other:{kind}"),
        }
        let style = &format.style;
        for (key, flag) in [
            ("bold", style.bold),
            ("italic", style.italic),
            ("underline", style.underline),
            ("strike", style.strike),
        ] {
            if let Some(flag) = flag {
                out.style.push((key.to_owned(), StyleValue::Flag(flag)));
            }
        }
        for (key, text) in [
            ("font_color", &style.font_color),
            ("fill", &style.fill),
            ("border_left", &style.border_left),
            ("border_left_color", &style.border_left_color),
            ("border_right", &style.border_right),
            ("border_right_color", &style.border_right_color),
            ("border_top", &style.border_top),
            ("border_top_color", &style.border_top_color),
            ("border_bottom", &style.border_bottom),
            ("border_bottom_color", &style.border_bottom_color),
            ("number_format", &style.number_format),
        ] {
            if let Some(text) = text {
                out.style
                    .push((key.to_owned(), StyleValue::Text(text.clone())));
            }
        }
        out
    }
}

fn operator(name: &str) -> PyResult<Operator> {
    Operator::parse(name).ok_or_else(|| {
        PyValueError::new_err(format!(
            "operator is between, notBetween, equal, notEqual, lessThan, lessThanOrEqual, greaterThan or greaterThanOrEqual, not {name:?}"
        ))
    })
}

/// A value given as a number or a string, as text.
pub fn value_text(value: &Bound<'_, PyAny>, name: &str) -> PyResult<String> {
    if value.is_instance_of::<pyo3::types::PyBool>() {
        return Err(pyo3::exceptions::PyTypeError::new_err(format!(
            "{name} is a number or a string"
        )));
    }
    if let Ok(text) = value.extract::<String>() {
        return Ok(text);
    }
    if let Ok(number) = value.extract::<i64>() {
        return Ok(number.to_string());
    }
    if let Ok(number) = value.extract::<f64>() {
        return Ok(number.to_string());
    }
    if let Ok(text) = value.str().and_then(|text| text.extract::<String>())
        && value.hasattr("isoformat")?
    {
        return Ok(value
            .call_method0("isoformat")?
            .extract::<String>()
            .unwrap_or(text));
    }
    Err(pyo3::exceptions::PyTypeError::new_err(format!(
        "{name} is a number, a string, a date or a time"
    )))
}

/// The arguments of `set_validation`.
pub struct ValidationArgs {
    pub kind: String,
    pub operator: Option<String>,
    pub value: Option<String>,
    pub value2: Option<String>,
    pub between: Option<(String, String)>,
    pub allow_blank: bool,
    pub dropdown: bool,
    pub show_input: bool,
    pub show_error: bool,
    pub error_style: String,
    pub input_title: Option<String>,
    pub input_message: Option<String>,
    pub error_title: Option<String>,
    pub error_message: Option<String>,
}

impl ValidationArgs {
    pub fn build(self) -> PyResult<Validation> {
        let kind = ValidationKind::parse(&self.kind).ok_or_else(|| {
            PyValueError::new_err(format!(
                "type is any, whole, decimal, list, date, time, textLength or custom, not {:?}",
                self.kind
            ))
        })?;
        let mut rule = Validation {
            kind,
            allow_blank: self.allow_blank,
            show_dropdown: self.dropdown,
            show_input_message: self.show_input,
            show_error_message: self.show_error,
            error_style: ErrorStyle::parse(&self.error_style).ok_or_else(|| {
                PyValueError::new_err(format!(
                    "error_style is stop, warning or information, not {:?}",
                    self.error_style
                ))
            })?,
            input_title: self.input_title,
            input_message: self.input_message,
            error_title: self.error_title,
            error_message: self.error_message,
            ..Validation::default()
        };
        if let Some((first, second)) = self.between {
            rule.value1 = first;
            rule.value2 = Some(second);
        }
        if let Some(name) = &self.operator {
            rule.operator = operator(name)?;
        }
        if let Some(value) = self.value {
            rule.value1 = value;
        }
        if let Some(value) = self.value2 {
            rule.value2 = Some(value);
        }
        Ok(rule)
    }
}

/// The arguments of `add_conditional_format`.
pub struct RuleArgs {
    pub rule: String,
    pub operator: Option<String>,
    pub value: Option<String>,
    pub value2: Option<String>,
    pub formula: Option<String>,
    pub text: Option<String>,
    pub rank: u32,
    pub percent: bool,
    pub bottom: bool,
    pub below: bool,
    pub equal: bool,
    pub colors: Option<Vec<String>>,
    pub color: Option<String>,
    pub icons: Option<String>,
    pub thresholds: Vec<String>,
    pub threshold_type: String,
    pub reverse: bool,
    pub show_value: bool,
}

impl RuleArgs {
    pub fn build(self) -> PyResult<Rule> {
        let missing = |what: &str| PyValueError::new_err(format!("{} needs {what}", self.rule));
        let anchored = matches!(self.rule.as_str(), "colorScale" | "dataBar" | "iconSet");
        if !anchored && (!self.thresholds.is_empty() || self.threshold_type != "percent") {
            return Err(PyValueError::new_err(format!(
                "{} takes no thresholds: they anchor a colorScale, a dataBar or an iconSet",
                self.rule
            )));
        }
        Ok(match self.rule.as_str() {
            "cellIs" => Rule::CellIs {
                operator: operator(
                    self.operator
                        .as_deref()
                        .ok_or_else(|| missing("operator"))?,
                )?,
                value1: self.value.clone().ok_or_else(|| missing("value"))?,
                value2: self.value2.clone(),
            },
            "expression" => Rule::Expression {
                formula: self.formula.clone().ok_or_else(|| missing("formula"))?,
            },
            "containsText" | "notContainsText" | "beginsWith" | "endsWith" => Rule::Text {
                matching: TextMatch::parse(&self.rule).expect("a text rule"),
                text: self.text.clone().ok_or_else(|| missing("text"))?,
            },
            "duplicateValues" => Rule::Duplicates,
            "uniqueValues" => Rule::Unique,
            "top10" => Rule::Top {
                rank: self.rank,
                percent: self.percent,
                bottom: self.bottom,
            },
            "aboveAverage" => Rule::Average {
                below: self.below,
                equal: self.equal,
            },
            "colorScale" => Rule::ColorScale {
                colors: self.colors.clone().ok_or_else(|| missing("colors"))?,
                threshold_type: self.threshold_type.clone(),
                thresholds: self.thresholds.clone(),
            },
            "dataBar" => Rule::DataBar {
                color: self.color.clone().ok_or_else(|| missing("color"))?,
                threshold_type: self.threshold_type.clone(),
                thresholds: self.thresholds.clone(),
            },
            "iconSet" => Rule::IconSet {
                icons: self.icons.clone().ok_or_else(|| missing("icons"))?,
                threshold_type: self.threshold_type.clone(),
                thresholds: self.thresholds.clone(),
                reverse: self.reverse,
                show_value: self.show_value,
            },
            other => {
                return Err(PyValueError::new_err(format!(
                    "rule is cellIs, expression, containsText, notContainsText, beginsWith, endsWith, duplicateValues, uniqueValues, top10, aboveAverage, colorScale, dataBar or iconSet, not {other:?}"
                )));
            }
        })
    }
}

/// The sides of a border a conditional format writes: its style and its
/// colour each, left, right, top, bottom.
#[derive(Default)]
pub struct BorderSides {
    pub left: Option<String>,
    pub right: Option<String>,
    pub top: Option<String>,
    pub bottom: Option<String>,
    pub left_color: Option<String>,
    pub right_color: Option<String>,
    pub top_color: Option<String>,
    pub bottom_color: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn style_patch(
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    font_color: Option<String>,
    fill: Option<String>,
    border: Option<String>,
    border_color: Option<String>,
    sides: BorderSides,
    number_format: Option<String>,
) -> StylePatch {
    StylePatch {
        bold,
        italic,
        underline,
        strike,
        font_color,
        fill,
        border,
        border_color,
        border_left: sides.left,
        border_right: sides.right,
        border_top: sides.top,
        border_bottom: sides.bottom,
        border_left_color: sides.left_color,
        border_right_color: sides.right_color,
        border_top_color: sides.top_color,
        border_bottom_color: sides.bottom_color,
        number_format,
        ..StylePatch::default()
    }
}

pub fn table_options(
    style: Option<String>,
    totals_row: bool,
    first_column: bool,
    last_column: bool,
    row_stripes: bool,
    column_stripes: bool,
) -> TableOptions {
    TableOptions {
        style,
        totals_row,
        show_first_column: first_column,
        show_last_column: last_column,
        show_row_stripes: row_stripes,
        show_column_stripes: column_stripes,
    }
}

pub fn name_options(hidden: bool, comment: Option<String>) -> NameOptions {
    NameOptions { hidden, comment }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyDefinedName>()?;
    module.add_class::<PyTableColumn>()?;
    module.add_class::<PyTable>()?;
    module.add_class::<PyValidation>()?;
    module.add_class::<PyConditionalFormat>()?;
    Ok(())
}
