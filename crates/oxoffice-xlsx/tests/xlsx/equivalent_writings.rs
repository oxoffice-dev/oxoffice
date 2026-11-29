//! Equivalent writings of a workbook give the same result: open, the
//! sheets, their page setup, every cell read (value, formula, displayed text,
//! style), merges and comments, a save, and every typed part written again by
//! its writers (`specs/2026-11-25-equivalent-xml-writings.md`).

use oxoffice_xlsx::{HeaderFooterPatch, Orientation, PageSetupPatch, Workbook};
use oxoffice_xml_test::harness::{Input, Outcome, attempt, check_writings};

use crate::support::{corpus_root, corpus_workbooks, package_through_writers};

fn every_copy() -> bool {
    std::env::var("OXOFFICE_WORKFLOWS").is_ok_and(|value| value == "full")
}

/// Every producer's `review`, and the Strict copy; every workbook with
/// `OXOFFICE_WORKFLOWS=full`.
fn inputs() -> Vec<Input> {
    corpus_workbooks()
        .into_iter()
        .filter(|file| {
            every_copy()
                || file.path.ends_with("/review.xlsx")
                || file.path.ends_with("/strict.xlsx")
        })
        .map(|file| (file.path.clone(), file.bytes()))
        .collect()
}

fn open(bytes: &[u8]) -> Result<Workbook, String> {
    Workbook::from_bytes(bytes).map_err(|error| error.to_string())
}

fn save(bytes: &[u8]) -> Result<Vec<u8>, String> {
    open(bytes)?.to_bytes().map_err(|error| error.to_string())
}

/// A sheet added, and the widths, heights, panes, grid lines, tab colour, page
/// setup, headers and footers, print area and titles of the first sheet set,
/// the new sheet the one the workbook opens on.
fn edited(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut workbook = open(bytes)?;
    let error = |error: oxoffice_xlsx::Error| error.to_string();
    workbook.add_sheet("Added").map_err(error)?;
    let mut sheet = workbook.sheet_at_mut(0).ok_or("no sheet")?;
    if sheet.set_column_width("B:C", 20.0).is_err() {
        return Err("the first sheet takes no width".to_owned());
    }
    sheet.set_row_height("2:3", 30.0).map_err(error)?;
    sheet.freeze_panes(Some("B2")).map_err(error)?;
    sheet.set_show_gridlines(false).map_err(error)?;
    sheet.set_tab_color(Some("1F77B4")).map_err(error)?;
    sheet
        .set_page_setup(&PageSetupPatch {
            paper_size: Some(9),
            orientation: Some(Orientation::Landscape),
            fit_to_width: Some(1),
            fit_to_height: Some(0),
            header_footer: HeaderFooterPatch {
                odd_header: Some("&CReport".to_owned()),
                odd_footer: Some("&RPage &P of &N".to_owned()),
                different_first: Some(true),
                ..HeaderFooterPatch::default()
            },
            ..PageSetupPatch::default()
        })
        .map_err(error)?;
    sheet.set_print_area(Some("A1:C10")).map_err(error)?;
    sheet
        .set_print_titles(Some("1:1"), Some("A:A"))
        .map_err(error)?;
    workbook.set_active_sheet("Added").map_err(error)?;
    workbook.to_bytes().map_err(error)
}

fn run(bytes: &[u8]) -> Outcome {
    let mut outcome = Outcome::default();
    let opened = attempt(|| open(bytes));
    outcome.step(
        "open",
        opened.as_ref().map(|_| String::new()).map_err(Clone::clone),
    );
    let Ok(workbook) = opened else { return outcome };
    let sheets = workbook
        .sheets()
        .map(|sheet| format!("{} {:?} {:?}", sheet.name(), sheet.state(), sheet.kind()));
    outcome.step(
        "sheets",
        Ok(format!(
            "{:?} {:?}",
            workbook.date_system(),
            sheets.collect::<Vec<_>>()
        )),
    );
    let setups = workbook
        .sheets()
        .map(|sheet| sheet.page_setup().map(|setup| format!("{setup:?}")))
        .collect::<Result<Vec<_>, _>>();
    outcome.step(
        "page setup",
        setups
            .map(|setups| setups.join("\n"))
            .map_err(|e| e.to_string()),
    );
    let cells = workbook
        .sheets()
        .map(|sheet| {
            let used = sheet.used_range()?;
            let cells = match used {
                Some(used) => sheet.cells(&used.to_string())?,
                None => Vec::new(),
            };
            Ok(format!(
                "{used:?} {cells:?} {:?} {:?}",
                sheet.merged_ranges()?,
                sheet.comments()?
            ))
        })
        .collect::<Result<Vec<_>, oxoffice_xlsx::Error>>();
    outcome.step(
        "cells",
        cells
            .map(|cells| cells.join("\n"))
            .map_err(|e| e.to_string()),
    );
    outcome.saving(
        "save",
        &attempt(|| save(bytes).map(|saved| (saved, String::new()))),
    );
    outcome.saving(
        "edit",
        &attempt(|| edited(bytes).map(|saved| (saved, String::new()))),
    );
    let written =
        attempt(|| package_through_writers(bytes).map(|(saved, count)| (saved, count.to_string())));
    outcome.saving("writers", &written);
    outcome
}

#[test]
fn every_equivalent_writing_of_a_workbook_gives_the_same_result() {
    check_writings(
        &corpus_root().join("writings-known.toml"),
        inputs(),
        every_copy(),
        &run,
        &save,
    );
}
