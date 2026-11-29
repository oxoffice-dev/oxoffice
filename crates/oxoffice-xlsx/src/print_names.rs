//! The print area and the print titles of a sheet, set: the built-in names
//! `_xlnm.Print_Area` and `_xlnm.Print_Titles` Excel keeps for each sheet,
//! written as it writes them (scoped to the sheet by `localSheetId`, the sheet
//! name quoted when it needs it, every reference absolute).
//!
//! The names are workbook records, so they follow the sheet through a
//! rename, a move, a removal and an insert or delete of rows and columns
//! like any other defined name (see `sheet_ops` and `grid_ops`).

use oxoffice_xlsx_formula::quote_sheet_name;
use oxoffice_xlsx_oxml::reference::{CellRange, column_letters, parse_column_span, parse_row_span};

use crate::{Error, Result, WorksheetMut};

const PRINT_AREA: &str = "_xlnm.Print_Area";
const PRINT_TITLES: &str = "_xlnm.Print_Titles";

/// What a part of a print area or of the titles names.
enum Span {
    Cells(CellRange),
    Rows(u32, u32),
    Columns(u32, u32),
}

impl Span {
    /// As Excel stores it: absolute, a single cell without a colon.
    fn absolute(&self) -> String {
        match self {
            Span::Cells(range) if range.first == range.last => {
                format!(
                    "${}${}",
                    column_letters(range.first.column),
                    range.first.row + 1
                )
            }
            Span::Cells(range) => format!(
                "${}${}:${}${}",
                column_letters(range.first.column),
                range.first.row + 1,
                column_letters(range.last.column),
                range.last.row + 1
            ),
            Span::Rows(first, last) => format!("${}:${}", first + 1, last + 1),
            Span::Columns(first, last) => {
                format!("${}:${}", column_letters(*first), column_letters(*last))
            }
        }
    }
}

/// `text` cut at the commas that are not between quotes.
fn parts(text: &str) -> Vec<&str> {
    let (mut parts, mut start, mut quoted) = (Vec::new(), 0, false);
    for (at, character) in text.char_indices() {
        match character {
            '\'' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// The sheet name before the `!` of `part`, unquoted, and the rest.
fn split_sheet(part: &str) -> (Option<String>, &str) {
    if let Some(quoted) = part.strip_prefix('\'') {
        let mut at = 0;
        let bytes = quoted.as_bytes();
        while at < bytes.len() {
            if bytes[at] == b'\'' {
                if bytes.get(at + 1) == Some(&b'\'') {
                    at += 2;
                    continue;
                }
                if bytes.get(at + 1) == Some(&b'!') {
                    return (Some(quoted[..at].replace("''", "'")), &quoted[at + 2..]);
                }
                break;
            }
            at += 1;
        }
        return (None, part);
    }
    match part.split_once('!') {
        Some((sheet, rest)) => (Some(sheet.to_owned()), rest),
        None => (None, part),
    }
}

impl WorksheetMut<'_> {
    /// The parts of `text` (ranges separated by commas, each with or without
    /// the sheet's own name before a `!`), read as spans of this sheet.
    /// `what` names the setting in a refusal; `allowed` says which spans it
    /// takes.
    fn spans(&self, text: &str, what: &str, allowed: fn(&Span) -> bool) -> Result<Vec<Span>> {
        let invalid = |message: String| Err(Error::InvalidArgument(message));
        let mut spans = Vec::new();
        for part in parts(text) {
            let (sheet, range) = split_sheet(part.trim());
            if let Some(sheet) = sheet
                && !sheet.eq_ignore_ascii_case(self.name())
            {
                return invalid(format!(
                    "{what} {part:?} names the sheet {sheet:?}: it is a range of {:?}, give the range alone (A1:B10)",
                    self.name()
                ));
            }
            let body = range.trim().replace('$', "");
            let span = CellRange::parse(&body)
                .map(Span::Cells)
                .or_else(|| parse_column_span(&body).map(|(a, b)| Span::Columns(a, b)))
                .or_else(|| parse_row_span(&body).map(|(a, b)| Span::Rows(a, b)));
            match span {
                Some(span) if allowed(&span) => spans.push(span),
                _ => {
                    return invalid(format!(
                        "{what} {part:?} is not a range it takes: write cells (A1:B10), whole rows (1:3) or whole columns (A:C), several separated by commas"
                    ));
                }
            }
        }
        Ok(spans)
    }

    /// The references of `spans` on this sheet, as the name stores them:
    /// `Sheet1!$A$1:$B$10,Sheet1!$D$1:$E$10`.
    fn stored_spans(&self, spans: &[Span]) -> String {
        let sheet = quote_sheet_name(self.name());
        spans
            .iter()
            .map(|span| format!("{sheet}!{}", span.absolute()))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Sets the print area of the sheet, or clears it (`None`): the cells
    /// Excel prints, as ranges separated by commas (`A1:B10`, `A1:B10,D1:E10`,
    /// whole rows `1:3` and whole columns `A:C` are taken too). The sheet's
    /// own name before the `!` (`Sheet1!$A$1:$B$10`, what
    /// [`PageSetup::print_area`](crate::PageSetup) reads) is accepted, another
    /// sheet's is refused.
    ///
    /// Written as Excel writes it: the built-in name `_xlnm.Print_Area`
    /// scoped to the sheet, with absolute references. It follows the sheet
    /// through a rename, a move or a removal and the rows and columns
    /// inserted or deleted, as any defined name does.
    pub fn set_print_area(&mut self, ranges: Option<&str>) -> Result<()> {
        self.require_worksheet("print area")?;
        let stored = match ranges {
            None => None,
            Some(text) => {
                let spans = self.spans(text, "the print area", |_| true)?;
                Some(self.stored_spans(&spans))
            }
        };
        let position = self.position();
        self.workbook
            .set_sheet_built_in_name(position, PRINT_AREA, stored);
        Ok(())
    }

    /// Sets the rows and the columns Excel repeats on every printed page, or
    /// clears them (both `None`): `rows` is whole rows (`1:2`, `3`), `columns`
    /// whole columns (`A:B`, `A`). What is not given is cleared; the two
    /// are set together.
    ///
    /// Written as Excel writes it: the built-in name `_xlnm.Print_Titles`
    /// scoped to the sheet, the columns first (`Sheet1!$A:$B,Sheet1!$1:$2`).
    pub fn set_print_titles(&mut self, rows: Option<&str>, columns: Option<&str>) -> Result<()> {
        self.require_worksheet("print titles")?;
        let mut spans = Vec::new();
        for (text, what, allowed) in [
            (
                columns,
                "the title columns",
                (|span: &Span| matches!(span, Span::Columns(..))) as fn(&Span) -> bool,
            ),
            (rows, "the title rows", |span: &Span| {
                matches!(span, Span::Rows(..))
            }),
        ] {
            if let Some(text) = text {
                let found = self.spans(text, what, allowed)?;
                if found.len() > 1 {
                    return Err(Error::InvalidArgument(format!(
                        "{what} are one span of whole {}, not several: {text:?}",
                        if what.contains("rows") {
                            "rows (1:2)"
                        } else {
                            "columns (A:B)"
                        }
                    )));
                }
                spans.extend(found);
            }
        }
        let stored = (!spans.is_empty()).then(|| self.stored_spans(&spans));
        let position = self.position();
        self.workbook
            .set_sheet_built_in_name(position, PRINT_TITLES, stored);
        Ok(())
    }
}
