//! Copying rows like a block (#846): `copy_rows` inserts, or writes over,
//! rows as a copy of other rows. One table of outcomes read through the
//! facade (rows with their cells, heights and styles, merges, validations,
//! conditional formats), one of what keeps its XML, one of the refusals, and
//! the calls that must leave the workbook as it was.

use std::ops::RangeInclusive;
use std::sync::Arc;

use oxoffice_xlsx::{CopyRowsOptions, ResolvedStyle, Rule, Value, Workbook};

use oxoffice_xlsx_oxml::namespaces::rel_types;

use crate::layout::with_related;
use crate::support::{package_parts, patch, workbook_with_sheet};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

const CELLS: &str = concat!(
    r#"<row r="1" ht="24" customHeight="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c><c r="B1" t="inlineStr"><is><t>Qty</t></is></c><c r="C1" t="inlineStr"><is><t>Price</t></is></c><c r="D1" t="inlineStr"><is><t>Total</t></is></c></row>"#,
    r#"<row r="2"><c r="A2" t="inlineStr"><is><t>Apples</t></is></c><c r="B2"><v>3</v></c><c r="C2"><v>1.5</v></c><c r="D2"><f>B2*C2</f><v>4.5</v></c></row>"#,
    // Hidden, and an absolute reference.
    r#"<row r="3" hidden="1"><c r="A3" t="inlineStr"><is><t>Pears</t></is></c><c r="B3"><v>5</v></c><c r="C3"><v>2</v></c><c r="D3"><f>B3*C3*$F$1</f><v>10</v></c></row>"#,
    r#"<row r="4" ht="20" customHeight="1" outlineLevel="1"><c r="A4" t="inlineStr"><is><t>Total</t></is></c><c r="D4"><f>SUM(D2:D3)</f><v>14.5</v></c></row>"#,
    // Below the block: a cell that reads its total row, and one that is only there.
    r#"<row r="6"><c r="A6" t="inlineStr"><is><t>below</t></is></c><c r="B6"><f>D4</f><v>14.5</v></c></row>"#,
    r#"<row r="7"><c r="A7" t="inlineStr"><is><t>x</t></is></c></row>"#,
    r#"<row r="9"><c r="F9"><v>1</v></c></row>"#,
);

const OBJECTS: &str = concat!(
    r#"<mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells>"#,
    r#"<conditionalFormatting sqref="D2:D3"><cfRule type="cellIs" priority="1" stopIfTrue="1" operator="lessThanOrEqual"><formula>0</formula></cfRule><cfRule type="cellIs" priority="2" operator="greaterThan"><formula>100</formula></cfRule></conditionalFormatting>"#,
    r#"<conditionalFormatting sqref="A2:A3"><cfRule type="expression" priority="3"><formula>$B2&gt;3</formula></cfRule></conditionalFormatting>"#,
    r#"<dataValidations count="1"><dataValidation type="whole" allowBlank="1" showErrorMessage="1" sqref="B2:B3"><formula1>0</formula1><formula2>500</formula2></dataValidation></dataValidations>"#,
);

