//! Defined names, read and written (piece 7 of #724): the names a workbook
//! holds with the sheet each belongs to, and creating, changing, removing
//! and renaming one. A rename rewrites every formula that uses the name
//! (see `sheet_ops`, which owns what a change of a name or a sheet
//! rewrites).

use oxoffice_xlsx_formula::{quote_sheet_name, to_stored};
use oxoffice_xlsx_oxml::reference::column_letters;
use oxoffice_xlsx_oxml::workbook::DefinedName as DefinedNameRecord;
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element, Node, qualified, xstring};

use crate::{Error, Result, Workbook};

/// The longest name Excel takes, in characters.
const MAX_NAME: usize = 255;

/// The longest comment a name takes, in characters.
const MAX_COMMENT: usize = 255;

/// Where a defined name is seen: from the whole workbook, or from one
/// sheet, whose own name of that spelling wins there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameScope<'a> {
    Workbook,
    Sheet(&'a str),
}

/// What a name carries besides what it refers to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameOptions {
    /// Not listed by Excel's Name Manager.
    pub hidden: bool,
    pub comment: Option<String>,
}

/// A defined name, as the workbook holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinedName {
    pub name: String,
    /// The sheet the name belongs to, `None` for a workbook name.
    pub scope: Option<String>,
    /// What it refers to, as Excel displays it after its `=`.
    pub refers_to: String,
    pub hidden: bool,
    pub comment: Option<String>,
}

/// The refusal of a built-in `_xlnm.` name, naming where it is set: the print
/// area and the print titles have a setter of their own, the filter's name
/// goes with the filter.
fn built_in_refusal(name: &str, what: &str) -> Error {
    let way = match name.to_lowercase().as_str() {
        "_xlnm.print_area" => "set it with set_print_area (edit map: print_area)",
        "_xlnm.print_titles" => "set it with set_print_titles (edit map: print_titles)",
        "_xlnm._filterdatabase" => "it follows the autofilter of the sheet",
        _ => "it is read only",
    };
    Error::Refused(format!(
        "{name:?} is a built-in name Excel manages itself (print area, titles, filter) and cannot be {what} as a defined name: {way}"
    ))
}

/// Refuses a name Excel would not take, naming the rule.
pub(crate) fn check_name(name: &str, what: &str) -> Result<()> {
    let invalid = |why: &str| Err(Error::InvalidArgument(format!("{what} {name:?} {why}")));
    if name.is_empty() {
        return invalid("is empty");
    }
    if name.chars().count() > MAX_NAME {
        return invalid(&format!("is longer than {MAX_NAME} characters"));
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap_or(' ');
    if !(first.is_alphabetic() || first == '_' || first == '\\') {
        return invalid("must start with a letter, `_` or `\\`");
    }
    if let Some(bad) = name
        .chars()
        .find(|c| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '\\')))
    {
        return invalid(&format!(
            "holds {bad:?}: use letters, digits, `_`, `.` and `\\`"
        ));
    }
    if CellRef::parse(name).is_some() || looks_like_r1c1(name) {
        return invalid("reads as a cell reference: choose another name");
    }
    Ok(())
}

/// `R`, `C`, `R1`, `C12`, `RC`, `R1C1`, in any case: R1C1-style references.
fn looks_like_r1c1(name: &str) -> bool {
    let lower = name.to_lowercase();
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let Some(rest) = lower.strip_prefix('r') else {
        return lower.strip_prefix('c').is_some_and(digits);
    };
    match rest.split_once('c') {
        Some((row, column)) => digits(row) && digits(column),
        None => digits(rest),
    }
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// A letter without its accent, for the order Excel sorts names in.
fn base_letter(c: char) -> char {
    match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        c => c,
    }
}

/// The order Excel writes `definedName` in (answered by Excel, Q39): the name
/// without regard to case or accents, a built-in `_xlnm.` name by what follows
/// its prefix, and, for one name, the sheets' own in the order of their
/// sheets before the workbook's.
fn sort_key(name: &str, local: Option<u32>) -> (String, i64) {
    let lower = name.to_lowercase();
    let plain = lower.strip_prefix("_xlnm.").unwrap_or(&lower);
    (
        plain.chars().map(base_letter).collect(),
        local.map_or(i64::MAX, i64::from),
    )
}

