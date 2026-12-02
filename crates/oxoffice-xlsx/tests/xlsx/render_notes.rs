//! A sheet whose page setup prints its comments (`cellComments`): `atEnd`
//! lists them on pages after the sheet's own, `asDisplayed` names the shown
//! notes it does not draw, `none` prints nothing. See
//! `specs/2026-11-28-xlsx-render.md` (piece 4, the notes pages).

use oxoffice_layout::LayoutResult;
use oxoffice_render_test::pdf::Pdf;
use oxoffice_xlsx::{PageSetupPatch, RenderOptions, Workbook};

use crate::support::{edited, package_parts, zip_of};

fn options() -> RenderOptions {
    RenderOptions::default().with_bundled_fonts_only(true)
}

/// Two notes, `C3` written before `A1`, on an A4 sheet, with a value in each
/// of the two cells or none; the package parts edited by `edit`.
fn notes_workbook(values: bool, edit: impl Fn(&str, String) -> String) -> Workbook {
    let mut workbook = Workbook::new();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        if values {
            sheet.set_value("A1", "price").unwrap();
            sheet.set_value("C3", "quantity").unwrap();
        }
        sheet.add_note("C3", "Dana", "second note").unwrap();
        sheet
            .add_note("A1", "Reviewer", "check the price against the quote")
            .unwrap();
        sheet
            .set_page_setup(&PageSetupPatch {
                paper_size: Some(9),
                ..PageSetupPatch::default()
            })
            .unwrap();
    }
    let bytes = workbook.to_bytes().unwrap();
    let edited: Vec<(String, Vec<u8>)> = package_parts(&bytes)
        .into_iter()
        .map(|(name, data)| {
            let text = edit(&name, String::from_utf8(data).unwrap());
            (name, text.into_bytes())
        })
        .collect();
    let entries: Vec<(&str, &[u8])> = edited
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

fn two_notes(edit: impl Fn(&str, String) -> String) -> Workbook {
    notes_workbook(true, edit)
}

/// The text a PDF draws on one page, one string.
fn page_text(layout: &LayoutResult, page: usize) -> String {
    let pdf = Pdf::read(&oxoffice_pdf::render_to_pdf_checked(layout).unwrap());
    pdf.drawn(page)
        .iter()
        .map(|piece| piece.text.as_str())
        .collect::<Vec<_>>()
        .join("|")
}

fn told(layout: &LayoutResult) -> Vec<&str> {
    layout
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect()
}

const LISTED: &str = "Cell: A1|Comment: Reviewer:|check the price against the quote|Cell: C3|Comment: Dana:|second note";
const LISTED_A1: &str = "Cell: A1|Comment: Reviewer:|check the price against the quote";

/// A print area on the sheet, as the workbook part says it.
fn with_area(area: &'static str) -> impl Fn(&str, String) -> String {
    move |name, text| {
        match name {
        "xl/workbook.xml" => text.replace(
            "</sheets>",
            &format!(
                "</sheets><definedNames><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">{area}</definedName></definedNames>"
            ),
        ),
        _ => text,
    }
    }
}

#[test]
fn the_comments_setting_decides_what_a_sheet_prints_of_its_notes() {
    // (setting, notes shown on the sheet, print area, pages, the notes page,
    // what is said of notes)
    let one_shown =
        "sheet Sheet1: the page setup prints notes as displayed and 1 shown note is not drawn";
    let two_shown =
        "sheet Sheet1: the page setup prints notes as displayed and 2 shown notes are not drawn";
    let cases = [
        ("none", false, None, 1, None, None),
        ("atEnd", false, None, 2, Some(LISTED), None),
        ("asDisplayed", false, None, 1, None, None),
        ("asDisplayed", true, None, 1, None, Some(two_shown)),
        // Shown or not, a note listed at the end is listed.
        ("atEnd", true, None, 2, Some(LISTED), None),
        // A note of a cell the sheet does not print is left out, silently.
        (
            "atEnd",
            false,
            Some("Sheet1!$A$1:$B$2"),
            2,
            Some(LISTED_A1),
            None,
        ),
        ("atEnd", false, Some("Sheet1!$E$5:$F$6"), 1, None, None),
        (
            "asDisplayed",
            true,
            Some("Sheet1!$A$1:$B$2"),
            1,
            None,
            Some(one_shown),
        ),
    ];
    for (value, shown, area, pages, listed, said) in cases {
        let setting = move |name: &str, text: String| match name {
            "xl/worksheets/sheet1.xml" => text.replace(
                "<pageSetup ",
                &format!("<pageSetup cellComments=\"{value}\" "),
            ),
            "xl/drawings/vmlDrawing1.vml" if shown => {
                text.replace("visibility:hidden", "visibility:visible")
            }
            _ => text,
        };
        let layout = two_notes(|name, text| {
            let text = setting(name, text);
            match area {
                Some(area) => with_area(area)(name, text),
                None => text,
            }
        })
        .render_layout(&[], &options())
        .unwrap();
        let case = format!("{value}, shown {shown}, area {area:?}");
        assert_eq!(layout.pages.len(), pages, "{case}");
        if let Some(listed) = listed {
            assert_eq!(page_text(&layout, 1), listed, "{case}");
            assert!(!page_text(&layout, 0).contains("Cell:"), "{case}");
        }
        assert_eq!(
            told(&layout)
                .into_iter()
                .filter(|message| message.contains("note"))
                .collect::<Vec<_>>(),
            said.into_iter().collect::<Vec<_>>(),
            "{case}"
        );
    }
}

