//! Data validation, read and written (piece 7 of #724): the rules that limit
//! what a cell takes (a whole number between two bounds, a choice from a
//! list, a date, a text length, a formula), their messages and their error
//! style.

use oxoffice_xlsx_formula::{to_displayed, to_stored};
use oxoffice_xlsx_oxml::worksheet::{children_named, replace_children};
use oxoffice_xlsx_oxml::{Element, Node, format_f64, qualified};

use crate::areas::Areas;
use crate::write::DateValue;
use crate::{DateSystem, Error, Result, WorksheetMut};

/// The longest title of a message, in characters.
const MAX_TITLE: usize = 32;
/// The longest message, in characters.
const MAX_MESSAGE: usize = 255;
/// The longest list written in the rule itself, in characters.
const MAX_INLINE_LIST: usize = 255;

/// What a rule lets a cell hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValidationKind {
    /// Anything: a rule that only carries an input message.
    Any,
    Whole,
    Decimal,
    List,
    Date,
    Time,
    TextLength,
    /// A formula that gives TRUE for a value that is allowed.
    Custom,
}

impl ValidationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ValidationKind::Any => "any",
            ValidationKind::Whole => "whole",
            ValidationKind::Decimal => "decimal",
            ValidationKind::List => "list",
            ValidationKind::Date => "date",
            ValidationKind::Time => "time",
            ValidationKind::TextLength => "textLength",
            ValidationKind::Custom => "custom",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "any" | "none" => ValidationKind::Any,
            "whole" => ValidationKind::Whole,
            "decimal" => ValidationKind::Decimal,
            "list" => ValidationKind::List,
            "date" => ValidationKind::Date,
            "time" => ValidationKind::Time,
            "textLength" => ValidationKind::TextLength,
            "custom" => ValidationKind::Custom,
            _ => return None,
        })
    }
}

/// How a value is compared with the bounds of a validation rule or of a
/// conditional format that tests a cell's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operator {
    Between,
    NotBetween,
    Equal,
    NotEqual,
    LessThan,
    LessThanOrEqual,
    GreaterThan,
    GreaterThanOrEqual,
}

impl Operator {
    pub fn as_str(self) -> &'static str {
        match self {
            Operator::Between => "between",
            Operator::NotBetween => "notBetween",
            Operator::Equal => "equal",
            Operator::NotEqual => "notEqual",
            Operator::LessThan => "lessThan",
            Operator::LessThanOrEqual => "lessThanOrEqual",
            Operator::GreaterThan => "greaterThan",
            Operator::GreaterThanOrEqual => "greaterThanOrEqual",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "between" => Operator::Between,
            "notBetween" => Operator::NotBetween,
            "equal" => Operator::Equal,
            "notEqual" => Operator::NotEqual,
            "lessThan" => Operator::LessThan,
            "lessThanOrEqual" => Operator::LessThanOrEqual,
            "greaterThan" => Operator::GreaterThan,
            "greaterThanOrEqual" => Operator::GreaterThanOrEqual,
            _ => return None,
        })
    }

    fn takes_two(self) -> bool {
        matches!(self, Operator::Between | Operator::NotBetween)
    }
}

/// What Excel does with a value the rule refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorStyle {
    /// Refuses it.
    Stop,
    /// Warns, and lets the user keep it.
    Warning,
    /// Informs, and lets the user keep it.
    Information,
}

impl ErrorStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorStyle::Stop => "stop",
            ErrorStyle::Warning => "warning",
            ErrorStyle::Information => "information",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "stop" => ErrorStyle::Stop,
            "warning" => ErrorStyle::Warning,
            "information" => ErrorStyle::Information,
            _ => return None,
        })
    }
}

