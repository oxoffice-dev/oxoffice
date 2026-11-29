//! `autofit_columns` (piece 11 of #724): the width a column needs for its
//! cells, in characters of the Normal font, and the `col` it writes.
//!
//! `autofit.tsv` is the table: a case, the cells (`A1=text`, `A2=#12.5` for
//! a number, `|fmt:0.00 |bold |size:14 |wrap` after it; `&&` between cells), the calls in order (`&&` too),
//! and what the sheet holds after them. The widths of Calibri 11 are the
//! Mac's unless a call says `excel=windows`, a digit being 6 points: `0`
//! repeated 20 times is 20 characters. The expected widths are this model's
//! (Mac metrics) until the answers to L28 (`handoff/xlsx2/kits/layout-questions.md`,
//! kit k11) replace them where Excel differs. `OXOFFICE_SHOW_TABLE=1` prints
//! what each case gives.

use oxoffice_xlsx::{AutofitOptions, PageModel, StylePatch, Workbook};

/// The workbook of a case, its calls run; the widths returned, or the
/// refusal, and the `cols` of the sheet.
fn run(cells: &str, calls: &str) -> Result<(String, String), String> {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    for cell in cells
        .split("&&")
        .map(str::trim)
        .filter(|cell| !cell.is_empty())
    {
        let mut parts = cell.split('|');
        let (address, text) = parts.next().unwrap().split_once('=').unwrap();
        match text.strip_prefix('#') {
            Some(number) => sheet.set_value(address, number.parse::<f64>().unwrap()),
            None => {
                // `x*400` is a character repeated.
                let text = match text.split_once('*') {
                    Some((one, count)) if one.chars().count() == 1 => {
                        one.repeat(count.parse().unwrap())
                    }
                    _ => text.replace("\\n", "\n"),
                };
                sheet.set_value(address, text)
            }
        }
        .map_err(|error| error.to_string())?;
        let mut patch = StylePatch::default();
        for modifier in parts {
            match modifier.split_once(':').unwrap_or((modifier, "")) {
                ("fmt", code) => patch.number_format = Some(code.to_owned()),
                ("bold", _) => patch.bold = Some(true),
                ("size", size) => patch.font_size = Some(size.parse().unwrap()),
                ("wrap", _) => patch.wrap_text = Some(true),
                other => panic!("unknown modifier {other:?}"),
            }
        }
        if patch != StylePatch::default() {
            sheet
                .set_style(address, &patch)
                .map_err(|error| error.to_string())?;
        }
    }
    let mut told = Vec::new();
    for call in calls
        .split("&&")
        .map(str::trim)
        .filter(|call| !call.is_empty())
    {
        let mut words = call.split(' ');
        let verb = words.next().unwrap();
        let target = words.next().unwrap_or("");
        let result = match verb {
            "merge" => sheet.merge_cells(target, false).map(|_| ()),
            "hide_rows" => sheet.hide_rows(target),
            "hide_columns" => sheet.hide_columns(target),
            "set_width" => sheet.set_column_width(target, words.next().unwrap().parse().unwrap()),
            "filter" => sheet.set_autofilter(target),
            "autofit" => {
                let mut options = AutofitOptions {
                    excel: PageModel::Mac,
                    ..AutofitOptions::default()
                };
                for word in words {
                    match word.split_once('=').unwrap() {
                        ("excel", value) => options.excel = value.parse().unwrap(),
                        ("min", value) => options.min = Some(value.parse().unwrap()),
                        ("max", value) => options.max = Some(value.parse().unwrap()),
                        ("rows", value) => options.rows = Some(value.to_owned()),
                        other => panic!("unknown option {other:?}"),
                    }
                }
                sheet.autofit_columns(target, options).map(|fit| {
                    told.extend(fit.widths.iter().map(|(column, characters)| {
                        format!(
                            "{}={characters}",
                            oxoffice_xlsx_oxml::reference::column_letters(*column)
                        )
                    }));
                    told.extend(
                        fit.substituted
                            .iter()
                            .map(|font| format!("substituted {font}")),
                    );
                })
            }
            other => panic!("unknown call {other:?}"),
        };
        result.map_err(|error| error.to_string())?;
    }
    let xml = crate::support::part_text(&workbook.to_bytes().unwrap(), "xl/worksheets/sheet1.xml");
    let cols = xml
        .split_once("<cols>")
        .and_then(|(_, rest)| rest.split_once("</cols>"))
        .map_or(String::new(), |(cols, _)| cols.to_owned());
    Ok((told.join(" "), cols))
}