#[test]
fn a_thread_google_sheets_saved_as_a_note_prints_as_the_note_excel_has() {
    let layout = two_notes(|name, text| match name {
        "xl/worksheets/sheet1.xml" => {
            text.replace("<pageSetup ", "<pageSetup cellComments=\"atEnd\" ")
        }
        "xl/comments1.xml" => text.replace(
            "second note",
            "======\nJane Doe    (2026-12-02 15:15:40)\nsecond note",
        ),
        _ => text,
    })
    .render_layout(&[], &options())
    .unwrap();
    let text = page_text(&layout, 1);
    assert!(
        text.contains("Comment: Dana:|======|Jane Doe"),
        "the note, its author and its text as they are: {text}"
    );
}

#[test]
fn a_sheet_that_holds_only_notes_prints_them_at_the_end() {
    let layout = notes_workbook(false, |name, text| match name {
        "xl/worksheets/sheet1.xml" => {
            text.replace("<pageSetup ", "<pageSetup cellComments=\"atEnd\" ")
        }
        _ => text,
    })
    .render_layout(&[], &options())
    .unwrap();
    assert_eq!(layout.pages.len(), 1);
    assert_eq!(page_text(&layout, 0), LISTED);
    assert!(
        !told(&layout)
            .iter()
            .any(|message| message.contains("nothing to print")),
        "{:?}",
        told(&layout)
    );
}

#[test]
fn the_notes_pages_have_the_sheets_paper_header_and_footer_and_count_in_the_export() {
    let workbook = two_notes(|name, text| {
        match name {
        "xl/worksheets/sheet1.xml" => text
            .replace("<pageSetup ", "<pageSetup cellComments=\"atEnd\" ")
            .replace(
                "<legacyDrawing",
                "<headerFooter><oddHeader>&amp;L&amp;A</oddHeader><oddFooter>&amp;CPage &amp;P of &amp;N</oddFooter></headerFooter><legacyDrawing",
            ),
        _ => text,
    }
    });
    let layout = workbook.render_layout(&[], &options()).unwrap();
    assert_eq!(layout.pages.len(), 2);
    assert_eq!(layout.pages[1].width, layout.pages[0].width);
    assert_eq!(layout.pages[1].height, layout.pages[0].height);
    let notes = page_text(&layout, 1);
    assert!(notes.contains("Sheet1|"), "{notes}");
    assert!(notes.contains("Page 2 of 2"), "{notes}");
    assert!(page_text(&layout, 0).contains("Page 1 of 2"));
}

#[test]
fn a_thread_is_listed_once_with_its_replies_and_a_long_note_keeps_every_word_over_its_pages() {
    let threads = edited(
        "excel/threads.xlsx",
        "xl/worksheets/sheet1.xml",
        &[(
            "<legacyDrawing",
            "<pageSetup cellComments=\"atEnd\"/><legacyDrawing",
        )],
    );
    let layout = threads.render_layout(&[], &options()).unwrap();
    let text = page_text(&layout, layout.pages.len() - 1);
    // C3 is a thread of three comments and has its note copy besides.
    let thread = "Cell: C3|Comment: Corpus Author:|The dates should follow the delivery calendar.|Reply: Corpus Author:|Agreed, I will align them with the supplier.|Reply: Corpus Author:|Done, see the updated list.";
    assert!(text.contains(thread), "{text}");
    assert_eq!(text.matches("Cell: C3").count(), 1, "{text}");
    // A note keeps the author the file names.
    assert!(text.contains("Cell: E5|Comment: Reviewer:|"), "{text}");
    // A long note is cut at the page's end and goes on, every line kept.
    let words: Vec<String> = (0..2000).map(|n| format!("w{n}")).collect();
    let long = two_notes(|name, text| match name {
        "xl/worksheets/sheet1.xml" => {
            text.replace("<pageSetup ", "<pageSetup cellComments=\"atEnd\" ")
        }
        "xl/comments1.xml" => text.replace("second note", &words.join(" ")),
        _ => text,
    });
    let layout = long.render_layout(&[], &options()).unwrap();
    assert!(layout.pages.len() > 3, "{} pages", layout.pages.len());
    let pdf = Pdf::read(&oxoffice_pdf::render_to_pdf_checked(&layout).unwrap());
    let listed: Vec<String> = (1..layout.pages.len())
        .flat_map(|page| pdf.drawn(page))
        .flat_map(|piece| {
            piece
                .text
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|word| {
            word.len() > 1 && word.starts_with('w') && word[1..].bytes().all(|b| b.is_ascii_digit())
        })
        .collect();
    assert_eq!(listed, words);
}