/// A data validation rule.
///
/// The values are written as in a cell: a number (`0`, `0.5`), a date
/// (`2026-01-01`) or a time (`09:30`) for the kinds that take them, a
/// formula after `=` (`=$D$1:$D$5`, `=TODAY()`, `=Names`), and, for a
/// list, the items separated by commas (`a,b,c`).
#[derive(Clone, Debug, PartialEq)]
pub struct Validation {
    /// The cells the rule covers, as the file writes them (`B2:B10`,
    /// `B2:B4 B8:B10`); ignored when a rule is set, the range given to
    /// [`WorksheetMut::set_validation`] is the one used.
    pub range: String,
    pub kind: ValidationKind,
    pub operator: Operator,
    /// The first bound, the list or the formula; empty for [`ValidationKind::Any`].
    pub value1: String,
    /// The second bound of `between` and `notBetween`.
    pub value2: Option<String>,
    /// A blank cell is allowed.
    pub allow_blank: bool,
    /// A list shows its arrow in the cell.
    pub show_dropdown: bool,
    pub show_input_message: bool,
    pub show_error_message: bool,
    pub error_style: ErrorStyle,
    pub input_title: Option<String>,
    pub input_message: Option<String>,
    pub error_title: Option<String>,
    pub error_message: Option<String>,
}

impl Validation {
    /// The rule as the JSON record `xlsx objects --json` and `diff --form`
    /// give: `range`, `type`, `operator`, `value`, `value2`, `allow_blank`,
    /// `dropdown`, `show_input`, `show_error`, `error_style` and the titles
    /// and messages.
    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::json!({
            "range": self.range,
            "type": self.kind.as_str(),
            "operator": self.operator.as_str(),
            "value": self.value1,
            "value2": self.value2,
            "allow_blank": self.allow_blank,
            "dropdown": self.show_dropdown,
            "show_input": self.show_input_message,
            "show_error": self.show_error_message,
            "error_style": self.error_style.as_str(),
            "input_title": self.input_title,
            "input_message": self.input_message,
            "error_title": self.error_title,
            "error_message": self.error_message,
        })
    }
}

impl Default for Validation {
    fn default() -> Self {
        Validation {
            range: String::new(),
            kind: ValidationKind::Whole,
            operator: Operator::Between,
            value1: String::new(),
            value2: None,
            allow_blank: true,
            show_dropdown: true,
            show_input_message: true,
            show_error_message: true,
            error_style: ErrorStyle::Stop,
            input_title: None,
            input_message: None,
            error_title: None,
            error_message: None,
        }
    }
}

/// A value of a rule as the file stores it: a formula without its `=`, a
/// number, a serial.
fn stored_value(
    kind: ValidationKind,
    text: &str,
    what: &str,
    system: DateSystem,
) -> Result<String> {
    let invalid = |why: String| Err(Error::InvalidArgument(format!("{what} {text:?}: {why}")));
    if kind == ValidationKind::Custom {
        return stored_formula(text.strip_prefix('=').unwrap_or(text));
    }
    if let Some(formula) = text.strip_prefix('=') {
        return stored_formula(formula);
    }
    match kind {
        ValidationKind::Whole | ValidationKind::TextLength => match text.trim().parse::<i64>() {
            Ok(number) if kind == ValidationKind::Whole || number >= 0 => Ok(number.to_string()),
            _ => invalid("write a whole number, or a formula after `=`".to_owned()),
        },
        ValidationKind::Decimal => match text.trim().parse::<f64>() {
            Ok(number) if number.is_finite() => Ok(format_f64(number)),
            _ => invalid("write a number, or a formula after `=`".to_owned()),
        },
        ValidationKind::Date | ValidationKind::Time => {
            if let Ok(number) = text.trim().parse::<f64>() {
                return Ok(format_f64(number));
            }
            match DateValue::parse(text) {
                Some(date) => Ok(format_f64(date.serial(system)?)),
                None => invalid(
                    "write a date (2026-01-01), a time (09:30), a serial, or a formula after `=`"
                        .to_owned(),
                ),
            }
        }
        _ => invalid("this kind of rule takes no value".to_owned()),
    }
}

fn stored_formula(text: &str) -> Result<String> {
    to_stored(text).map_err(|error| {
        Error::InvalidArgument(format!(
            "`{text}` is not a formula Excel reads as written: {error}"
        ))
    })
}

