//! The layout calls of a sheet: hiding, outlines, default sizes.

use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS, parse_column_span, parse_row_span};
use oxoffice_xlsx_oxml::worksheet::{CT_Row, outline_summary, patch_columns, patch_sheet_format};
use oxoffice_xlsx_oxml::{Tag, qualified};

use super::{AtDeepest, DEEPEST_LEVEL, Line, Lines};
use crate::grid::{MAX_ROWS_AT_ONCE, default_column_width, stored_column_width};
use crate::{Error, HiddenBy, Result, WorksheetMut};

/// The tallest row and the widest column, as `set_row_height` and
/// `set_column_width` refuse past them.
const MAX_ROW_HEIGHT: f64 = 409.5;
const MAX_COLUMN_WIDTH: f64 = 255.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Axis {
    Rows,
    Columns,
}

impl Axis {
    fn limit(self) -> u32 {
        match self {
            Axis::Rows => MAX_ROWS,
            Axis::Columns => MAX_COLUMNS,
        }
    }

    fn counter(self) -> &'static str {
        match self {
            Axis::Rows => "outlineLevelRow",
            Axis::Columns => "outlineLevelCol",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Axis::Rows => "rows",
            Axis::Columns => "columns",
        }
    }
}

/// What a call does to the lines of a span.
enum Action {
    Hide,
    Show,
    Group,
    Ungroup,
    Level(u8),
    Collapse,
    Expand,
}

fn invalid(message: String) -> Error {
    Error::InvalidArgument(message)
}

