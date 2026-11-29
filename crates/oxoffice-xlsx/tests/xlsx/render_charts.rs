//! A chart whose references carry no cache (openpyxl writes none) is drawn
//! from the cells they name, as the cached chart is. `budget` is the model:
//! its chart reads `Budget!$B$3:$E$3` (Q1 to Q4) and `Budget!$B$12:$E$12`.

use oxoffice_render_test::pdf::Pdf;
use oxoffice_xlsx::{NameOptions, NameScope, PageModel, RenderOptions, Workbook};

use crate::support::{corpus_bytes, package_parts, zip_of};

const CHART: &str = "xl/charts/chart1.xml";
const SHEET: &str = "xl/worksheets/sheet1.xml";
const QUARTERS: &str = "Budget!$B$3:$E$3";
const TOTALS: &str = "Budget!$B$12:$E$12";

/// What a case writes into a part of the package: part, from, to.
type Edit = (&'static str, &'static str, &'static str);

/// The chart plots hidden cells too.
const EVERY_CELL: Edit = (
    CHART,
    r#"<c:plotVisOnly val="1"/>"#,
    r#"<c:plotVisOnly val="0"/>"#,
);

/// What a case does to the workbook once it is open.
enum Setup {
    Nothing,
    Name(NameScope<'static>),
    Rename(&'static str),
}

/// `budget` with the caches of its chart taken out, and the edits made.
fn budget_without_caches(edits: &[Edit]) -> Workbook {
    let mut parts = package_parts(&corpus_bytes("authored/budget.xlsx"));
    let mut chart = String::from_utf8(parts[CHART].clone()).unwrap();
    for cache in ["strCache", "numCache"] {
        let start = chart.find(&format!("<c:{cache}>")).unwrap();
        let end = chart.find(&format!("</c:{cache}>")).unwrap() + cache.len() + 5;
        chart.replace_range(start..end, "");
    }
    parts.insert(CHART.to_owned(), chart.into_bytes());
    for (part, from, to) in edits {
        let text = String::from_utf8(parts[*part].clone()).unwrap();
        assert!(text.contains(from), "{part} holds {from}");
        parts.insert((*part).to_owned(), text.replace(from, to).into_bytes());
    }
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

/// What a render of the workbook draws, and says.
fn rendered(workbook: &Workbook) -> (String, Vec<String>) {
    // The Mac's pages, the model the chart sits on: on Windows' narrower columns the chart straddles
    // a page break and its label is drawn on both pages.
    let options = RenderOptions::default()
        .with_bundled_fonts_only(true)
        .with_excel(PageModel::Mac);
    let (pdf, diagnostics) = workbook.to_pdf_with_diagnostics(&[], &options).unwrap();
    let pdf = Pdf::read(&pdf);
    let text = (0..pdf.page_count())
        .flat_map(|page| pdf.drawn(page))
        .map(|piece| piece.text)
        .collect::<Vec<_>>()
        .join("|");
    let messages = diagnostics.into_iter().map(|d| d.message).collect();
    (text, messages)
}

fn count(text: &str, label: &str) -> usize {
    text.split('|').filter(|piece| *piece == label).count()
}

fn categories(formula: &'static str) -> Edit {
    (CHART, QUARTERS, formula)
}

#[test]
fn a_chart_without_caches_is_drawn_from_the_cells_its_references_name() {
    // The chart as Excel wrote it, with its caches: the drawing to equal.
    let expected = rendered(&Workbook::from_bytes(&corpus_bytes("authored/budget.xlsx")).unwrap());
    assert!(expected.0.contains("Q1|Q2|Q3|Q4|0|50000|100000"));
    let cases: Vec<(&str, Vec<Edit>, Setup)> = vec![
        ("references as written", vec![], Setup::Nothing),
        (
            "a union of two areas",
            vec![categories("(Budget!$B$3:$C$3,Budget!$D$3:$E$3)")],
            Setup::Nothing,
        ),
        (
            "a quoted sheet, relative cells",
            vec![categories("'Budget'!B3:E3")],
            Setup::Nothing,
        ),
        (
            "a name of the workbook",
            vec![categories("[0]!Quarters")],
            Setup::Name(NameScope::Workbook),
        ),
        (
            "a name of the sheet",
            vec![categories("Budget!Quarters")],
            Setup::Name(NameScope::Sheet("Budget")),
        ),
        // openpyxl writes `numRef` for every category, text ones included.
        (
            "categories in a numeric reference",
            vec![
                (CHART, "<c:cat><c:strRef>", "<c:cat><c:numRef>"),
                (CHART, "</c:strRef></c:cat>", "</c:numRef></c:cat>"),
            ],
            Setup::Nothing,
        ),
        // The rename rewrites the references to `'O''Brien'!$B$3:$E$3`.
        (
            "a sheet name with a quote",
            vec![],
            Setup::Rename("O'Brien"),
        ),
    ];
    for (what, edits, setup) in cases {
        let mut workbook = budget_without_caches(&edits);
        match setup {
            Setup::Nothing => {}
            Setup::Name(scope) => workbook
                .define_name("Quarters", QUARTERS, scope, NameOptions::default())
                .unwrap(),
            Setup::Rename(name) => workbook.rename_sheet("Budget", name).unwrap(),
        }
        assert_eq!(rendered(&workbook), expected, "{what}");
    }
}

#[test]
fn a_chart_whose_cells_cannot_be_read_is_a_placeholder_naming_the_reference() {
    for (what, formula) in [
        ("a sheet that is not in the workbook", "Gone!$B$3:$E$3"),
        ("a sheet of another workbook", "[1]Budget!$B$3:$E$3"),
        ("a formula that computes", "SUM(Budget!$B$3:$E$3)"),
        ("a name that is not defined", "[0]!Nothing"),
        (
            "more cells than a chart is drawn from",
            "Budget!$B$3:$E$30000",
        ),
    ] {
        let (text, messages) = rendered(&budget_without_caches(&[categories(formula)]));
        assert!(text.contains("Unsupported chart"), "{what}");
        assert!(
            messages
                .iter()
                .any(|m| m.contains("cannot be drawn") && m.contains(formula)),
            "{what}: {messages:?}"
        );
    }
}

#[test]
fn a_chart_leaves_out_the_hidden_rows_and_columns_unless_it_plots_them() {
    // Column C (Q2) hidden; or the categories down column A and the totals
    // down column B, with row 5 (Rent) hidden.
    let column_c = (
        SHEET,
        r#"<col min="2" max="6" width="14.7109375" customWidth="1"/>"#,
        r#"<col min="2" max="2" width="14.7109375" customWidth="1"/><col min="3" max="3" width="14.7109375" hidden="1" customWidth="1"/><col min="4" max="6" width="14.7109375" customWidth="1"/>"#,
    );
    let row_5 = [
        categories("Budget!$A$4:$A$7"),
        (CHART, TOTALS, "Budget!$B$4:$B$7"),
        (SHEET, r#"<row r="5" "#, r#"<row r="5" hidden="1" "#),
    ];
    for (what, edits, label, drawn) in [
        ("a hidden column", vec![column_c], "Q2", 0),
        (
            "a hidden column, every cell plotted",
            vec![column_c, EVERY_CELL],
            "Q2",
            1,
        ),
        ("a hidden row", row_5.to_vec(), "Rent", 0),
        (
            "a hidden row, every cell plotted",
            [row_5.to_vec(), vec![EVERY_CELL]].concat(),
            "Rent",
            1,
        ),
    ] {
        let (text, _) = rendered(&budget_without_caches(&edits));
        // Hidden cells are not printed: the label can only come from the chart.
        assert_eq!(count(&text, label), drawn, "{what}");
    }
}

#[test]
fn a_whole_row_or_column_past_the_data_names_no_cell() {
    // The last column (K, hidden: the chart plots every cell) and the last
    // row of the data each hold a label.
    for (formula, label, printed) in [
        ("Budget!$Z:$Z", "EdgeCol", 0),
        ("Budget!$500:$500", "Edge", 1),
    ] {
        let mut workbook = budget_without_caches(&[categories(formula), EVERY_CELL]);
        let mut sheet = workbook.sheet_mut("Budget").unwrap();
        sheet.set_value("K5", "EdgeCol").unwrap();
        sheet.set_value("B20", "Edge").unwrap();
        let (text, _) = rendered(&workbook);
        assert_eq!(count(&text, label), printed, "{formula}");
    }
    // Inside the data, a whole column is its cells.
    let (text, _) = rendered(&budget_without_caches(&[categories("Budget!$B:$B")]));
    assert!(!text.contains("Unsupported chart"));
}