/// A value of a rule as it reads: a number as it is, an inline list as its
/// items, a formula after `=`.
fn displayed_value(kind: ValidationKind, stored: &str) -> String {
    if kind == ValidationKind::List
        && let Some(inner) = stored.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
    {
        return inner.replace("\"\"", "\"");
    }
    if stored.parse::<f64>().is_ok() && kind != ValidationKind::Custom {
        return stored.to_owned();
    }
    format!("={}", to_displayed(stored))
}

fn check_text(text: &Option<String>, longest: usize, what: &str) -> Result<()> {
    if let Some(text) = text
        && text.chars().count() > longest
    {
        return Err(Error::InvalidArgument(format!(
            "{what} is at most {longest} characters, not {}",
            text.chars().count()
        )));
    }
    Ok(())
}

impl Validation {
    fn check(&self) -> Result<()> {
        check_text(
            &self.input_title,
            MAX_TITLE,
            "the title of an input message",
        )?;
        check_text(
            &self.error_title,
            MAX_TITLE,
            "the title of an error message",
        )?;
        check_text(&self.input_message, MAX_MESSAGE, "an input message")?;
        check_text(&self.error_message, MAX_MESSAGE, "an error message")?;
        Ok(())
    }

    /// The `dataValidation` element of the rule over `areas`.
    fn element(&self, prefix: &str, areas: &Areas, system: DateSystem) -> Result<Element> {
        self.check()?;
        let mut element = Element::new(&qualified(prefix, "dataValidation"));
        let tag = &mut element.tag;
        let (value1, value2) = match self.kind {
            ValidationKind::Any => (None, None),
            ValidationKind::List => {
                if self.value1.is_empty() {
                    return Err(Error::InvalidArgument(
                        "a list needs its items (a,b,c) or a range (=$D$1:$D$5)".to_owned(),
                    ));
                }
                if self.value1.starts_with('=') {
                    (
                        Some(stored_value(self.kind, &self.value1, "the list", system)?),
                        None,
                    )
                } else {
                    if self.value1.chars().count() > MAX_INLINE_LIST {
                        return Err(Error::InvalidArgument(format!(
                            "a list written in the rule is at most {MAX_INLINE_LIST} characters, not {}: put the items in cells and write the range (=$D$1:$D$5)",
                            self.value1.chars().count()
                        )));
                    }
                    (
                        Some(format!("\"{}\"", self.value1.replace('"', "\"\""))),
                        None,
                    )
                }
            }
            ValidationKind::Custom => (
                Some(stored_value(
                    self.kind,
                    &self.value1,
                    "the formula",
                    system,
                )?),
                None,
            ),
            kind => {
                if self.value1.is_empty() {
                    return Err(Error::InvalidArgument(
                        "a rule needs its value (or its two bounds)".to_owned(),
                    ));
                }
                let first = stored_value(kind, &self.value1, "the value", system)?;
                let second = match (&self.value2, self.operator.takes_two()) {
                    (Some(second), true) => {
                        Some(stored_value(kind, second, "the second bound", system)?)
                    }
                    (None, true) => {
                        return Err(Error::InvalidArgument(format!(
                            "{} needs two bounds",
                            self.operator.as_str()
                        )));
                    }
                    (Some(_), false) => {
                        return Err(Error::InvalidArgument(format!(
                            "{} takes one value, not two",
                            self.operator.as_str()
                        )));
                    }
                    (None, false) => None,
                };
                (Some(first), second)
            }
        };
        if self.kind != ValidationKind::Any {
            tag.set("type", Some(self.kind.as_str()));
        }
        if self.error_style != ErrorStyle::Stop {
            tag.set("errorStyle", Some(self.error_style.as_str()));
        }
        if !matches!(
            self.kind,
            ValidationKind::Any | ValidationKind::List | ValidationKind::Custom
        ) && self.operator != Operator::Between
        {
            tag.set("operator", Some(self.operator.as_str()));
        }
        for (name, on, wrote_when) in [
            ("allowBlank", self.allow_blank, true),
            ("showDropDown", !self.show_dropdown, true),
            ("showInputMessage", self.show_input_message, true),
            ("showErrorMessage", self.show_error_message, true),
        ] {
            tag.set(name, (on == wrote_when && on).then_some("1"));
        }
        tag.set("errorTitle", self.error_title.as_deref());
        tag.set("error", self.error_message.as_deref());
        tag.set("promptTitle", self.input_title.as_deref());
        tag.set("prompt", self.input_message.as_deref());
        tag.set("sqref", Some(&areas.text()));
        for (name, value) in [("formula1", value1), ("formula2", value2)] {
            if let Some(value) = value {
                let mut formula = Element::new(&qualified(prefix, name));
                formula.children.push(Node::Text(value));
                element.children.push(Node::Element(formula));
            }
        }
        Ok(element)
    }

