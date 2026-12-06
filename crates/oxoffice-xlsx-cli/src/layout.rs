//! `merge`, `unmerge`, `rows`, `columns`, `outline` and `panes`: the layout
//! of a sheet, each writing a copy of the workbook.

use std::path::{Path, PathBuf};

use clap::Subcommand;
use oxoffice_cli_support::ensure_output_paths_allowed;
use oxoffice_xlsx::{AutofitOptions, CellRef, WorksheetMut};
use serde_json::json;

use crate::{Output, OutputArgs, Result, sheet_or_first};

#[derive(Subcommand)]
pub(crate) enum LayoutCommand {
    /// Merge cells: the top-left cell keeps its content, the others lose theirs
    ///
    /// The cells that lost a value or a formula are listed on stderr. A merge
    /// that cuts another, touches an array formula, a table, a pivot table or
    /// more than one row of a filter, or would drop a note or a hyperlink with
    /// a cell's content is refused.
    ///
    /// Python: `Worksheet.merge`.
    Merge {
        file: PathBuf,
        /// The cells, such as A1:C2
        range: String,
        /// One merge for each row of the range
        #[arg(long)]
        across: bool,
        /// The sheet, by name or number from 1 (the first visible worksheet by default)
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Remove every merge the range touches
    ///
    /// Python: `Worksheet.unmerge`.
    Unmerge {
        file: PathBuf,
        range: String,
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Hide, show, group, collapse or size rows
    ///
    /// ACTION is hide, show, group, ungroup, collapse, expand, reset (the
    /// height back to automatic), `level N` (0 to 7), `height H` (points) or
    /// autofit (the height the cells need, from the render's measures). A height is above 0 and at most 409.5.
    ///
    /// Python: `Worksheet.hide_rows`, `Worksheet.show_rows`, `Worksheet.group_rows`,
    /// `Worksheet.ungroup_rows`, `Worksheet.collapse_rows`, `Worksheet.expand_rows`,
    /// `Worksheet.set_outline_level`, `Worksheet.set_row_height`, `Worksheet.autofit_rows`,
    /// `Worksheet.reset_row_height`.
    Rows {
        file: PathBuf,
        /// The rows, such as 3 or 3:5
        rows: String,
        action: String,
        /// The number `level` and `height` take
        #[arg(allow_negative_numbers = true)]
        value: Option<f64>,
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Hide, show, group, collapse or size columns
    ///
    /// ACTION is hide, show, group, ungroup, collapse, expand, reset (the
    /// width back to the default), `level N` (0 to 7), `width W` (characters, above 0 and at most 255)
    /// or autofit (the width the cells need, measured with the render's fonts: `--min`, `--max`, `--rows`; the
    /// widths printed count the Mac's 6-pixel digit, `grid` reads the Windows one: 7 pixels for Calibri 11).
    /// A width counts the digit of the workbook's Normal font: exact for
    /// Calibri, Cambria, Arial, Times New Roman and Courier New, whose
    /// metrics are bundled; any other Normal font takes the digit of the
    /// fallback face, an estimate.
    ///
    /// Python: `Worksheet.hide_columns`, `Worksheet.show_columns`, `Worksheet.group_columns`,
    /// `Worksheet.ungroup_columns`, `Worksheet.collapse_columns`,
    /// `Worksheet.expand_columns`, `Worksheet.set_outline_level`, `Worksheet.set_column_width`,
    /// `Worksheet.autofit_columns`, `Worksheet.reset_column_width`.
    Columns {
        file: PathBuf,
        /// The columns, such as B or B:D
        columns: String,
        action: String,
        #[arg(allow_negative_numbers = true)]
        value: Option<f64>,
        /// autofit: the narrowest width, in characters
        #[arg(long)]
        min: Option<f64>,
        /// autofit: the widest width, in characters (255 at most)
        #[arg(long)]
        max: Option<f64>,
        /// autofit: the rows to read, such as 2:100 (all by default)
        #[arg(long)]
        rows: Option<String>,
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Say which side of a group its summary row and column are on
    ///
    /// Python: `Worksheet.set_outline_summary`.
    Outline {
        file: PathBuf,
        /// The summary row is below its group (the default of a sheet)
        #[arg(long, value_name = "true|false")]
        summary_below: Option<bool>,
        /// The summary column is right of its group (the default of a sheet)
        #[arg(long, value_name = "true|false")]
        summary_right: Option<bool>,
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Freeze or split the view, or remove its panes: `freeze B2`, `split X Y` (points), `remove`
    ///
    /// Python: `Worksheet.freeze_panes`, `Worksheet.split_panes`, `Worksheet.remove_panes`.
    Panes {
        file: PathBuf,
        action: String,
        /// The cell of `freeze`, or the x and y of `split`
        args: Vec<String>,
        #[arg(long)]
        sheet: Option<String>,
        #[command(flatten)]
        output: OutputArgs,
    },
}

/// Opens `file`, makes the change on the sheet `spec` names, writes the result.
pub(crate) fn edit_sheet(
    file: &Path,
    spec: Option<&str>,
    output: OutputArgs,
    edit: impl FnOnce(&mut WorksheetMut<'_>, bool, bool) -> Result<serde_json::Value>,
) -> Result<()> {
    let output: Output = output.into();
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), file, output.force)?;
    let mut workbook = crate::open_workbook(file)?;
    let position = sheet_or_first(&workbook, spec)?.position();
    let format = workbook
        .sheet_at(position)
        .expect("a position just found")
        .sheet_format()?;
    let mut sheet = workbook
        .sheet_at_mut(position)
        .expect("a position just found");
    let mut detail = edit(&mut sheet, format.summary_below, format.summary_right)?;
    detail["sheet"] = json!(position + 1);
    output.save(&mut workbook, "layout", detail)
}

/// The letters of a 0-based column.
fn column_letters(column: u32) -> String {
    CellRef::new(0, column)
        .to_string()
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .to_owned()
}

fn number(value: Option<f64>, action: &str) -> Result<f64> {
    value.ok_or_else(|| format!("{action} takes a number: ... {action} N").into())
}

pub(crate) fn run(command: LayoutCommand) -> Result<()> {
    match command {
        LayoutCommand::Merge {
            file,
            range,
            across,
            sheet,
            output,
        } => edit_sheet(&file, sheet.as_deref(), output, |sheet, _, _| {
            let merged = sheet.merge_cells(&range, across)?;
            let cleared: Vec<String> = merged.cleared.iter().map(ToString::to_string).collect();
            if !cleared.is_empty() {
                eprintln!(
                    "{} cells lost their values ({})",
                    cleared.len(),
                    cleared.join(", ")
                );
            }
            Ok(json!({
                "action": "merge",
                "merges": merged.merges.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "cleared": cleared,
            }))
        }),
        LayoutCommand::Unmerge {
            file,
            range,
            sheet,
            output,
        } => edit_sheet(&file, sheet.as_deref(), output, |sheet, _, _| {
            let removed = sheet.unmerge_cells(&range)?;
            Ok(json!({
                "action": "unmerge",
                "unmerged": removed.iter().map(ToString::to_string).collect::<Vec<_>>(),
            }))
        }),
        LayoutCommand::Rows {
            file,
            rows,
            action,
            value,
            sheet,
            output,
        } => edit_sheet(&file, sheet.as_deref(), output, |sheet, _, _| {
            let mut detail = json!({"action": action, "rows": rows});
            match action.as_str() {
                "autofit" => {
                    let fit = sheet.autofit_rows(&rows)?;
                    let heights: Vec<String> = fit
                        .heights
                        .iter()
                        .map(|(row, height)| format!("{} {height}", row + 1))
                        .collect();
                    eprintln!("{}", heights.join(" "));
                    detail["heights"] = fit
                        .heights
                        .iter()
                        .map(|(row, height)| ((row + 1).to_string(), json!(height)))
                        .collect::<serde_json::Map<_, _>>()
                        .into();
                    detail["reset"] =
                        json!(fit.reset.iter().map(|row| row + 1).collect::<Vec<_>>());
                }
                "hide" => sheet.hide_rows(&rows)?,
                "show" => sheet.show_rows(&rows)?,
                "group" => sheet.group_rows(&rows)?,
                "ungroup" => sheet.ungroup_rows(&rows)?,
                "collapse" => sheet.collapse_rows(&rows)?,
                "expand" => sheet.expand_rows(&rows)?,
                "reset" => sheet.reset_row_height(&rows)?,
                "level" => {
                    let level = number(value, "level")?;
                    if level.fract() != 0.0 || !(0.0..=255.0).contains(&level) {
                        return Err("level is a whole number from 0 to 7".into());
                    }
                    sheet.set_row_outline_level(&rows, level as u8)?;
                }
                "height" => sheet.set_row_height(&rows, number(value, "height")?)?,
                other => {
                    return Err(format!(
                        "{other:?} is not an action of rows: hide, show, group, ungroup, collapse, expand, reset, level N, height H or autofit"
                    )
                    .into());
                }
            }
            Ok(detail)
        }),
        LayoutCommand::Columns {
            file,
            columns,
            action,
            value,
            min,
            max,
            rows,
            sheet,
            output,
        } => edit_sheet(&file, sheet.as_deref(), output, |sheet, _, _| {
            let mut detail = json!({"action": action, "columns": columns});
            match action.as_str() {
                "autofit" => {
                    let fit = sheet.autofit_columns(&columns, AutofitOptions { min, max, rows })?;
                    let widths: Vec<String> = fit
                        .widths
                        .iter()
                        .map(|(column, width)| format!("{} {width}", column_letters(*column)))
                        .collect();
                    eprintln!("{}", widths.join(" "));
                    for font in &fit.substituted {
                        eprintln!("{font} is not measured: its widths are an estimate");
                    }
                    detail["widths"] = fit
                        .widths
                        .iter()
                        .map(|(column, width)| (column_letters(*column), json!(width)))
                        .collect::<serde_json::Map<_, _>>()
                        .into();
                    detail["substituted"] = json!(fit.substituted);
                }
                "hide" => sheet.hide_columns(&columns)?,
                "show" => sheet.show_columns(&columns)?,
                "group" => sheet.group_columns(&columns)?,
                "ungroup" => sheet.ungroup_columns(&columns)?,
                "collapse" => sheet.collapse_columns(&columns)?,
                "expand" => sheet.expand_columns(&columns)?,
                "reset" => sheet.reset_column_width(&columns)?,
                "level" => {
                    let level = number(value, "level")?;
                    if level.fract() != 0.0 || !(0.0..=255.0).contains(&level) {
                        return Err("level is a whole number from 0 to 7".into());
                    }
                    sheet.set_column_outline_level(&columns, level as u8)?;
                }
                "width" => sheet.set_column_width(&columns, number(value, "width")?)?,
                other => {
                    return Err(format!(
                        "{other:?} is not an action of columns: hide, show, group, ungroup, collapse, expand, reset, level N, width W or autofit"
                    )
                    .into());
                }
            }
            Ok(detail)
        }),
        LayoutCommand::Outline {
            file,
            summary_below,
            summary_right,
            sheet,
            output,
        } => {
            if summary_below.is_none() && summary_right.is_none() {
                return Err("outline takes --summary-below and/or --summary-right".into());
            }
            edit_sheet(&file, sheet.as_deref(), output, |sheet, below, right| {
                let (below, right) = (
                    summary_below.unwrap_or(below),
                    summary_right.unwrap_or(right),
                );
                sheet.set_outline_summary(below, right)?;
                Ok(json!({"action": "outline", "summary_below": below, "summary_right": right}))
            })
        }
        LayoutCommand::Panes {
            file,
            action,
            args,
            sheet,
            output,
        } => edit_sheet(&file, sheet.as_deref(), output, |sheet, _, _| {
            match (action.as_str(), args.as_slice()) {
                ("freeze", [cell]) => sheet.freeze_panes(Some(cell))?,
                ("split", [x, y]) => {
                    let point = |text: &String| {
                        text.parse::<f64>()
                            .map_err(|_| format!("{text:?} is not a number of points"))
                    };
                    sheet.split_panes(point(x)?, point(y)?)?;
                }
                ("remove", []) => sheet.remove_panes()?,
                _ => {
                    return Err("panes takes freeze CELL, split X Y or remove".into());
                }
            }
            Ok(json!({"action": action}))
        }),
    }
}
