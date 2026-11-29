//! A chart whose references carry no cache (openpyxl writes none) is drawn
//! from the cells they name as the cached one is, and saved as it was.

use oxoffice_render_test::pdf::Pdf;
use oxoffice_xlsx::{NameOptions, NameScope, RenderOptions, Workbook};

use crate::support::{corpus_bytes, package_parts, zip_of};

const CHART: &str = "xl/charts/chart1.xml";
const QUARTERS: &str = "Budget!$B$3:$E$3";

/// `budget` with the caches of its chart taken out, and each `(from, to)`
/// written into the chart.
fn budget_without_caches(edits: &[(&str, &str)]) -> Vec<u8> {
    let mut parts = package_parts(&corpus_bytes("authored/budget.xlsx"));
    let mut chart = String::from_utf8(parts[CHART].clone()).unwrap();
    for cache in ["strCache", "numCache"] {
        let start = chart.find(&format!("<c:{cache}>")).unwrap();
        let end = chart.find(&format!("</c:{cache}>")).unwrap() + cache.len() + 5;
        chart.replace_range(start..end, "");
    }
    for (from, to) in edits {
        assert!(chart.contains(from), "the chart holds {from}");
        chart = chart.replace(from, to);
    }
    parts.insert(CHART.to_owned(), chart.into_bytes());
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    zip_of(&entries)
}

/// What a render of the workbook draws, and says.
fn rendered(workbook: &Workbook) -> (String, Vec<String>) {
    let options = RenderOptions::default().with_bundled_fonts_only(true);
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

type Case = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    Option<NameScope<'static>>,
);

fn open(bytes: &[u8]) -> Workbook {
    Workbook::from_bytes(bytes).unwrap()
}

#[test]
fn a_chart_without_caches_is_drawn_from_the_cells_its_references_name() {
    // The chart as Excel wrote it, with its caches: the drawing to equal.
    let expected = rendered(&open(&corpus_bytes("authored/budget.xlsx")));
    assert!(expected.0.contains("Q1|Q2|Q3|Q4|0|50000|100000"));
    let quarters = |formula: &'static str| vec![(QUARTERS, formula)];
    // What each case writes into the chart, and the name it defines.
    let cases: Vec<Case> = vec![
        ("references as written", quarters(QUARTERS), None),
        (
            "a union of two areas",
            quarters("(Budget!$B$3:$C$3,Budget!$D$3:$E$3)"),
            None,
        ),
        (
            "a quoted sheet, relative cells",
            quarters("'Budget'!B3:E3"),
            None,
        ),
        (
            "a name of the workbook",
            quarters("[0]!Quarters"),
            Some(NameScope::Workbook),
        ),
        (
            "a name of the sheet",
            quarters("Budget!Quarters"),
            Some(NameScope::Sheet("Budget")),
        ),
        // openpyxl writes `numRef` for every category, text ones included.
        (
            "categories in a numeric reference",
            vec![
                ("<c:cat><c:strRef>", "<c:cat><c:numRef>"),
                ("</c:strRef></c:cat>", "</c:numRef></c:cat>"),
            ],
            None,
        ),
    ];
    for (what, edits, name) in cases {
        let mut workbook = open(&budget_without_caches(&edits));
        if let Some(scope) = name {
            let options = NameOptions::default();
            workbook
                .define_name("Quarters", QUARTERS, scope, options)
                .unwrap();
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
    ] {
        let workbook = open(&budget_without_caches(&[(QUARTERS, formula)]));
        let (text, messages) = rendered(&workbook);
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
fn a_chart_without_caches_is_saved_without_caches_after_a_render_and_an_edit() {
    let bytes = budget_without_caches(&[]);
    let mut workbook = open(&bytes);
    rendered(&workbook);
    workbook
        .sheet_mut("Budget")
        .unwrap()
        .set_value("B3", "Spring")
        .unwrap();
    let saved = package_parts(&workbook.to_bytes().unwrap());
    assert_eq!(saved[CHART], package_parts(&bytes)[CHART]);
    assert!(!String::from_utf8_lossy(&saved[CHART]).contains("Cache"));
}