fn sheet(cells: &str, objects: &str) -> String {
    format!(r#"<worksheet {MAIN}><sheetData>{cells}</sheetData>{objects}</worksheet>"#)
}

/// The block of rows 1 to 4: a bold header, details with a number format, a bold
/// total, a hidden row, heights, a merge, a validation and three rules.
fn block() -> Workbook {
    let mut workbook = workbook_with_sheet(&sheet(CELLS, OBJECTS));
    let mut data = workbook.sheet_at_mut(0).unwrap();
    data.set_style("A1:D1", &patch(|p| p.bold = Some(true)))
        .unwrap();
    data.set_style(
        "C2:D3",
        &patch(|p| p.number_format = Some("0.00".to_owned())),
    )
    .unwrap();
    data.set_style("A4:D4", &patch(|p| p.fill = Some("DDEBF7".to_owned())))
        .unwrap();
    workbook
}

/// The styles of the block's header (`h`), number (`n`) and total (`t`) cells.
fn marks(workbook: &Workbook) -> Vec<(char, Arc<ResolvedStyle>)> {
    let data = workbook.sheet_at(0).unwrap();
    [('h', "A1"), ('n', "C2"), ('t', "A4")]
        .into_iter()
        .map(|(mark, cell)| (mark, data.cell(cell).unwrap().style))
        .collect()
}

/// The rows `rows` as lines (`7 ht=24 lvl=1 hidden: A7=Item/h D7==B7*C7/n`,
/// a formula after `=`, the style by its mark or `.`), then the merges, the
/// validations and the conditional formats of the sheet.
fn dump(
    workbook: &Workbook,
    rows: RangeInclusive<u32>,
    marks: &[(char, Arc<ResolvedStyle>)],
) -> String {
    let data = workbook.sheet_at(0).unwrap();
    let dimensions = data.row_dimensions().unwrap();
    let mut lines = Vec::new();
    for row in rows {
        let mut line = row.to_string();
        let dimension = dimensions.iter().find(|d| d.row == row - 1);
        if let Some(d) = dimension {
            if let Some(height) = d.height {
                line += &format!(" ht={height}");
            }
            if d.outline_level > 0 {
                line += &format!(" lvl={}", d.outline_level);
            }
            if d.hidden {
                line += " hidden";
            }
        }
        let mut cells = Vec::new();
        for column in 'A'..='F' {
            let cell = data.cell(&format!("{column}{row}")).unwrap();
            let mark = marks
                .iter()
                .find(|(_, style)| **style == *cell.style)
                .map_or('.', |(mark, _)| *mark);
            let content = match (&cell.formula, &cell.value) {
                (Some(formula), _) => format!("={formula}"),
                (None, Value::Number(number)) => number.to_string(),
                (None, Value::Text(text)) => text.clone(),
                (None, Value::Empty) if mark == '.' => continue,
                (None, Value::Empty) => String::new(),
                (None, other) => format!("{other:?}"),
            };
            cells.push(format!("{column}{row}={content}/{mark}"));
        }
        if cells.is_empty() && dimension.is_none() {
            continue;
        }
        lines.push(format!("{line}: {}", cells.join(" ")));
    }
    let merges: Vec<String> = data
        .merged_ranges()
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .collect();
    lines.push(format!("merges {}", merges.join(" ")));
    let validations: Vec<String> = data.validations().into_iter().map(|v| v.range).collect();
    lines.push(format!("validations {}", validations.join(" | ")));
    let formats: Vec<String> = data
        .conditional_formats()
        .into_iter()
        .map(|format| {
            let formula = match &format.rule {
                Rule::Expression { formula } => format!(" ={formula}"),
                _ => String::new(),
            };
            let stop = if format.stop_if_true { " stop" } else { "" };
            format!("{} #{}{stop}{formula}", format.range, format.priority)
        })
        .collect();
    lines.push(format!("formats {}", formats.join(" | ")));
    lines.join("\n")
}

type Case = (
    &'static str,
    &'static str,
    &'static str,
    CopyRowsOptions,
    RangeInclusive<u32>,
    &'static str,
);

const INSERT: CopyRowsOptions = CopyRowsOptions {
    insert: true,
    contents: true,
};
const OVERWRITE: CopyRowsOptions = CopyRowsOptions {
    insert: false,
    contents: true,
};
const FORMATS: CopyRowsOptions = CopyRowsOptions {
    insert: true,
    contents: false,
};
const PASTE_FORMATS: CopyRowsOptions = CopyRowsOptions {
    insert: false,
    contents: false,
};

#[test]
fn rows_are_copied_inserted_or_written_over_as_the_block_they_copy() {
    let cases: [Case; 10] = [
        (
            "the block below itself: heights, style, formulas as copies, the hidden row shown, \
             the cells below pushed down and their references followed, every object extended",
            "1:4",
            "6",
            INSERT,
            1..=11,
            concat!(
                "1 ht=24: A1=Item/h B1=Qty/h C1=Price/h D1=Total/h\n",
                "2: A2=Apples/. B2=3/. C2=1.5/n D2==B2*C2/n\n",
                "3 hidden: A3=Pears/. B3=5/. C3=2/n D3==B3*C3*$F$1/n\n",
                "4 ht=20 lvl=1: A4=Total/t B4=/t C4=/t D4==SUM(D2:D3)/t\n",
                "6 ht=24: A6=Item/h B6=Qty/h C6=Price/h D6=Total/h\n",
                "7: A7=Apples/. B7=3/. C7=1.5/n D7==B7*C7/n\n",
                "8: A8=Pears/. B8=5/. C8=2/n D8==B8*C8*$F$1/n\n",
                "9 ht=20 lvl=1: A9=Total/t B9=/t C9=/t D9==SUM(D7:D8)/t\n",
                "10: A10=below/. B10==D4/.\n",
                "11: A11=x/.\n",
                "merges A1:B1 A6:B6\n",
                "validations B2:B3 B7:B8\n",
                "formats D2:D3 D7:D8 #1 stop | D2:D3 D7:D8 #2 | A2:A3 A7:A8 #3 =$B2>3"
            ),
        ),
        (
            "the detail rows right under themselves: the areas that touch are one rectangle, the total \
             below is pushed down",
            "2:3",
            "4",
            INSERT,
            2..=9,
            concat!(
                "2: A2=Apples/. B2=3/. C2=1.5/n D2==B2*C2/n\n",
                "3 hidden: A3=Pears/. B3=5/. C3=2/n D3==B3*C3*$F$1/n\n",
                "4: A4=Apples/. B4=3/. C4=1.5/n D4==B4*C4/n\n",
                "5: A5=Pears/. B5=5/. C5=2/n D5==B5*C5*$F$1/n\n",
                "6 ht=20 lvl=1: A6=Total/t B6=/t C6=/t D6==SUM(D2:D3)/t\n",
                "8: A8=below/. B8==D6/.\n",
                "9: A9=x/.\n",
                "merges A1:B1\n",
                "validations B2:B5\n",
                "formats D2:D5 #1 stop | D2:D5 #2 | A2:A5 #3 =$B2>3"
            ),
        ),
        (
            "the detail rows above the rules without touching them: the first area is the copy, the corner \
             the formulas are written for",
            "2:3",
            "1",
            INSERT,
            1..=6,
            concat!(
                "1: A1=Apples/. B1=3/. C1=1.5/n D1==B1*C1/n\n",
                "2: A2=Pears/. B2=5/. C2=2/n D2==B2*C2*$F$3/n\n",
                "3 ht=24: A3=Item/h B3=Qty/h C3=Price/h D3=Total/h\n",
                "4: A4=Apples/. B4=3/. C4=1.5/n D4==B4*C4/n\n",
                "5 hidden: A5=Pears/. B5=5/. C5=2/n D5==B5*C5*$F$3/n\n",
                "6 ht=20 lvl=1: A6=Total/t B6=/t C6=/t D6==SUM(D4:D5)/t\n",
                "merges A3:B3\n",
                "validations B1:B2 B4:B5\n",
                "formats D1:D2 D4:D5 #1 stop | D1:D2 D4:D5 #2 | A1:A2 A4:A5 #3 =$B1>3"
            ),
        ),
        (
            "the detail rows above themselves: the rule's formula is written for its new first cell",
            "2:3",
            "2",
            INSERT,
            2..=6,
            concat!(
                "2: A2=Apples/. B2=3/. C2=1.5/n D2==B2*C2/n\n",
                "3: A3=Pears/. B3=5/. C3=2/n D3==B3*C3*$F$1/n\n",
                "4: A4=Apples/. B4=3/. C4=1.5/n D4==B4*C4/n\n",
                "5 hidden: A5=Pears/. B5=5/. C5=2/n D5==B5*C5*$F$1/n\n",
                "6 ht=20 lvl=1: A6=Total/t B6=/t C6=/t D6==SUM(D4:D5)/t\n",
                "merges A1:B1\n",
                "validations B2:B5\n",
                "formats D2:D5 #1 stop | D2:D5 #2 | A2:A5 #3 =$B2>3"
            ),
        ),
        (
            "written over rows that held other cells: whole rows replaced, nothing inserted, the \
             cells the source does not write emptied",
            "4",
            "6",
            OVERWRITE,
            4..=7,
            concat!(
                "4 ht=20 lvl=1: A4=Total/t B4=/t C4=/t D4==SUM(D2:D3)/t\n",
                "6 ht=20 lvl=1: A6=Total/t B6=/t C6=/t D6==SUM(D4:D5)/t\n",
                "7: A7=x/.\n",
                "merges A1:B1\n",
                "validations B2:B3\n",
                "formats D2:D3 #1 stop | D2:D3 #2 | A2:A3 #3 =$B2>3"
            ),
        ),
        (
            "the details written over rows 6 and 7: the rules that cover them cover the copies, \
             the hidden row shown",
            "2:3",
            "6",
            OVERWRITE,
            6..=7,
            concat!(
                "6: A6=Apples/. B6=3/. C6=1.5/n D6==B6*C6/n\n",
                "7: A7=Pears/. B7=5/. C7=2/n D7==B7*C7*$F$1/n\n",
                "merges A1:B1\n",
                "validations B2:B3 B6:B7\n",
                "formats D2:D3 D6:D7 #1 stop | D2:D3 D6:D7 #2 | A2:A3 A6:A7 #3 =$B2>3"
            ),
        ),
        (
            "a row written over the merged header: its merge goes with it, the rules take row 1 and \
             their formulas are written for it",
            "2",
            "1",
            OVERWRITE,
            1..=1,
            concat!(
                "1: A1=Apples/. B1=3/. C1=1.5/n D1==B1*C1/n\n",
                "merges \n",
                "validations B1:B3\n",
                "formats D1:D3 #1 stop | D1:D3 #2 | A1:A3 #3 =$B1>3"
            ),
        ),
        (
            "formats only over rows (Paste Formats): the values and formulas stay, the styles, heights and \
             outline come from the source, the row stays shown, a cell the source has none for keeps its value",
            "2:4",
            "6",
            PASTE_FORMATS,
            6..=9,
            concat!(
                "6: A6=below/. B6==D4/. C6=/n D6=/n\n",
                "7: A7=x/. C7=/n D7=/n\n",
                "8 ht=20 lvl=1: A8=/t B8=/t C8=/t D8=/t\n",
                "9: F9=1/.\n",
                "merges A1:B1\n",
                "validations B2:B3 B6:B7\n",
                "formats D2:D3 D6:D7 #1 stop | D2:D3 D6:D7 #2 | A2:A3 A6:A7 #3 =$B2>3"
            ),
        ),
        (
            "formats only from a row the sheet does not hold: the row's formats go, its values and formulas stay",
            "5",
            "4",
            PASTE_FORMATS,
            4..=4,
            concat!(
                "4: A4=Total/. D4==SUM(D2:D3)/.\n",
                "merges A1:B1\n",
                "validations B2:B3\n",
                "formats D2:D3 #1 stop | D2:D3 #2 | A2:A3 #3 =$B2>3"
            ),
        ),
        (
            "formats only: the styles, heights, merges and objects, no value and no formula",
            "1:4",
            "6",
            FORMATS,
            6..=9,
            concat!(
                "6 ht=24: A6=/h B6=/h C6=/h D6=/h\n",
                "7: C7=/n D7=/n\n",
                "8: C8=/n D8=/n\n",
                "9 ht=20 lvl=1: A9=/t B9=/t C9=/t D9=/t\n",
                "merges A1:B1 A6:B6\n",
                "validations B2:B3 B7:B8\n",
                "formats D2:D3 D7:D8 #1 stop | D2:D3 D7:D8 #2 | A2:A3 A7:A8 #3 =$B2>3"
            ),
        ),
    ];
    for (name, rows, to, options, shown, expected) in cases {
        let mut workbook = block();
        let marks = marks(&workbook);
        workbook
            .sheet_at_mut(0)
            .unwrap()
            .copy_rows(rows, to, options)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let saved = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
        assert_eq!(dump(&saved, shown, &marks), expected, "{name}");
    }
}

#[test]
fn a_rule_that_grew_into_the_new_rows_does_not_cover_a_copy_of_rows_it_never_covered() {
    let sheet = sheet(
        concat!(
            r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row>"#,
            r#"<row r="4"><c r="A4"><v>4</v></c></row>"#
        ),
        concat!(
            r#"<conditionalFormatting sqref="A1:A2"><cfRule type="expression" priority="1"><formula>$A1&gt;1</formula></cfRule></conditionalFormatting>"#,
            r#"<dataValidations count="1"><dataValidation type="whole" sqref="B1:B2"><formula1>0</formula1><formula2>5</formula2></dataValidation></dataValidations>"#
        ),
    );
    let ranges = |workbook: &Workbook| {
        let data = workbook.sheet_at(0).unwrap();
        (
            data.conditional_formats().remove(0).range,
            data.validations().remove(0).range,
        )
    };
    // Rows inserted right under a rule are in it (Excel's answer): the rule grows.
    let mut grown = workbook_with_sheet(&sheet);
    grown.sheet_at_mut(0).unwrap().insert_rows("3").unwrap();
    assert_eq!(ranges(&grown), ("A1:A3".to_owned(), "B1:B3".to_owned()));
    // A copy of row 4 there is not a row the rule covered: it stays out.
    let mut copied = workbook_with_sheet(&sheet);
    copied
        .sheet_at_mut(0)
        .unwrap()
        .copy_rows("4", "3", INSERT)
        .unwrap();
    assert_eq!(ranges(&copied), ("A1:A2".to_owned(), "B1:B2".to_owned()));
}

const EXTENDED: &str = concat!(
    r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" "#,
    r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" "#,
    r#"xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac" "#,
    r#"xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" "#,
    r#"xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main" mc:Ignorable="x14ac">"#,
    r#"<dimension ref="A1:C6"/><sheetData>"#,
    r#"<row r="1" spans="1:3" x14ac:dyDescent="0.25"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">A1*2</f><v>2</v></c></row>"#,
    r#"<row r="2" spans="1:3" x14ac:dyDescent="0.25"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>4</v></c></row>"#,
    r#"<row r="3" spans="1:3" x14ac:dyDescent="0.25"><c r="A3"><v>3</v></c><c r="B3"><f t="shared" si="0"/><v>6</v></c></row>"#,
    r#"<row r="5" spans="1:3"><c r="A5"><v>1</v></c><c r="C5"><f t="array" ref="C5:C6">A5:A6*3</f><v>3</v></c></row>"#,
    r#"<row r="6" spans="1:3"><c r="A6"><v>2</v></c><c r="C6"><v>6</v></c></row>"#,
    r#"</sheetData><extLst>"#,
    r#"<ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}"><x14:conditionalFormattings><x14:conditionalFormatting><x14:cfRule type="dataBar" priority="1" id="{A}"><x14:dataBar minLength="0" maxLength="100"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/></x14:dataBar></x14:cfRule><xm:sqref>A1:A2</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext>"#,
    r#"<ext uri="{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}"><x14:dataValidations count="2"><x14:dataValidation type="list"><x14:formula1><xm:f>Sheet1!$A$1:$A$3</xm:f></x14:formula1><xm:sqref>B1:B2</xm:sqref></x14:dataValidation><x14:dataValidation type="custom"><x14:formula1><xm:f>$A1&gt;0</xm:f></x14:formula1><xm:sqref>C1:C2</xm:sqref></x14:dataValidation></x14:dataValidations></ext>"#,
    r#"</extLst></worksheet>"#
);

fn saved_sheet(workbook: &Workbook) -> String {
    let parts = package_parts(&workbook.to_bytes().unwrap());
    String::from_utf8(parts["xl/worksheets/sheet1.xml"].clone()).unwrap()
}

/// A copy and what the sheet holds, and no longer holds, after it.
type Kept = (
    &'static str,
    &'static str,
    CopyRowsOptions,
    &'static [&'static str],
    &'static [&'static str],
);