    fn read(element: &Element) -> Option<Validation> {
        let tag = &element.tag;
        let kind = tag.get("type").map_or(Some(ValidationKind::Any), |kind| {
            ValidationKind::parse(&kind)
        })?;
        let formula = |name: &str| element.child(name).map(Element::text);
        Some(Validation {
            range: tag.get("sqref")?,
            kind,
            operator: tag
                .get("operator")
                .and_then(|operator| Operator::parse(&operator))
                .unwrap_or(Operator::Between),
            value1: formula("formula1")
                .map(|stored| displayed_value(kind, &stored))
                .unwrap_or_default(),
            value2: formula("formula2").map(|stored| displayed_value(kind, &stored)),
            allow_blank: tag.bool("allowBlank").unwrap_or(false),
            show_dropdown: !tag.bool("showDropDown").unwrap_or(false),
            show_input_message: tag.bool("showInputMessage").unwrap_or(false),
            show_error_message: tag.bool("showErrorMessage").unwrap_or(false),
            error_style: tag
                .get("errorStyle")
                .and_then(|style| ErrorStyle::parse(&style))
                .unwrap_or(ErrorStyle::Stop),
            input_title: tag.get("promptTitle"),
            input_message: tag.get("prompt"),
            error_title: tag.get("errorTitle"),
            error_message: tag.get("error"),
        })
    }
}