impl WorksheetMut<'_> {
    fn span(&self, axis: Axis, text: &str) -> Result<(u32, u32)> {
        let parsed = match axis {
            Axis::Rows => parse_row_span(text),
            Axis::Columns => parse_column_span(text),
        };
        let (first, last) = parsed.ok_or_else(|| {
            invalid(match axis {
                Axis::Rows => format!("{text:?} is not a row or rows such as 3 or 2:5"),
                Axis::Columns => format!("{text:?} is not a column or columns such as B or A:C"),
            })
        })?;
        if axis == Axis::Rows && last - first >= MAX_ROWS_AT_ONCE {
            return Err(Error::Refused(format!(
                "{text:?} names {} rows, and at most {MAX_ROWS_AT_ONCE} are written at once",
                last - first + 1
            )));
        }
        self.require_worksheet(axis.word())?;
        Ok((first, last))
    }

    /// The lines of `axis` between `first` and `last`, as the sheet states
    /// them now.
    pub(crate) fn lines(&self, axis: Axis, first: u32, last: u32) -> Result<Lines> {
        let sheet = self.read();
        let format = sheet.sheet_format()?;
        match axis {
            Axis::Rows => {
                let mut lines = Lines::new(format.zero_height, format.summary_below, MAX_ROWS);
                for row in sheet.row_dimensions_in(first, last, format.zero_height)? {
                    lines.put(
                        row.row,
                        Line {
                            hidden: row.hidden,
                            level: row.outline_level.min(u32::from(DEEPEST_LEVEL)) as u8,
                            collapsed: row.collapsed,
                        },
                    );
                }
                Ok(lines)
            }
            Axis::Columns => {
                let mut lines = Lines::new(false, format.summary_right, MAX_COLUMNS);
                // Last to first, so that where `col` elements overlap the
                // first one names the column, as everywhere else.
                for run in sheet.column_dimensions()?.into_iter().rev() {
                    for column in run.first.max(first)..=run.last.min(last) {
                        lines.put(
                            column,
                            Line {
                                hidden: run.hidden,
                                level: run.outline_level.min(u32::from(DEEPEST_LEVEL)) as u8,
                                collapsed: run.collapsed,
                            },
                        );
                    }
                }
                Ok(lines)
            }
        }
    }

    /// Writes the lines that differ between `before` and `after`.
    pub(crate) fn store(&mut self, axis: Axis, before: &Lines, after: &Lines) -> Result<()> {
        let changed = before.changed(after);
        let (Some(&first), Some(&last)) = (changed.first(), changed.last()) else {
            return Ok(());
        };
        let prefix = self.prefix()?;
        match axis {
            Axis::Rows => {
                let existing = self.rows_in(first, last)?;
                for number in changed {
                    let line = after.get(number);
                    let before = existing.get(&number).cloned();
                    let mut row = before.clone().unwrap_or_else(|| {
                        let mut tag = Tag::new(&qualified(&prefix, "row"));
                        tag.set("r", Some(&(number + 1).to_string()));
                        CT_Row {
                            tag,
                            children: Vec::new(),
                        }
                    });
                    row.tag.set_bool("hidden", None);
                    row.tag.set(
                        "outlineLevel",
                        (line.level > 0).then(|| line.level.to_string()).as_deref(),
                    );
                    row.tag
                        .set_bool("collapsed", line.collapsed.then_some(true));
                    let bare =
                        row.children.is_empty() && row.tag.attributes_except(&["r"]).is_empty();
                    // A row that says nothing is not written, unless the sheet
                    // hides the rows it does not write and this one shows.
                    let removed = bare && line.hidden == after.hidden_by_default();
                    if !(bare && after.hidden_by_default() && line.hidden) {
                        row.tag.set_bool("hidden", line.hidden.then_some(true));
                    }
                    self.stage_row(number, (!removed).then_some(row), before.as_ref())?;
                }
            }
            Axis::Columns => {
                let digit = self.workbook.digit_pixels();
                let default_width = default_column_width(self.format_element()?.as_ref(), digit);
                let mut cols = self.child("cols")?;
                let mut at = 0;
                while at < changed.len() {
                    let line = after.get(changed[at]);
                    let mut end = at;
                    while end + 1 < changed.len()
                        && changed[end + 1] == changed[end] + 1
                        && after.get(changed[end + 1]) == line
                    {
                        end += 1;
                    }
                    let write = |tag: &mut Tag| {
                        tag.set_bool("hidden", line.hidden.then_some(true));
                        tag.set(
                            "outlineLevel",
                            (line.level > 0).then(|| line.level.to_string()).as_deref(),
                        );
                        tag.set_bool("collapsed", line.collapsed.then_some(true));
                    };
                    cols = patch_columns(
                        cols,
                        &prefix,
                        changed[at],
                        changed[end],
                        default_width,
                        &mut |tag| write(tag),
                        &mut |tag| {
                            if line == Line::default() {
                                return false;
                            }
                            tag.set_f64("width", Some(default_width));
                            write(tag);
                            tag.set_bool("customWidth", Some(true));
                            true
                        },
                    );
                    at = end + 1;
                }
                let before_cols = self.child("cols")?;
                self.stage_child("cols", &before_cols, cols);
            }
        }
        Ok(())
    }

    /// The `sheetFormatPr` as it stands.
    pub(super) fn format_element(&self) -> Result<Option<oxoffice_xlsx_oxml::Element>> {
        self.child("sheetFormatPr")
    }

    /// Stages the row `number`: written as `row`, or removed (`None`).
    fn stage_row(
        &mut self,
        number: u32,
        row: Option<CT_Row>,
        before: Option<&CT_Row>,
    ) -> Result<()> {
        match row {
            Some(row) => {
                self.stage_rows(vec![(number, before.cloned(), row)]);
            }
            None => {
                let written = self.read().index()?.1.row(number).is_some();
                let sheet = &mut self.workbook.sheets[self.position];
                if written {
                    sheet.edits.rows.insert(number, None);
                } else {
                    sheet.edits.rows.remove(&number);
                }
                sheet.used = Default::default();
                self.workbook.mark_edited();
            }
        }
        Ok(())
    }

    /// Writes the deepest level of `axis` in `sheetFormatPr`.
    fn stage_depth(&mut self, axis: Axis, depth: u8) -> Result<()> {
        let prefix = self.prefix()?;
        let before = self.format_element()?;
        let after = patch_sheet_format(before.clone(), &prefix, &|tag| {
            tag.set(
                axis.counter(),
                (depth > 0).then(|| depth.to_string()).as_deref(),
            );
        });
        self.stage_child("sheetFormatPr", &before, after);
        Ok(())
    }

    fn lay_out(&mut self, axis: Axis, spec: &str, action: Action) -> Result<()> {
        let (first, last) = self.span(axis, spec)?;
        let outline = !matches!(action, Action::Hide | Action::Show);
        let before = if outline {
            self.lines(axis, 0, axis.limit() - 1)?
        } else {
            self.lines(axis, first, last)?
        };
        let mut after = before.clone();
        match action {
            Action::Hide => after.hide(first, last),
            Action::Show => {
                if axis == Axis::Rows {
                    let filtered = self
                        .read()
                        .row_dimensions_in(first, last, false)?
                        .into_iter()
                        .find(|row| row.hidden_by == Some(HiddenBy::Filter));
                    if let Some(row) = filtered {
                        return Err(Error::Refused(format!(
                            "row {} is hidden by the filter of {:?}: clear the criterion or reapply the filter",
                            row.row + 1,
                            self.name()
                        )));
                    }
                }
                after.show(first, last)
            }
            Action::Group => after.group(first, last).map_err(|AtDeepest| {
                Error::Refused(format!(
                    "{} {spec} are at level {DEEPEST_LEVEL}, the deepest Excel groups",
                    axis.word()
                ))
            })?,
            Action::Ungroup => after.ungroup(first, last),
            Action::Level(level) => {
                if level > DEEPEST_LEVEL {
                    return Err(invalid(format!(
                        "an outline level is from 0 to {DEEPEST_LEVEL}, not {level}"
                    )));
                }
                after.set_level(first, last, level);
            }
            Action::Collapse | Action::Expand => {
                let found = if matches!(action, Action::Collapse) {
                    after.collapse(first, last)
                } else {
                    after.expand(first, last)
                };
                if !found {
                    return Err(Error::Refused(format!(
                        "{} {spec} hold no group: group them first",
                        axis.word()
                    )));
                }
            }
        }
        if axis == Axis::Rows {
            // A call that shows rows (expand, ungroup...) leaves hidden what
            // a filter of the sheet hides (L8).
            self.rehide_filtered(&before, &mut after);
        }
        self.store(axis, &before, &after)?;
        let changed = before.changed(&after);
        if axis == Axis::Rows && !changed.is_empty() {
            // What `SUBTOTAL` and `AGGREGATE` leave out follows the rows.
            self.workbook.rows_hidden_changed(self.position, &changed)?;
        }
        if outline && after.deepest() != before.deepest() {
            self.stage_depth(axis, after.deepest())?;
        }
        Ok(())
    }

    /// Hides rows (`"3:5"`), keeping their height.
    pub fn hide_rows(&mut self, rows: &str) -> Result<()> {
        self.lay_out(Axis::Rows, rows, Action::Hide)
    }

    /// Shows rows. A row a filter hides is refused: clear or reapply the
    /// filter.
    pub fn show_rows(&mut self, rows: &str) -> Result<()> {
        self.lay_out(Axis::Rows, rows, Action::Show)
    }

    /// Hides columns (`"B:D"`), keeping their width.
    pub fn hide_columns(&mut self, columns: &str) -> Result<()> {
        self.lay_out(Axis::Columns, columns, Action::Hide)
    }

    pub fn show_columns(&mut self, columns: &str) -> Result<()> {
        self.lay_out(Axis::Columns, columns, Action::Show)
    }

    /// Outline level +1 on the rows; a span already at level 7 is refused.
    pub fn group_rows(&mut self, rows: &str) -> Result<()> {
        self.lay_out(Axis::Rows, rows, Action::Group)
    }

    /// Outline level -1 on the rows (0 stays 0).
    pub fn ungroup_rows(&mut self, rows: &str) -> Result<()> {
        self.lay_out(Axis::Rows, rows, Action::Ungroup)
    }

    pub fn group_columns(&mut self, columns: &str) -> Result<()> {
        self.lay_out(Axis::Columns, columns, Action::Group)
    }

    pub fn ungroup_columns(&mut self, columns: &str) -> Result<()> {
        self.lay_out(Axis::Columns, columns, Action::Ungroup)
    }

    /// Writes an outline level, 0 to 7, on the rows.
    pub fn set_row_outline_level(&mut self, rows: &str, level: u8) -> Result<()> {
        self.lay_out(Axis::Rows, rows, Action::Level(level))
    }

    pub fn set_column_outline_level(&mut self, columns: &str, level: u8) -> Result<()> {
        self.lay_out(Axis::Columns, columns, Action::Level(level))
    }

    /// Hides the group the rows are in and flags its summary row.
    pub fn collapse_rows(&mut self, rows: &str) -> Result<()> {
        self.lay_out(Axis::Rows, rows, Action::Collapse)
    }

    pub fn expand_rows(&mut self, rows: &str) -> Result<()> {
        self.lay_out(Axis::Rows, rows, Action::Expand)
    }

    pub fn collapse_columns(&mut self, columns: &str) -> Result<()> {
        self.lay_out(Axis::Columns, columns, Action::Collapse)
    }

    pub fn expand_columns(&mut self, columns: &str) -> Result<()> {
        self.lay_out(Axis::Columns, columns, Action::Expand)
    }

    /// Which side of a group its summary line is on: below the rows, right
    /// of the columns (the default of both), written in `sheetPr/outlinePr`.
    pub fn set_outline_summary(&mut self, below: bool, right: bool) -> Result<()> {
        self.require_worksheet("outline")?;
        let prefix = self.prefix()?;
        let before = self.child("sheetPr")?;
        let after = outline_summary(before.clone(), &prefix, below, right);
        self.stage_child("sheetPr", &before, after);
        Ok(())
    }

    /// Takes the columns back to the sheet's default width: `width`,
    /// `customWidth` and `bestFit` go; style, `hidden` and the level stay.
    pub fn reset_column_width(&mut self, columns: &str) -> Result<()> {
        let (first, last) = self.span(Axis::Columns, columns)?;
        let prefix = self.prefix()?;
        let digit = self.workbook.digit_pixels();
        let default_width = default_column_width(self.format_element()?.as_ref(), digit);
        let before = self.child("cols")?;
        if before.is_none() {
            return Ok(());
        }
        let after = patch_columns(
            before.clone(),
            &prefix,
            first,
            last,
            default_width,
            &mut |tag| {
                tag.set("width", None);
                tag.set("customWidth", None);
                tag.set("bestFit", None);
            },
            &mut |_| false,
        );
        self.stage_child("cols", &before, after);
        Ok(())
    }

    /// Takes the rows back to the font's height: `ht` and `customHeight`
    /// go, Excel measures them when it opens the file.
    pub fn reset_row_height(&mut self, rows: &str) -> Result<()> {
        let (first, last) = self.span(Axis::Rows, rows)?;
        let zero_height = self.read().sheet_format()?.zero_height;
        for (number, before) in self.rows_in(first, last)? {
            let mut row = before.clone();
            row.tag.set("ht", None);
            row.tag.set("customHeight", None);
            let says_nothing =
                row.children.is_empty() && row.tag.attributes_except(&["r"]).is_empty();
            let removed = says_nothing && !zero_height;
            self.stage_row(number, (!removed).then_some(row), Some(&before))?;
        }
        Ok(())
    }

    /// The width of a column no `col` names, in characters (above 0, at
    /// most 255), as `set_column_width` stores it.
    pub fn set_default_column_width(&mut self, width: f64) -> Result<()> {
        if !width.is_finite() || width <= 0.0 || width > MAX_COLUMN_WIDTH {
            return Err(invalid(format!(
                "a default column width is a number of characters above 0 and at most {MAX_COLUMN_WIDTH}, not {width}"
            )));
        }
        self.require_worksheet("columns")?;
        let prefix = self.prefix()?;
        let before = self.format_element()?;
        let stored = stored_column_width(width, self.workbook.digit_pixels());
        let after = patch_sheet_format(before.clone(), &prefix, &|tag| {
            tag.set_f64("defaultColWidth", Some(stored));
        });
        self.stage_child("sheetFormatPr", &before, after);
        Ok(())
    }

    /// The height of a row no `row` gives one, in points (above 0, at most
    /// 409.5), written with `customHeight` so that Excel does not measure
    /// the font instead.
    pub fn set_default_row_height(&mut self, height: f64) -> Result<()> {
        if !height.is_finite() || height <= 0.0 || height > MAX_ROW_HEIGHT {
            return Err(invalid(format!(
                "a default row height is a number of points above 0 and at most {MAX_ROW_HEIGHT}, not {height}"
            )));
        }
        self.require_worksheet("rows")?;
        let prefix = self.prefix()?;
        let before = self.format_element()?;
        let after = patch_sheet_format(before.clone(), &prefix, &|tag| {
            tag.set_f64("defaultRowHeight", Some(height));
            tag.set_bool("customHeight", Some(true));
        });
        self.stage_child("sheetFormatPr", &before, after);
        Ok(())
    }
}
