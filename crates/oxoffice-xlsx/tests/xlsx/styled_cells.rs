//! Cells the sheet writes with a style and no value (a bordered empty table
//! body): `cells` leaves them out, `cells_including_styled` lists them, and
//! the used range that holds them is a second reading next to `used_range`.
//! A styled row or column is not a cell.

use oxoffice_xlsx::{Clear, Fill, StylePatch, Workbook};

fn patch(configure: impl FnOnce(&mut StylePatch)) -> StylePatch {
    let mut patch = StylePatch::default();
    configure(&mut patch);
    patch
}

/// A header, an empty bordered body under it, and a filled cell far away.
fn table() -> Workbook {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .write("A1", vec![vec!["Name".into(), "Qty".into()]])
        .unwrap();
    sheet
        .set_style("A1:B1", &patch(|style| style.bold = Some(true)))
        .unwrap();
    let body = patch(|style| {
        style.border = Some("thin".into());
        style.fill = Some("F2F2F2".into());
    });
    sheet.set_style("A2:B4", &body).unwrap();
    let fill = patch(|style| style.fill = Some("FFFF00".into()));
    sheet.set_style("Z50", &fill).unwrap();
    workbook
}

fn addresses(cells: &[oxoffice_xlsx::Cell]) -> String {
    let at: Vec<String> = cells.iter().map(|cell| cell.address.to_string()).collect();
    at.join(" ")
}

#[test]
fn a_styled_cell_without_a_value_is_listed_only_when_asked() {
    let workbook = table();
    let sheet = workbook.sheet_at(0).unwrap();
    let body = "A1 B1 A2 B2 A3 B3 A4 B4";
    for (range, values, styled) in [
        ("A1:Z50", "A1 B1", "A1 B1 A2 B2 A3 B3 A4 B4 Z50"),
        ("A2:B4", "", "A2 B2 A3 B3 A4 B4"),
        ("B3", "", "B3"),
        // Whole columns and rows are clipped to the used range, the second
        // reading when styled cells are asked for.
        ("A:B", "A1 B1", body),
        ("2:3", "", "A2 B2 A3 B3"),
        ("D:D", "", ""),
    ] {
        assert_eq!(
            (
                addresses(&sheet.cells(range).unwrap()),
                addresses(&sheet.cells_including_styled(range).unwrap())
            ),
            (values.to_owned(), styled.to_owned()),
            "{range}"
        );
    }
}

#[test]
fn the_used_range_keeps_its_meaning_next_to_the_one_with_styles() {
    let mut workbook = table();
    let range = |workbook: &Workbook| {
        let sheet = workbook.sheet_at(0).unwrap();
        (
            sheet.used_range().unwrap().map(|range| range.to_string()),
            sheet
                .used_range_including_styled()
                .unwrap()
                .map(|range| range.to_string()),
        )
    };
    assert_eq!(
        range(&workbook),
        (Some("A1:B1".into()), Some("A1:Z50".into()))
    );
    // An edit is read again: no styled cell left past the header.
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .clear("A2:Z50", Clear::Formats)
        .unwrap();
    assert_eq!(
        range(&workbook),
        (Some("A1:B1".into()), Some("A1:B1".into()))
    );
    assert_eq!(
        range(&Workbook::new()),
        (None, None),
        "a sheet that holds nothing has no range of either kind"
    );
}

#[test]
fn a_styled_row_or_column_shows_in_the_dimensions_not_in_the_cells() {
    for (whole, column, row) in [("AB:AB", Some((27, 27)), None), ("60:60", None, Some(59))] {
        let mut workbook = Workbook::new();
        let fill = patch(|style| style.fill = Some("FFFF00".into()));
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet.set_style(whole, &fill).unwrap();
        let sheet = workbook.sheet_at(0).unwrap();
        let columns = sheet.column_dimensions().unwrap();
        let rows = sheet.row_dimensions().unwrap();
        assert_eq!(
            (
                columns.iter().map(|one| (one.first, one.last)).next(),
                columns.iter().all(|one| one.style != 0),
                rows.iter().map(|one| one.row).next(),
                rows.iter().all(|one| one.style.is_some()),
            ),
            (column, true, row, true),
            "{whole}"
        );
        // No cell is written, so none is listed and no range holds one;
        // read by address, a cell under the row or column has the style.
        assert_eq!(
            (
                sheet.cells_including_styled("A1:AC100").unwrap().len(),
                sheet.used_range_including_styled().unwrap(),
            ),
            (0, None),
            "{whole}"
        );
        assert_ne!(sheet.cell("AB60").unwrap().style.fill, Fill::default());
    }
}