/// Puts `record` among `records` where Excel writes it: before the first
/// name that sorts after it.
fn insert_in_order(records: &mut Vec<Element>, record: Element) {
    let key = sort_key(
        &xstring::decode(&record.tag.get("name").unwrap_or_default()),
        record.tag.u32("localSheetId"),
    );
    let at = records
        .iter()
        .position(|other| {
            sort_key(
                &xstring::decode(&other.tag.get("name").unwrap_or_default()),
                other.tag.u32("localSheetId"),
            ) > key
        })
        .unwrap_or(records.len());
    records.insert(at, record);
}

impl Workbook {
    /// The defined names of the workbook, in the order of the file: workbook
    /// names and each sheet's own, the built-in ones (`_xlnm.Print_Area`)
    /// included.
    pub fn names(&self) -> Vec<DefinedName> {
        self.workbook
            .defined_names()
            .filter_map(|record| {
                let scope = match record.local_sheet_id() {
                    None => None,
                    Some(local) => Some(self.sheets.get(local as usize)?.name.clone()),
                };
                Some(DefinedName {
                    name: xstring::decode(&record.name()).into_owned(),
                    scope,
                    refers_to: oxoffice_xlsx_formula::to_displayed(&record.text()),
                    hidden: record.hidden(),
                    comment: record.0.tag.get("comment"),
                })
            })
            .collect()
    }

    /// The `localSheetId` a scope means.
    fn scope_id(&self, scope: NameScope<'_>) -> Result<Option<u32>> {
        match scope {
            NameScope::Workbook => Ok(None),
            NameScope::Sheet(sheet) => {
                let sheet = self.sheet(sheet).ok_or_else(|| {
                    Error::InvalidArgument(format!("no sheet is named {sheet:?}"))
                })?;
                Ok(Some(sheet.position() as u32))
            }
        }
    }