#[test]
fn a_column_takes_the_width_its_content_needs() {
    let table = include_str!("autofit.tsv");
    let mut failures = Vec::new();
    for line in table
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
    {
        let fields: Vec<&str> = line.split('\t').collect();
        let [case, cells, calls, widths, cols] = fields[..] else {
            panic!("a row of autofit.tsv has five fields: {line}");
        };
        let got = match run(cells, calls) {
            Ok((widths, cols)) => format!("{widths}\t{cols}"),
            Err(refusal) => format!("refused: {refusal}\t"),
        };
        let want = format!("{widths}\t{cols}");
        if std::env::var_os("OXOFFICE_SHOW_TABLE").is_some() {
            println!("{case}\t{cells}\t{calls}\t{got}");
        } else if got != want {
            failures.push(format!("{case}\n  want {want}\n  got  {got}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `autofit_rows`: a wrapped text grows its row (an `ht` without `customHeight`), a row that
/// needs no more than the Normal font loses a height it was given, a hidden row is left alone.
#[test]
fn a_row_takes_the_height_its_cells_need() {
    let mut workbook = Workbook::new();
    {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet.set_value("A1", "a\nb\nc").unwrap();
        sheet
            .set_style(
                "A1",
                &StylePatch {
                    wrap_text: Some(true),
                    ..StylePatch::default()
                },
            )
            .unwrap();
        sheet.set_value("A2", "plain").unwrap();
        sheet.set_value("A3", "tall").unwrap();
        sheet
            .set_style(
                "A3",
                &StylePatch {
                    font_size: Some(20.0),
                    ..StylePatch::default()
                },
            )
            .unwrap();
        sheet.set_value("A4", "hidden").unwrap();
        sheet.set_row_height("2", 40.0).unwrap();
        sheet.hide_rows("4").unwrap();
        let fit = sheet.autofit_rows("1:4", PageModel::Mac).unwrap();
        assert_eq!(
            (fit.heights, fit.reset),
            (vec![(0, 47.25), (2, 26.25)], vec![1])
        );
    }
    let xml = crate::support::part_text(&workbook.to_bytes().unwrap(), "xl/worksheets/sheet1.xml");
    let rows: Vec<&str> = xml
        .split("<row ")
        .skip(1)
        .map(|row| row.split('>').next().unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            r#"r="1" ht="47.25""#,
            r#"r="2""#,
            r#"r="3" ht="26.25""#,
            r#"r="4" hidden="1""#,
        ]
    );
}

/// On Windows a fitted row is the line on a 96 dpi screen and two pixels at 0.75 point each, as
/// Excel writes it: Calibri 11 is 15, three lines 45, Calibri 20 is 26.25 (the Mac's 14, 44, 24).
#[test]
fn windows_writes_the_heights_a_row_is_drawn_at() {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_value("A1", "a\nb\nc").unwrap();
    sheet
        .set_style(
            "A1",
            &StylePatch {
                wrap_text: Some(true),
                ..StylePatch::default()
            },
        )
        .unwrap();
    sheet.set_value("A2", "tall").unwrap();
    sheet
        .set_style(
            "A2",
            &StylePatch {
                font_size: Some(20.0),
                ..StylePatch::default()
            },
        )
        .unwrap();
    let fit = sheet.autofit_rows("1:2", PageModel::Windows).unwrap();
    assert_eq!(fit.heights, [(0, 45.0), (1, 26.25)]);
}
