//! Hyperlinks of cells, read and written: where the `hyperlinks` element
//! goes, what an address outside the workbook leaves in the sheet's
//! relationships, what is refused, and that a link survives the edits and
//! the saves around it.

use std::io::Cursor;

use oxoffice_opc::OpcPackage;
use oxoffice_xlsx::{Hyperlink, Workbook, WorksheetMut};

use crate::support::{corpus_bytes, package_parts, workbook_with_sheets, zip_of};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SHEET_PART: &str = "/xl/worksheets/sheet1.xml";

fn sheet_xml(root_attributes: &str) -> String {
    format!(
        r#"<worksheet xmlns="{MAIN}" {root_attributes}><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><v>4</v></c></row></sheetData><dataValidations count="1"><dataValidation type="whole" sqref="A1"><formula1>0</formula1></dataValidation></dataValidations><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#
    )
}

/// Two sheets, `Sheet1` holding four cells, validations and margins (the
/// children a `hyperlinks` element goes between).
fn workbook() -> Workbook {
    let first = sheet_xml(&format!(r#"xmlns:r="{R}""#));
    workbook_with_sheets(&[&first, &sheet_xml("")], false)
}

/// The `hyperlinks` element of the first sheet as saved, or nothing.
fn saved_links(workbook: &Workbook) -> String {
    let parts = package_parts(&workbook.to_bytes().unwrap());
    let xml = String::from_utf8(parts["xl/worksheets/sheet1.xml"].clone()).unwrap();
    let after_validations = xml.split("</dataValidations>").nth(1).unwrap();
    // The element sits between the validations and the margins, or is absent.
    let before_margins = after_validations.split("<pageMargins").next().unwrap();
    before_margins.to_owned()
}

const HYPERLINK: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const STRICT_R: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";

/// A relationship of the first sheet as saved: id, type, target, mode.
type Rel = (String, String, String, Option<String>);

/// The relationships of the first sheet as saved.
fn saved_relationships(workbook: &Workbook) -> Vec<Rel> {
    let package = OpcPackage::from_reader(Cursor::new(workbook.to_bytes().unwrap())).unwrap();
    package
        .get_part_rels(SHEET_PART)
        .map(|relationships| {
            relationships
                .items
                .iter()
                .map(|r| {
                    (
                        r.id.clone(),
                        r.rel_type.clone(),
                        r.target.clone(),
                        r.target_mode.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn external(id: &str, target: &str) -> Rel {
    (
        id.into(),
        HYPERLINK.into(),
        target.into(),
        Some("External".into()),
    )
}

/// Where the link over `cell` leads, read from the workbook as it stands.
fn leads(workbook: &Workbook, cell: &str) -> Option<(Option<String>, Option<String>)> {
    let cell = workbook.sheet("Sheet1").unwrap().cell(cell).unwrap();
    cell.hyperlink
        .map(|link| (link.target.clone(), link.location.clone()))
}

fn leads_to(
    target: Option<&str>,
    location: Option<&str>,
) -> Option<(Option<String>, Option<String>)> {
    Some((target.map(Into::into), location.map(Into::into)))
}

fn link(target: Option<&str>, location: Option<&str>) -> Hyperlink {
    Hyperlink {
        target: target.map(Into::into),
        location: location.map(Into::into),
        ..Hyperlink::default()
    }
}

type Action = fn(&mut WorksheetMut<'_>);

#[test]
fn a_link_is_written_where_the_schema_puts_it_with_its_relationship() {
    let cases: [(&str, Action, &str, Vec<Rel>); 5] = [
        (
            "an address outside the workbook: a relationship and a tooltip",
            |sheet| {
                let mailto = Hyperlink {
                    tooltip: Some("Write to Ann".into()),
                    ..link(Some("mailto:ann@example.org"), None)
                };
                sheet.set_hyperlink("B2", mailto).unwrap();
            },
            r#"<hyperlinks><hyperlink ref="B2" r:id="rId1" tooltip="Write to Ann"/></hyperlinks>"#,
            vec![external("rId1", "mailto:ann@example.org")],
        ),
        (
            "a place of the workbook: a location, no relationship",
            |sheet| {
                let go = Hyperlink {
                    display: Some("go".into()),
                    ..link(None, Some("Sheet2!A1"))
                };
                sheet.set_hyperlink("B2", go).unwrap();
            },
            r#"<hyperlinks><hyperlink ref="B2" location="Sheet2!A1" display="go"/></hyperlinks>"#,
            vec![],
        ),
        (
            "a target that starts with # is a place, a leading # of a location goes",
            |sheet| {
                sheet
                    .set_hyperlink("A1", link(Some("#Sheet2!B2"), None))
                    .unwrap();
                sheet
                    .set_hyperlink("A2", link(None, Some("#'Sheet2'!C3")))
                    .unwrap();
            },
            r#"<hyperlinks><hyperlink ref="A1" location="Sheet2!B2"/><hyperlink ref="A2" location="&apos;Sheet2&apos;!C3"/></hyperlinks>"#,
            vec![],
        ),
        (
            "another file: both, over a rectangle",
            |sheet| {
                sheet
                    .set_hyperlink("B1:B2", link(Some("budget.xlsx"), Some("Totals!A1")))
                    .unwrap();
            },
            r#"<hyperlinks><hyperlink ref="B1:B2" r:id="rId1" location="Totals!A1"/></hyperlinks>"#,
            vec![external("rId1", "budget.xlsx")],
        ),
        (
            "two links: the second takes the next id, in the order set",
            |sheet| {
                sheet
                    .set_hyperlink("A1", link(Some("https://a.example/?x=1&y=2"), None))
                    .unwrap();
                sheet
                    .set_hyperlink("A2", link(Some("https://b.example"), None))
                    .unwrap();
            },
            r#"<hyperlinks><hyperlink ref="A1" r:id="rId1"/><hyperlink ref="A2" r:id="rId2"/></hyperlinks>"#,
            vec![
                external("rId1", "https://a.example/?x=1&y=2"),
                external("rId2", "https://b.example"),
            ],
        ),
    ];
    for (what, action, links, relationships) in cases {
        let mut workbook = workbook();
        action(&mut workbook.sheet_mut("Sheet1").unwrap());
        assert_eq!(saved_links(&workbook), links, "{what}");
        assert_eq!(saved_relationships(&workbook), relationships, "{what}");
        // Read back from the saved file, on the cells it covers.
        let reopened = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
        let sheet = reopened.sheet("Sheet1").unwrap();
        let listed = sheet.hyperlinks().unwrap();
        assert_eq!(listed.len(), links.matches("<hyperlink ").count(), "{what}");
        for link in &listed {
            let first = link.range.split(':').next().unwrap();
            assert_eq!(
                sheet.cell(first).unwrap().hyperlink.as_deref(),
                Some(link),
                "{what}"
            );
        }
    }
}

#[test]
fn a_replaced_or_removed_link_takes_its_relationship_with_it_when_nothing_else_uses_it() {
    let mut workbook = workbook();
    // The cells are read before and after each edit of this same workbook.
    assert_eq!(leads(&workbook, "B2"), None);
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet
            .set_hyperlink("B2", link(Some("https://a.example"), None))
            .unwrap();
        sheet
            .set_hyperlink("A1", link(Some("https://c.example"), None))
            .unwrap();
        let tip = Hyperlink {
            tooltip: Some("a".into()),
            ..link(Some("https://a.example"), None)
        };
        sheet.set_hyperlink("B2", tip).unwrap();
    }
    assert_eq!(
        saved_links(&workbook),
        r#"<hyperlinks><hyperlink ref="B2" r:id="rId1" tooltip="a"/><hyperlink ref="A1" r:id="rId2"/></hyperlinks>"#,
        "the same address keeps its relationship and the link its place"
    );
    assert_eq!(saved_relationships(&workbook).len(), 2);
    assert_eq!(
        leads(&workbook, "B2"),
        leads_to(Some("https://a.example"), None)
    );
    assert_eq!(
        leads(&workbook, "A1"),
        leads_to(Some("https://c.example"), None)
    );

    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet
        .set_hyperlink("B2", link(Some("https://b.example"), None))
        .unwrap();
    assert_eq!(
        leads(&workbook, "B2"),
        leads_to(Some("https://b.example"), None)
    );
    assert_eq!(
        saved_relationships(&workbook),
        vec![
            external("rId2", "https://c.example"),
            external("rId3", "https://b.example")
        ],
        "another address: the old relationship goes, a new one is made"
    );

    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet
        .set_hyperlink("B2", link(None, Some("Sheet2!A1")))
        .unwrap();
    assert_eq!(
        saved_relationships(&workbook),
        vec![external("rId2", "https://c.example")],
        "a place of the workbook in its stead: nothing left of the address"
    );
    assert_eq!(leads(&workbook, "B2"), leads_to(None, Some("Sheet2!A1")));

    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet.remove_hyperlink("A1:B2").unwrap();
    assert_eq!(leads(&workbook, "B2"), None);
    assert_eq!(leads(&workbook, "A1"), None);
    assert_eq!(
        saved_links(&workbook),
        "",
        "the element goes with its last link"
    );
    let package = OpcPackage::from_reader(Cursor::new(workbook.to_bytes().unwrap())).unwrap();
    assert!(
        package.get_part_rels(SHEET_PART).is_none(),
        "a relationships part left empty goes"
    );
}

#[test]
fn a_relationship_the_sheet_holds_for_something_else_stays() {
    let mut workbook = workbook();
    let mut package = OpcPackage::from_reader(Cursor::new(workbook.to_bytes().unwrap())).unwrap();
    package.get_or_create_part_rels(SHEET_PART).add_with_id(
        "rId7",
        "http://example.org/other",
        "../other.bin",
    );
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    workbook = Workbook::from_bytes(bytes.get_ref()).unwrap();

    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet
        .set_hyperlink("B2", link(Some("https://a.example"), None))
        .unwrap();
    assert_eq!(
        saved_relationships(&workbook)[1],
        external("rId8", "https://a.example"),
        "the new id follows the highest one"
    );
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet.remove_hyperlink("B2").unwrap();
    let left = saved_relationships(&workbook);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].0, "rId7");
}

#[test]
fn what_the_library_does_not_model_stays_on_the_links_it_does_not_replace() {
    let mut workbook = workbook();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_hyperlink("A1", link(None, Some("Sheet2!A1")))
        .unwrap();
    // A producer's link, with an attribute of its own and a relationship.
    let parts = package_parts(&workbook.to_bytes().unwrap());
    let xml = String::from_utf8(parts["xl/worksheets/sheet1.xml"].clone())
        .unwrap()
        .replace(
            r#"<hyperlinks><hyperlink ref="A1" location="Sheet2!A1"/>"#,
            r#"<hyperlinks><hyperlink ref="A1" location="Sheet2!A1" x:uid="{1}" xmlns:x="urn:x"/>"#,
        );
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| {
            let bytes: &[u8] = if name == "xl/worksheets/sheet1.xml" {
                xml.as_bytes()
            } else {
                data
            };
            (name.as_str(), bytes)
        })
        .collect();
    let mut workbook = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_hyperlink("B2", link(Some("https://a.example"), None))
        .unwrap();
    assert_eq!(
        saved_links(&workbook),
        r#"<hyperlinks><hyperlink ref="A1" location="Sheet2!A1" x:uid="{1}" xmlns:x="urn:x"/><hyperlink ref="B2" r:id="rId1"/></hyperlinks>"#
    );
}

#[test]
fn a_sheet_that_binds_no_prefix_for_ids_gets_one_on_the_element() {
    let mut workbook = workbook();
    workbook
        .sheet_mut("Sheet2")
        .unwrap()
        .set_hyperlink("B2", link(Some("https://a.example"), None))
        .unwrap();
    let parts = package_parts(&workbook.to_bytes().unwrap());
    let xml = String::from_utf8(parts["xl/worksheets/sheet2.xml"].clone()).unwrap();
    assert!(
        xml.contains(&format!(
            r#"</dataValidations><hyperlinks xmlns:r="{R}"><hyperlink ref="B2" r:id="rId1"/></hyperlinks><pageMargins"#
        )),
        "{xml}"
    );
    let reopened = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    let links = reopened.sheet("Sheet2").unwrap().hyperlinks().unwrap();
    assert_eq!(links[0].target.as_deref(), Some("https://a.example"));

    // A `hyperlinks` element that binds the namespace under a prefix of its
    // own: the new link takes that prefix, and nothing is bound twice.
    let bound = sheet_xml("").replace(
        "</dataValidations>",
        &format!(
            r#"</dataValidations><hyperlinks xmlns:rel="{R}"><hyperlink ref="A1" location="Sheet1!B2"/><hyperlink ref="A2" rel:id="rId9"/></hyperlinks>"#
        ),
    );
    let mut workbook = workbook_with_sheets(&[&bound, &sheet_xml("")], false);
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_hyperlink("B2", link(Some("https://a.example"), None))
        .unwrap();
    assert_eq!(
        saved_links(&workbook),
        format!(
            r#"<hyperlinks xmlns:rel="{R}"><hyperlink ref="A1" location="Sheet1!B2"/><hyperlink ref="A2" rel:id="rId9"/><hyperlink ref="B2" rel:id="rId1"/></hyperlinks>"#
        )
    );
}

#[test]
fn a_relationship_target_that_names_a_place_reads_as_a_location() {
    let mut workbook = workbook();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_hyperlink("B2", link(Some("https://a.example"), None))
        .unwrap();
    let parts = package_parts(&workbook.to_bytes().unwrap());
    let rels = String::from_utf8(parts["xl/worksheets/_rels/sheet1.xml.rels"].clone())
        .unwrap()
        .replace("https://a.example", "#Sheet2!A1");
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| {
            let bytes: &[u8] = if name == "xl/worksheets/_rels/sheet1.xml.rels" {
                rels.as_bytes()
            } else {
                data
            };
            (name.as_str(), bytes)
        })
        .collect();
    let reopened = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    let cell = reopened.sheet("Sheet1").unwrap().cell("B2").unwrap();
    let link = cell.hyperlink.unwrap();
    assert_eq!(
        (link.target.clone(), link.location.clone()),
        (None, Some("Sheet2!A1".into()))
    );
}

#[test]
fn a_strict_workbook_gets_the_strict_relationship_type_and_namespace() {
    // The Strict corpus workbook, its sheet replaced by one that binds no
    // prefix to the relationships namespace.
    let corpus = corpus_bytes("excel/strict.xlsx");
    let parts = package_parts(&corpus);
    let sheet = r#"<worksheet xmlns="http://purl.oclc.org/ooxml/spreadsheetml/main"><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#;
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| {
            let bytes: &[u8] = if name == "xl/worksheets/sheet1.xml" {
                sheet.as_bytes()
            } else {
                data
            };
            (name.as_str(), bytes)
        })
        .collect();
    let mut workbook = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    workbook
        .sheet_mut(&name)
        .unwrap()
        .set_hyperlink("A1", link(Some("https://a.example"), None))
        .unwrap();

    let saved = workbook.to_bytes().unwrap();
    let xml = String::from_utf8(package_parts(&saved)["xl/worksheets/sheet1.xml"].clone()).unwrap();
    assert!(
        xml.contains(&format!(
            r#"<hyperlinks xmlns:r="{STRICT_R}"><hyperlink ref="A1" r:id="rId5"/></hyperlinks><pageMargins"#
        )),
        "{xml}"
    );
    let package = OpcPackage::from_reader(Cursor::new(saved.clone())).unwrap();
    let made = package
        .get_part_rels(SHEET_PART)
        .and_then(|relationships| relationships.get_by_id("rId5"))
        .unwrap();
    assert_eq!(
        (
            made.rel_type.as_str(),
            made.target.as_str(),
            made.target_mode.as_deref()
        ),
        (
            "http://purl.oclc.org/ooxml/officeDocument/relationships/hyperlink",
            "https://a.example",
            Some("External")
        )
    );
    // Read back, and taken away again: the Strict type is one it knows.
    let mut reopened = Workbook::from_bytes(&saved).unwrap();
    let cell = reopened.sheet(&name).unwrap().cell("A1").unwrap();
    assert_eq!(
        cell.hyperlink.unwrap().target.as_deref(),
        Some("https://a.example")
    );
    reopened
        .sheet_mut(&name)
        .unwrap()
        .remove_hyperlink("A1")
        .unwrap();
    let package = OpcPackage::from_reader(Cursor::new(reopened.to_bytes().unwrap())).unwrap();
    assert!(
        package
            .get_part_rels(SHEET_PART)
            .is_some_and(|relationships| relationships.get_by_id("rId5").is_none())
    );
}

#[test]
fn a_link_to_another_file_keeps_its_location_through_rows_and_renames() {
    let mut workbook = workbook();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        for (cell, target, location) in [
            ("A1", None, "Sheet1!B5"),
            ("A2", Some("budget.xlsx"), "Sheet1!B5"),
            ("B1", None, "Sheet2!B5"),
            ("B2", Some("budget.xlsx"), "Sheet2!B5"),
        ] {
            sheet
                .set_hyperlink(cell, link(target, Some(location)))
                .unwrap();
        }
    }
    let places = |workbook: &Workbook| -> Vec<String> {
        let links = workbook.sheet("Sheet1").unwrap().hyperlinks().unwrap();
        links
            .iter()
            .map(|link| format!("{}={}", link.range, link.location.as_deref().unwrap()))
            .collect()
    };
    // The place of a link inside this workbook follows; the place of a link
    // to another file is a place there, whatever this workbook's sheets do.
    assert_eq!(
        places(&workbook),
        [
            "A1=Sheet1!B5",
            "A2=Sheet1!B5",
            "B1=Sheet2!B5",
            "B2=Sheet2!B5"
        ]
    );
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .insert_rows("1:1")
        .unwrap();
    assert_eq!(
        places(&workbook),
        [
            "A2=Sheet1!B6",
            "A3=Sheet1!B5",
            "B2=Sheet2!B5",
            "B3=Sheet2!B5"
        ]
    );
    workbook.rename_sheet("Sheet2", "Data").unwrap();
    assert_eq!(
        places(&workbook),
        ["A2=Sheet1!B6", "A3=Sheet1!B5", "B2=Data!B5", "B3=Sheet2!B5"]
    );
    let reopened = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    assert_eq!(places(&reopened), places(&workbook));
}

type Attempt = fn(&mut WorksheetMut<'_>) -> oxoffice_xlsx::Result<()>;

#[test]
fn a_link_excel_would_not_follow_is_refused_with_nothing_changed() {
    let cases: [(Attempt, &str); 10] = [
        (
            |s| s.set_hyperlink("B2", Hyperlink::default()),
            "a hyperlink leads somewhere",
        ),
        (
            |s| s.set_hyperlink("B2", link(Some(""), None)),
            "the target is not empty",
        ),
        (
            |s| s.set_hyperlink("B2", link(Some("https://a\n.example"), None)),
            "control character",
        ),
        (
            |s| s.set_hyperlink("B2", link(Some("#Sheet2!A1"), Some("Sheet2!A2"))),
            "not both",
        ),
        (
            |s| s.set_hyperlink("B2", link(None, Some("'Nowhere'!A1"))),
            "\"Nowhere\", which is not a sheet",
        ),
        (
            |s| {
                let long = Hyperlink {
                    tooltip: Some("x".repeat(256)),
                    ..link(None, Some("A1"))
                };
                s.set_hyperlink("B2", long)
            },
            "at most 255 characters",
        ),
        (
            |s| s.set_hyperlink("B:B", link(None, Some("A1"))),
            "a cell or a rectangle of cells",
        ),
        (
            |s| s.set_hyperlink("B1:C1", link(None, Some("A1"))),
            "shares cells with the hyperlink of A1:B1",
        ),
        (
            |s| s.remove_hyperlink("A1"),
            "is part of the hyperlink of A1:B1",
        ),
        (
            |s| s.remove_hyperlink("A2:B2"),
            "no hyperlink is set on A2:B2",
        ),
    ];
    for (attempt, message) in cases {
        let mut workbook = workbook();
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet
            .set_hyperlink("A1:B1", link(Some("https://a.example"), None))
            .unwrap();
        let before = workbook.to_bytes().unwrap();
        let error = attempt(&mut workbook.sheet_mut("Sheet1").unwrap()).unwrap_err();
        assert!(error.to_string().contains(message), "{message}: {error}");
        assert_eq!(
            workbook.to_bytes().unwrap(),
            before,
            "{message}: nothing changed"
        );
    }
}

#[test]
fn a_link_set_on_a_new_row_follows_the_rows_around_it_through_a_save() {
    let mut workbook = workbook();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet
        .set_hyperlink("B2", link(Some("mailto:old@example.org"), None))
        .unwrap();
    sheet.insert_rows("2:2").unwrap();
    sheet.set_value("A2", "new").unwrap();
    sheet
        .set_hyperlink("B2", link(Some("mailto:new@example.org"), None))
        .unwrap();
    sheet.insert_rows("1:1").unwrap();
    let reopened = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    let sheet = reopened.sheet("Sheet1").unwrap();
    let target = |cell: &str| {
        sheet
            .cell(cell)
            .unwrap()
            .hyperlink
            .and_then(|link| link.target.clone())
    };
    assert_eq!(target("B4").as_deref(), Some("mailto:old@example.org"));
    assert_eq!(target("B3").as_deref(), Some("mailto:new@example.org"));
    assert_eq!(target("B2"), None);
    let ranges: Vec<String> = sheet
        .hyperlinks()
        .unwrap()
        .into_iter()
        .map(|l| l.range)
        .collect();
    assert_eq!(ranges, ["B4", "B3"]);
}

#[test]
fn deleting_the_rows_of_a_link_takes_its_relationship_and_keeps_the_others() {
    let mut workbook = workbook();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet
        .set_hyperlink("B2", link(Some("https://a.example"), None))
        .unwrap();
    sheet
        .set_hyperlink("B1", link(Some("https://b.example"), None))
        .unwrap();
    sheet.delete_rows("2:2").unwrap();
    assert_eq!(
        saved_relationships(&workbook),
        vec![external("rId2", "https://b.example")]
    );
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet.delete_columns("B:B").unwrap();
    assert_eq!(saved_links(&workbook), "");
    assert_eq!(saved_relationships(&workbook), vec![]);
}