    fn name_record(&self, name: &str, local: Option<u32>) -> Option<DefinedNameRecord<'_>> {
        self.workbook.defined_names().find(|record| {
            same(&xstring::decode(&record.name()), name) && record.local_sheet_id() == local
        })
    }

    /// Refuses a name that is reserved (`_xlnm.`) or taken by a table.
    fn check_free_of_tables(&self, name: &str) -> Result<()> {
        if self.table_named(name).is_some() {
            return Err(Error::Refused(format!(
                "{name:?} is the name of a table: names are unique among tables and defined names"
            )));
        }
        Ok(())
    }

    /// Creates the defined name `name` referring to `refers_to` (a formula
    /// as Excel displays it: `Budget!$B$15`, `0.2`, `SUM(Data!A:A)`), or
    /// changes the one of that name in that scope. The names stay in the
    /// order Excel writes them. A cell whose formula used the name before it
    /// existed shows `#NAME?` until Excel calculates the workbook, which the
    /// save asks for.
    ///
    /// Refused, with nothing changed: a name Excel would not take (empty,
    /// longer than 255 characters, not starting with a letter, `_` or `\`,
    /// with a character other than letters, digits, `_`, `.` and `\`, or
    /// shaped like a cell reference: `A1`, `R1C1`, `R`, `C`), a built-in
    /// `_xlnm.` name, a name a table has, a formula Excel would not read,
    /// an unknown sheet, a comment over 255 characters.
    pub fn define_name(
        &mut self,
        name: &str,
        refers_to: &str,
        scope: NameScope<'_>,
        options: NameOptions,
    ) -> Result<()> {
        if name.to_lowercase().starts_with("_xlnm.") {
            return Err(built_in_refusal(name, "defined"));
        }
        check_name(name, "the name")?;
        self.check_free_of_tables(name)?;
        let local = self.scope_id(scope)?;
        let stored = to_stored(refers_to).map_err(|error| {
            Error::InvalidArgument(format!(
                "`{refers_to}` is not a formula Excel reads as written: {error}"
            ))
        })?;
        self.check_formula_sheets(&stored)?;
        if stored.is_empty() {
            return Err(Error::InvalidArgument(
                "a name must refer to something: a reference, a constant or a formula".to_owned(),
            ));
        }
        if let Some(comment) = &options.comment
            && comment.chars().count() > MAX_COMMENT
        {
            return Err(Error::InvalidArgument(format!(
                "a comment of a name is at most {MAX_COMMENT} characters"
            )));
        }
        let prefix = self.workbook.prefix().to_owned();
        let mut record = Element::new(&qualified(&prefix, "definedName"));
        record.tag.set("name", Some(&xstring::encode(name)));
        record.tag.set("comment", options.comment.as_deref());
        if let Some(local) = local {
            record.tag.set("localSheetId", Some(&local.to_string()));
        }
        if options.hidden {
            record.tag.set("hidden", Some("1"));
        }
        record.children = vec![Node::Text(stored)];
        let mut records = self.workbook.defined_name_elements();
        let existing = records.iter().position(|record| {
            same(
                &xstring::decode(&record.tag.get("name").unwrap_or_default()),
                name,
            ) && record.tag.u32("localSheetId") == local
        });
        match existing {
            Some(at) => {
                // The record stays what it was but for what is given: the
                // attributes this library does not model are kept.
                let mut kept = records[at].clone();
                kept.tag.set("comment", options.comment.as_deref());
                kept.tag.set("hidden", options.hidden.then_some("1"));
                kept.children = record.children;
                records[at] = kept;
            }
            None => {
                insert_in_order(&mut records, record);
            }
        }
        self.workbook.replace_defined_names(records);
        // A formula that read the name before it existed shows `#NAME?`.
        self.require_calculation_if_formulas();
        self.mark_edited();
        Ok(())
    }

    /// Removes the defined name `name` of `scope`. A formula that used it
    /// keeps its text and shows `#NAME?`, as in Excel. A built-in `_xlnm.`
    /// name is read only.
    pub fn remove_name(&mut self, name: &str, scope: NameScope<'_>) -> Result<()> {
        if name.to_lowercase().starts_with("_xlnm.") {
            return Err(built_in_refusal(name, "removed"));
        }
        let local = self.scope_id(scope)?;
        if self.name_record(name, local).is_none() {
            return Err(Error::InvalidArgument(format!(
                "no name {name:?} is defined {}",
                scope_text(scope)
            )));
        }
        let mut records = self.workbook.defined_name_elements();
        records.retain(|record| {
            !(same(
                &xstring::decode(&record.tag.get("name").unwrap_or_default()),
                name,
            ) && record.tag.u32("localSheetId") == local)
        });
        self.workbook.replace_defined_names(records);
        self.require_calculation_if_formulas();
        self.mark_edited();
        Ok(())
    }

    /// Renames the defined name `from` of `scope` to `to`; every formula
    /// that uses it follows (cells, names, conditional formats,
    /// validations, tables, charts, links). Refused when `to` is taken in
    /// that scope or by a table, or is not a name Excel takes.
    pub fn rename_name(&mut self, from: &str, to: &str, scope: NameScope<'_>) -> Result<()> {
        for name in [from, to] {
            if name.to_lowercase().starts_with("_xlnm.") {
                return Err(built_in_refusal(name, "renamed"));
            }
        }
        let local = self.scope_id(scope)?;
        if self.name_record(from, local).is_none() {
            return Err(Error::InvalidArgument(format!(
                "no name {from:?} is defined {}",
                scope_text(scope)
            )));
        }
        check_name(to, "the new name")?;
        if from == to {
            return Ok(());
        }
        if !same(from, to) {
            if self.name_record(to, local).is_some() {
                return Err(Error::Refused(format!(
                    "a name {to:?} is already defined {}",
                    scope_text(scope)
                )));
            }
            self.check_free_of_tables(to)?;
        }
        let sheet = match scope {
            NameScope::Workbook => None,
            NameScope::Sheet(sheet) => self.sheet(sheet).map(|sheet| sheet.name().to_owned()),
        };
        self.rename_name_everywhere(from, to, sheet.as_deref(), local)
    }

    /// Writes (`Some`) or removes (`None`) the hidden name
    /// `_xlnm._FilterDatabase` of the sheet at `position`, as Excel keeps it
    /// for the sheet's autofilter: the absolute range of the filter.
    pub(crate) fn set_filter_database(&mut self, position: usize, range: Option<CellRange>) {
        const NAME: &str = "_xlnm._FilterDatabase";
        let local = Some(position as u32);
        let mut records = self.workbook.defined_name_elements();
        let before = records.clone();
        records.retain(|record| {
            !(same(
                &xstring::decode(&record.tag.get("name").unwrap_or_default()),
                NAME,
            ) && record.tag.u32("localSheetId") == local)
        });
        if let Some(range) = range {
            let absolute =
                |cell: CellRef| format!("${}${}", column_letters(cell.column), cell.row + 1);
            let prefix = self.workbook.prefix().to_owned();
            let mut record = Element::new(&qualified(&prefix, "definedName"));
            record.tag.set("name", Some(NAME));
            record.tag.set("localSheetId", Some(&position.to_string()));
            record.tag.set("hidden", Some("1"));
            record.children = vec![Node::Text(format!(
                "{}!{}:{}",
                quote_sheet_name(&self.sheets[position].name),
                absolute(range.first),
                absolute(range.last)
            ))];
            insert_in_order(&mut records, record);
        }
        if records != before {
            self.workbook.replace_defined_names(records);
            self.mark_edited();
        }
    }

    /// Writes (`Some`) or removes (`None`) the built-in name `name`
    /// (`_xlnm.Print_Area`, `_xlnm.Print_Titles`) of the sheet at `position`,
    /// as Excel keeps it: not hidden, scoped to the sheet, referring to
    /// `refers_to` as stored. A record the sheet has stays where it is with
    /// its other attributes, a second record of the same name goes; a new one
    /// takes the place Excel gives it.
    pub(crate) fn set_sheet_built_in_name(
        &mut self,
        position: usize,
        name: &str,
        refers_to: Option<String>,
    ) {
        let local = Some(position as u32);
        let mut records = self.workbook.defined_name_elements();
        let before = records.clone();
        let is_it = |record: &Element| {
            same(
                &xstring::decode(&record.tag.get("name").unwrap_or_default()),
                name,
            ) && record.tag.u32("localSheetId") == local
        };
        match (refers_to, records.iter().position(is_it)) {
            (None, _) => records.retain(|record| !is_it(record)),
            (Some(text), Some(at)) => {
                records[at].children = vec![Node::Text(text)];
                let mut seen = 0;
                records.retain(|record| {
                    seen += usize::from(is_it(record));
                    !is_it(record) || seen == 1
                });
            }
            (Some(text), None) => {
                let prefix = self.workbook.prefix().to_owned();
                let mut record = Element::new(&qualified(&prefix, "definedName"));
                record.tag.set("name", Some(name));
                record.tag.set("localSheetId", Some(&position.to_string()));
                record.children = vec![Node::Text(text)];
                insert_in_order(&mut records, record);
            }
        }
        if records != before {
            self.workbook.replace_defined_names(records);
            self.mark_edited();
        }
    }

    /// Asks for a calculation on open when the workbook holds a formula.
    fn require_calculation_if_formulas(&mut self) {
        self.calc.values_changed();
        if self.holds_formula() {
            self.require_calculation();
        }
    }
}

fn scope_text(scope: NameScope<'_>) -> String {
    match scope {
        NameScope::Workbook => "in the workbook".to_owned(),
        NameScope::Sheet(sheet) => format!("on sheet {sheet:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::sort_key;

    #[test]
    fn names_sort_as_excel_wrote_them() {
        // The order of `definedNames` in a workbook saved by Excel 16.115 (answers-724/k7/q39).
        let written: [(&str, Option<u32>); 16] = [
            ("_x", None),
            ("a.b", None),
            ("a\\b", None),
            ("Alias", None),
            ("Alpha", None),
            ("Broken", None),
            ("Constant", None),
            ("\u{e9}", None),
            ("Formula", None),
            ("Naaa", None),
            ("_xlnm.Print_Area", Some(0)),
            ("_xlnm.Print_Area", Some(1)),
            ("Rate", Some(0)),
            ("Rate", Some(1)),
            ("Rate", None),
            ("Total", None),
        ];
        let keys: Vec<_> = written.iter().map(|(n, l)| sort_key(n, *l)).collect();
        assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
        assert!(sort_key("zeta", None) > sort_key("Total", None));
    }
}