#[test]
fn a_copy_keeps_the_xml_the_model_does_not_know_and_writes_what_follows_the_copy() {
    // (rows, to, options, what the sheet holds after, what it no longer holds)
    let cases: [Kept; 4] = [
        (
            "1:2",
            "8",
            INSERT,
            &[
                // The attributes of the row, its spans and Excel's own, as they were.
                r#"<row r="8" spans="1:3" x14ac:dyDescent="0.25"><c r="A8"><v>1</v></c><c r="B8"><f>A8*2</f><v>2</v></c></row>"#,
                r#"<row r="9" spans="1:3" x14ac:dyDescent="0.25"><c r="A9"><v>2</v></c><c r="B9"><f>A9*2</f><v>4</v></c></row>"#,
                // The group of the source stays one.
                r#"<c r="B1"><f t="shared" ref="B1:B3" si="0">A1*2</f>"#,
                r#"<c r="B3"><f t="shared" si="0"/>"#,
                // The extension list: the same rules, their cells added, the formula of a list kept
                // (in the `xm:f` inside `x14:formula1`).
                "<xm:sqref>A1:A2 A8:A9</xm:sqref>",
                "<xm:sqref>B1:B2 B8:B9</xm:sqref>",
                "<x14:formula1><xm:f>Sheet1!$A$1:$A$3</xm:f></x14:formula1>",
                r#"<dimension ref="A1:C9"/>"#,
            ],
            &[],
        ),
        (
            // Above itself: the rule moves down with its formula, the copy is its first area, and the
            // formula is written for the new first cell.
            "1:2",
            "1",
            INSERT,
            &[
                "<xm:sqref>C1:C4</xm:sqref>",
                "<x14:formula1><xm:f>$A1&gt;0</xm:f></x14:formula1>",
            ],
            &["$A3&gt;0"],
        ),
        (
            "5:6",
            "8",
            INSERT,
            // An array formula wholly inside the rows is copied with its range.
            &[
                r#"<c r="C8"><f t="array" ref="C8:C9">A8:A9*3</f><v>3</v></c>"#,
                r#"<c r="C5"><f t="array" ref="C5:C6">A5:A6*3</f>"#,
            ],
            &[],
        ),
        (
            // Written over a row of the group: the group becomes ordinary formulas, the rows
            // it had outside the rows overwritten included.
            "3",
            "2",
            OVERWRITE,
            &[
                r#"<c r="B1"><f>A1*2</f>"#,
                r#"<c r="B2"><f>A2*2</f>"#,
                r#"<c r="B3"><f>A3*2</f>"#,
            ],
            &[r#"t="shared""#],
        ),
    ];
    for (rows, to, options, holds, lacks) in cases {
        let mut workbook = workbook_with_sheet(EXTENDED);
        workbook
            .sheet_at_mut(0)
            .unwrap()
            .copy_rows(rows, to, options)
            .unwrap_or_else(|error| panic!("{rows} to {to}: {error}"));
        let text = saved_sheet(&workbook);
        for part in holds {
            assert!(text.contains(part), "{rows} to {to}: {part}\n{text}");
        }
        for part in lacks {
            assert!(!text.contains(part), "{rows} to {to}: {part}\n{text}");
        }
    }
}

#[test]
fn the_formulas_a_copy_writes_and_those_that_read_it_are_calculated() {
    let sheet = sheet(
        concat!(
            r#"<row r="1"><c r="A1"><v>2</v></c><c r="B1"><f>A1*2</f><v>4</v></c><c r="C1"><f>SUM(B1:B2)</f><v>14</v></c></row>"#,
            r#"<row r="2"><c r="A2"><v>5</v></c><c r="B2"><f>A2*2</f><v>10</v></c></row>"#
        ),
        "",
    );
    let mut workbook = workbook_with_sheet(&sheet);
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .copy_rows("1", "2", INSERT)
        .unwrap();
    let data = workbook.sheet_at(0).unwrap();
    let read = |cell: &str| {
        let cell = data.cell(cell).unwrap();
        (cell.formula.clone().unwrap_or_default(), cell.value)
    };
    // The copy, and the cell above it that now reads three rows.
    assert_eq!(read("B2"), ("A2*2".to_owned(), Value::Number(4.0)));
    assert_eq!(read("C2"), ("SUM(B2:B4)".to_owned(), Value::Number(14.0)));
    assert_eq!(read("C1"), ("SUM(B1:B3)".to_owned(), Value::Number(18.0)));
}

#[test]
fn a_copy_that_cannot_be_made_whole_is_refused_and_changes_nothing() {
    let rows = |cells: &str| sheet(cells, "");
    let with_merge = |merge: &str| {
        sheet(
            r#"<row r="2"><c r="A2"><v>1</v></c></row><row r="3"><c r="A3"><v>2</v></c></row><row r="7"><c r="A7"><v>3</v></c></row>"#,
            &format!(r#"<mergeCells count="1"><mergeCell ref="{merge}"/></mergeCells>"#),
        )
    };
    let array = rows(
        r#"<row r="1"><c r="A1"><v>1</v></c><c r="C1"><f t="array" ref="C1:C2">A1:A2*3</f><v>3</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="C2"><v>6</v></c></row><row r="4"><c r="A4"><v>4</v></c></row>"#,
    );
    let table = |kind: &str, bytes: &str, target: &str, part: &str| {
        with_related(
            &rows(
                r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="5"><c r="A5"><v>5</v></c></row>"#,
            ),
            kind,
            target,
            part,
            bytes,
        )
    };
    let (table_part, pivot_part) = (
        r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="T" displayName="T" ref="A1:B3"/>"#,
        r#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="P"><location ref="A1:B3"/></pivotTableDefinition>"#,
    );
    let cases: Vec<(&str, Workbook, &str, &str, CopyRowsOptions, &str)> = vec![
        (
            "to inside the rows copied",
            workbook_with_sheet(&with_merge("D1:D2")),
            "2:4",
            "3",
            INSERT,
            "row 3 is inside the rows 2:4 it copies",
        ),
        (
            "rows overwritten that overlap the rows copied",
            workbook_with_sheet(&with_merge("D1:D2")),
            "2:4",
            "4",
            OVERWRITE,
            "rows 4:6 to overwrite overlap the rows 2:4 it copies",
        ),
        (
            "rows past the last row",
            workbook_with_sheet(&with_merge("D1:D2")),
            "2:3",
            "1048576",
            OVERWRITE,
            "rows 1048576..1048577 are outside the sheet",
        ),
        (
            "source rows the insertion pushes off the sheet",
            workbook_with_sheet(&with_merge("D1:D2")),
            "1048575:1048576",
            "5",
            INSERT,
            "the rows 1048575:1048576 would move off the sheet when the copy is inserted before row 5",
        ),
        (
            "a merge across the edge of the rows copied",
            workbook_with_sheet(&with_merge("A3:A4")),
            "2:3",
            "9",
            INSERT,
            "the merged range A3:A4 crosses the edge of the rows 2:3",
        ),
        (
            "a merge across the edge of the rows overwritten",
            workbook_with_sheet(&with_merge("A7:A8")),
            "2",
            "8",
            OVERWRITE,
            "the merged range A7:A8 crosses the edge of the rows 8 the copy takes",
        ),
        (
            "an array formula across the edge of the rows copied",
            workbook_with_sheet(&array),
            "1",
            "6",
            INSERT,
            "the array formula of C1 (C1:C2) crosses the edge of the rows 1",
        ),
        (
            "rows overwritten that cut an array formula",
            workbook_with_sheet(&array),
            "4",
            "2",
            OVERWRITE,
            "the rows 2 to overwrite cut the array formula of C1 (C1:C2)",
        ),
        (
            "an insertion that cuts an array formula (insert_rows refuses it)",
            workbook_with_sheet(&array),
            "4",
            "2",
            INSERT,
            "cannot copy rows in \"Sheet1\": rows 2:2 cut the array formula in C1:C2",
        ),
        (
            "a data table in the rows copied",
            workbook_with_sheet(&rows(
                r#"<row r="1"><c r="A1"><f t="dataTable" ref="A1:A2" dt2D="0" dtr="0" r1="B1"/><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row>"#,
            )),
            "1:2",
            "5",
            INSERT,
            "hold the data table of A1 (A1:A2)",
        ),
        (
            "the header of a table overwritten",
            table(
                rel_types::TABLE,
                table_part,
                "../tables/table1.xml",
                "/xl/tables/table1.xml",
            ),
            "5",
            "1",
            OVERWRITE,
            "the rows 1 to overwrite hold the header of the table T",
        ),
        (
            "rows that meet a pivot table",
            table(
                rel_types::PIVOT_TABLE,
                pivot_part,
                "../pivotTables/pivotTable1.xml",
                "/xl/pivotTables/pivotTable1.xml",
            ),
            "2",
            "9",
            INSERT,
            "the rows 2 meet the pivot table P (A1:B3)",
        ),
    ];
    for (case, mut workbook, rows, to, options, message) in cases {
        let before = workbook.to_bytes().unwrap();
        let error = workbook
            .sheet_at_mut(0)
            .unwrap()
            .copy_rows(rows, to, options)
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{case}: {error}");
        assert_eq!(
            workbook.to_bytes().unwrap(),
            before,
            "{case}: nothing changed"
        );
    }
    // `to` is one row.
    let mut workbook = workbook_with_sheet(&with_merge("D1:D2"));
    for to in ["C", "4:5", "0"] {
        let result = workbook.sheet_at_mut(0).unwrap().copy_rows("2", to, INSERT);
        assert!(result.is_err(), "to {to}");
    }
}