impl crate::Worksheet<'_> {
    /// The validation rules of the sheet, in the order of the file. A rule of
    /// a kind this library does not read is left out (and kept by every
    /// edit).
    pub fn validations(&self) -> Vec<Validation> {
        let Ok(bytes) = self.workbook.sheet_bytes(self.position) else {
            return Vec::new();
        };
        let Ok(index) = oxoffice_xlsx_oxml::worksheet::SheetIndex::build(&bytes) else {
            return Vec::new();
        };
        children_named(&bytes, &index, "dataValidations")
            .first()
            .and_then(|block| Element::parse(block).ok())
            .map(|container| {
                container
                    .elements_named("dataValidation")
                    .filter_map(Validation::read)
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl WorksheetMut<'_> {
    /// The validation rules of the sheet, in the order of the file.
    pub fn validations(&self) -> Vec<Validation> {
        self.read().validations()
    }

    /// Makes `rule` the validation of the cells of `range`: a rule on
    /// exactly the cells of an existing one replaces it; a range that only
    /// part of an existing rule's cells share is refused (Excel would split
    /// the old rule, which this library does not): remove the old rule, and
    /// set the ones you want.
    ///
    /// Refused, with nothing changed: a formula Excel would not read, a
    /// formula naming a sheet the workbook lacks or an unquoted sheet name
    /// that needs quotes, a value of the wrong kind (a decimal for a whole number), a missing
    /// bound, a title over 32 characters, a message over 255, a list
    /// written in the rule of more than 255 characters.
    pub fn set_validation(&mut self, range: &str, rule: Validation) -> Result<()> {
        self.require_worksheet("validations")?;
        let areas = Areas::parse(range)?;
        let bytes = self.workbook.sheet_bytes(self.position)?;
        let index = oxoffice_xlsx_oxml::worksheet::SheetIndex::build(&bytes)
            .map_err(|error| self.malformed_part(error))?;
        let prefix = index.prefix.clone().unwrap_or_default();
        let element = rule.element(&prefix, &areas, self.workbook.date_system())?;
        self.workbook.check_element_sheets(&element)?;
        let mut container = self.container(&bytes, &index, &prefix)?;
        let mut replaced = false;
        let mut kept: Vec<Node> = Vec::new();
        for node in std::mem::take(&mut container.children) {
            let Node::Element(existing) = &node else {
                kept.push(node);
                continue;
            };
            let existing_areas = existing
                .tag
                .get("sqref")
                .and_then(|sqref| Areas::parse(&sqref).ok());
            match existing_areas {
                Some(existing_areas) if existing_areas.same_set(&areas) => {
                    if !replaced {
                        kept.push(Node::Element(element.clone()));
                        replaced = true;
                    }
                }
                Some(existing_areas) if existing_areas.overlaps(&areas) => {
                    return Err(Error::Refused(format!(
                        "{range} shares cells with the validation of {}: set a rule on exactly that range, or remove it first",
                        existing_areas.text()
                    )));
                }
                _ => kept.push(node),
            }
        }
        if !replaced {
            kept.push(Node::Element(element));
        }
        container.children = kept;
        self.write_container(&bytes, &index, container)
    }

    /// Removes the validation of exactly the cells of `range`.
    pub fn remove_validation(&mut self, range: &str) -> Result<()> {
        self.require_worksheet("validations")?;
        let areas = Areas::parse(range)?;
        let bytes = self.workbook.sheet_bytes(self.position)?;
        let index = oxoffice_xlsx_oxml::worksheet::SheetIndex::build(&bytes)
            .map_err(|error| self.malformed_part(error))?;
        let prefix = index.prefix.clone().unwrap_or_default();
        let mut container = self.container(&bytes, &index, &prefix)?;
        let before = container.children.len();
        let mut overlapping = None;
        container.children.retain(|node| {
            let Node::Element(existing) = node else {
                return true;
            };
            let Some(existing_areas) = existing
                .tag
                .get("sqref")
                .and_then(|sqref| Areas::parse(&sqref).ok())
            else {
                return true;
            };
            if existing_areas.same_set(&areas) {
                false
            } else {
                if existing_areas.overlaps(&areas) {
                    overlapping = Some(existing_areas.text());
                }
                true
            }
        });
        if container.children.len() == before {
            return Err(match overlapping {
                Some(other) => Error::Refused(format!(
                    "{range} is part of the validation of {other}: remove the rule on exactly that range"
                )),
                None => Error::InvalidArgument(format!("no validation is set on {range}")),
            });
        }
        self.write_container(&bytes, &index, container)
    }

    fn malformed_part(&self, error: oxoffice_xlsx_oxml::OxmlError) -> Error {
        Error::MalformedPart {
            part: self.read().entry().part.clone(),
            message: error.to_string(),
        }
    }

    /// The `dataValidations` element of the sheet, an empty one when it has none.
    fn container(
        &self,
        bytes: &[u8],
        index: &oxoffice_xlsx_oxml::worksheet::SheetIndex,
        prefix: &str,
    ) -> Result<Element> {
        match children_named(bytes, index, "dataValidations").first() {
            Some(block) => Element::parse(block).map_err(|error| self.malformed_part(error)),
            None => Ok(Element::new(&qualified(prefix, "dataValidations"))),
        }
    }

    /// Writes the container back: its `count`, or none at all when it holds no rule.
    fn write_container(
        &mut self,
        bytes: &[u8],
        index: &oxoffice_xlsx_oxml::worksheet::SheetIndex,
        mut container: Element,
    ) -> Result<()> {
        let rules = container.elements().count();
        let blocks = if rules == 0 {
            Vec::new()
        } else {
            container.tag.set("count", Some(&rules.to_string()));
            vec![container.to_xml()]
        };
        let updated = replace_children(bytes, index, "dataValidations", &blocks)
            .map_err(|error| self.malformed_part(error))?;
        self.workbook.put_sheet_bytes(self.position, updated);
        Ok(())
    }
}
