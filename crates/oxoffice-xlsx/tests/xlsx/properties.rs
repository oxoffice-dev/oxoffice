//! The document properties of a workbook: read as the file holds them, set
//! field by field with the rest of the part kept as it was, and made, with
//! their relationship and content type, when the file has none.

use oxoffice_xlsx::{AppProperties, CoreProperties, CustomProperty, CustomPropertyValue, Workbook};

use crate::support::{corpus_bytes, package_parts, part_text, with_part};

const FMTID: &str = "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}";
const PRODUCERS: [&str; 3] = [
    "excel/budget.xlsx",
    "libreoffice/budget.xlsx",
    "excel/strict.xlsx",
];

fn open(path: &str) -> Workbook {
    Workbook::from_bytes(&corpus_bytes(path)).unwrap()
}

fn reopened(workbook: &Workbook) -> Workbook {
    Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap()
}

fn custom(name: &str, pid: i32, value: CustomPropertyValue) -> CustomProperty {
    CustomProperty {
        fmtid: FMTID.to_owned(),
        pid,
        name: Some(name.to_owned()),
        value,
    }
}

fn text(value: &str) -> CustomPropertyValue {
    CustomPropertyValue::Lpwstr(value.to_owned())
}

/// The application properties of `workbook` with the company and the manager
/// set: the struct has private fields, so it is not built with `..Default`.
fn with_people(workbook: &Workbook, company: &str, manager: &str) -> AppProperties {
    let mut app = workbook
        .application_properties()
        .cloned()
        .unwrap_or_default();
    app.company = Some(company.to_owned());
    app.manager = Some(manager.to_owned());
    app
}

/// What each producer's workbook says of itself: the core title and the
/// application company, as the file wrote them (none for Google, which
/// writes no property part).
#[test]
fn the_properties_are_read_as_each_producer_wrote_them() {
    let cases = [
        (
            "excel/budget.xlsx",
            Some("Operating budget 2027"),
            Some("Corpus"),
        ),
        (
            "libreoffice/budget.xlsx",
            Some("Operating budget 2027"),
            Some("Corpus"),
        ),
        (
            "excel/strict.xlsx",
            Some("Purchase tracker"),
            Some("Corpus"),
        ),
        ("google/budget.xlsx", None, None),
    ];
    for (path, title, company) in cases {
        let workbook = open(path);
        let core = workbook.core_properties();
        assert_eq!(core.and_then(|core| core.title.as_deref()), title, "{path}");
        let app = workbook.application_properties();
        assert_eq!(
            app.and_then(|app| app.company.as_deref()),
            company,
            "{path}"
        );
    }
}

/// A core field set is patched into its part and read back after a save;
/// the other fields and every other part keep their bytes, `modified`
/// included: a save changes none of them.
#[test]
fn setting_core_properties_changes_only_those_fields() {
    let fields = [
        ("title", Some("Q3 & Q4 <draft>")),
        ("subject", Some("Budget")),
        ("keywords", Some("budget; 2027")),
        ("description", Some("Reviewed by finance")),
        ("category", Some("Finance")),
        ("content status", Some("Draft")),
        ("creator", None),
    ];
    for path in PRODUCERS {
        let before = corpus_bytes(path);
        let mut workbook = Workbook::from_bytes(&before).unwrap();
        let mut core = workbook.core_properties().cloned().unwrap();
        let kept = (core.modified.clone(), core.last_modified_by.clone());
        for (name, value) in fields {
            let slot = core
                .named_fields_mut()
                .into_iter()
                .find(|(n, _)| *n == name);
            *slot.unwrap().1 = value.map(str::to_owned);
        }
        workbook.set_core_properties(core).unwrap();
        let after = workbook.to_bytes().unwrap();

        let core = Workbook::from_bytes(&after)
            .unwrap()
            .core_properties()
            .cloned()
            .unwrap();
        for (name, value) in fields {
            let held = core
                .named_fields()
                .into_iter()
                .find(|(n, _)| *n == name)
                .unwrap()
                .1;
            assert_eq!(held, value, "{path} {name}");
        }
        assert_eq!(
            (core.modified, core.last_modified_by),
            kept,
            "{path}: a save keeps them"
        );

        let (parts_before, parts_after) = (package_parts(&before), package_parts(&after));
        for (name, bytes) in &parts_before {
            if name != "docProps/core.xml" {
                assert_eq!(parts_after.get(name), Some(bytes), "{path}: {name} is kept");
            }
        }
        let xml = part_text(&after, "docProps/core.xml");
        assert!(
            xml.contains("Q3 &amp; Q4 &lt;draft&gt;") && !xml.contains("dc:creator"),
            "{xml}"
        );
    }
}

/// A workbook without a core or application part gets it, with its
/// relationship and its content type, and no custom part.
#[test]
fn a_workbook_without_properties_parts_gets_them() {
    let mut workbook = open("google/budget.xlsx");
    let core = CoreProperties {
        title: Some("From Google".to_owned()),
        ..CoreProperties::default()
    };
    workbook.set_core_properties(core).unwrap();
    workbook
        .set_application_properties(with_people(&workbook, "Acme", "Ada"))
        .unwrap();
    let bytes = workbook.to_bytes().unwrap();
    let (rels, types) = (
        part_text(&bytes, "_rels/.rels"),
        part_text(&bytes, "[Content_Types].xml"),
    );
    for part in ["docProps/core.xml", "docProps/app.xml"] {
        assert!(package_parts(&bytes).contains_key(part), "{part}");
        assert!(
            rels.contains(part) && types.contains(&format!("/{part}")),
            "{part}"
        );
    }
    assert!(!types.contains("custom.xml") && !rels.contains("custom.xml"));
    let workbook = reopened(&workbook);
    assert_eq!(
        workbook.core_properties().unwrap().title.as_deref(),
        Some("From Google")
    );
    assert_eq!(
        workbook
            .application_properties()
            .unwrap()
            .company
            .as_deref(),
        Some("Acme")
    );
}

/// The company and the manager are patched into the part the producer wrote
/// (Strict included), the lists of sheet names beside them stay as they were
/// until a change of the sheet list drops them, and an edit after that change
/// still finds the part as it is.
#[test]
fn the_company_and_the_manager_are_set_before_and_after_a_change_of_the_sheets() {
    for path in PRODUCERS {
        let before = corpus_bytes(path);
        let mut workbook = Workbook::from_bytes(&before).unwrap();
        let application = workbook
            .application_properties()
            .unwrap()
            .application
            .clone();
        workbook
            .set_application_properties(with_people(&workbook, "Acme & Sons", "Ada"))
            .unwrap();
        let after = workbook.to_bytes().unwrap();
        let (old, new) = (
            part_text(&before, "docProps/app.xml"),
            part_text(&after, "docProps/app.xml"),
        );
        if let Some(start) = old.find("<HeadingPairs>") {
            let end = old.find("</TitlesOfParts>").unwrap();
            assert!(
                new.contains(&old[start..end]),
                "{path}: the sheet lists are kept"
            );
        }
        assert_eq!(
            package_parts(&before).len(),
            package_parts(&after).len(),
            "{path}"
        );

        workbook.add_sheet("Extra").unwrap();
        workbook
            .set_application_properties(with_people(&workbook, "Acme & Sons", "Grace"))
            .unwrap();
        let app = reopened(&workbook)
            .application_properties()
            .cloned()
            .unwrap();
        let people = (app.company.as_deref(), app.manager.as_deref());
        assert_eq!(people, (Some("Acme & Sons"), Some("Grace")), "{path}");
        assert_eq!(app.application, application, "{path}");
        assert!(
            !part_text(&workbook.to_bytes().unwrap(), "docProps/app.xml").contains("TitlesOfParts")
        );
    }
}

/// A custom property of each type is kept in order across a save, set again
/// in place (a text keeping the kind of string it was) and removed; the part
/// is made with its relationship and content type when the file has none, and
/// patched when it has one, and stays, empty, after its last property goes.
#[test]
fn custom_properties_are_set_typed_changed_in_place_and_removed() {
    for path in ["excel/budget.xlsx", "libreoffice/budget.xlsx"] {
        let mut workbook = open(path);
        let values = [
            ("Project", text("Falcon")),
            ("Budget", CustomPropertyValue::R8(12.5)),
            ("Revision", CustomPropertyValue::I4(3)),
            ("Approved", CustomPropertyValue::Bool(true)),
            (
                "Due",
                CustomPropertyValue::FileTime("2026-12-01T00:00:00Z".to_owned()),
            ),
        ];
        for (pid, (name, value)) in (2..).zip(&values) {
            workbook
                .set_custom_property(custom(name, pid, value.clone()))
                .unwrap();
        }
        let mut workbook = reopened(&workbook);
        let names = |workbook: &Workbook| -> Vec<String> {
            workbook
                .custom_properties()
                .iter()
                .filter_map(|p| p.name.clone())
                .collect()
        };
        assert_eq!(
            names(&workbook),
            ["Project", "Budget", "Revision", "Approved", "Due"],
            "{path}"
        );
        for (name, value) in &values {
            assert_eq!(
                &workbook.custom_property(name).unwrap().value,
                value,
                "{path} {name}"
            );
        }

        workbook
            .set_custom_property(custom("Revision", 99, CustomPropertyValue::I4(4)))
            .unwrap();
        let revision = workbook.custom_property("Revision").unwrap();
        assert_eq!(
            (revision.pid, &revision.value),
            (4, &CustomPropertyValue::I4(4)),
            "{path}"
        );
        let removed = workbook.remove_custom_property("Budget").unwrap().unwrap();
        assert_eq!(removed.value, CustomPropertyValue::R8(12.5), "{path}");
        assert!(
            workbook.remove_custom_property("Budget").unwrap().is_none(),
            "{path}"
        );

        let bytes = workbook.to_bytes().unwrap();
        let mut workbook = Workbook::from_bytes(&bytes).unwrap();
        assert_eq!(
            names(&workbook),
            ["Project", "Revision", "Approved", "Due"],
            "{path}"
        );
        assert_eq!(
            part_text(&bytes, "_rels/.rels")
                .matches("custom.xml")
                .count(),
            1,
            "{path}"
        );
        assert_eq!(
            part_text(&bytes, "[Content_Types].xml")
                .matches("/docProps/custom.xml")
                .count(),
            1
        );

        for name in names(&workbook) {
            workbook.remove_custom_property(&name).unwrap();
        }
        let mut workbook = reopened(&workbook);
        assert!(workbook.custom_properties().is_empty(), "{path}");
        workbook
            .set_custom_property(custom("Again", 2, text("x")))
            .unwrap();
        assert_eq!(
            reopened(&workbook).custom_property("Again").unwrap().pid,
            2,
            "{path}"
        );
    }
}

/// What leaves the package alone: a removal of a name the workbook lacks, a
/// property set to the value it has, and a save.
#[test]
fn what_changes_nothing_leaves_the_package_as_it_was() {
    let mut workbook = open("excel/budget.xlsx");
    assert!(
        workbook
            .remove_custom_property("Nothing")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        package_parts(&workbook.to_bytes().unwrap()),
        package_parts(&corpus_bytes("excel/budget.xlsx"))
    );
    workbook
        .set_custom_property(custom("Project", 2, text("A")))
        .unwrap();
    let before = workbook.to_bytes().unwrap();
    workbook
        .set_custom_property(custom("Project", 7, text("A")))
        .unwrap();
    assert_eq!(workbook.to_bytes().unwrap(), before);
}

/// What is refused, with the workbook as it was: a property id that is taken
/// or below 2, a nameless property, a character XML cannot hold, an
/// application version that is not XX.YYYY, and the custom part of a Strict
/// workbook, which its model does not read.
#[test]
fn what_cannot_be_written_is_refused_and_changes_nothing() {
    let mut workbook = open("libreoffice/budget.xlsx");
    workbook
        .set_custom_property(custom("A", 2, CustomPropertyValue::Bool(false)))
        .unwrap();
    let before = workbook.to_bytes().unwrap();
    let refusals = [
        custom("B", 2, text("x")),
        custom("", 5, text("x")),
        custom("B", 5, text("bell \u{7}")),
    ];
    for property in refusals {
        assert!(
            workbook.set_custom_property(property.clone()).is_err(),
            "{property:?}"
        );
    }
    let mut core = workbook.core_properties().cloned().unwrap();
    core.title = Some("bell \u{7}".to_owned());
    assert!(workbook.set_core_properties(core).is_err());
    let mut app = with_people(&workbook, "Acme", "Ada");
    app.application_version = Some("16".to_owned());
    assert!(workbook.set_application_properties(app).is_err());
    assert_eq!(workbook.to_bytes().unwrap(), before);

    let mut strict = open("excel/strict.xlsx");
    let refused = strict.set_custom_property(custom("A", 2, CustomPropertyValue::Bool(true)));
    assert!(refused.unwrap_err().to_string().contains("Strict"));
    assert_eq!(
        package_parts(&strict.to_bytes().unwrap()),
        package_parts(&corpus_bytes("excel/strict.xlsx"))
    );
}

/// A part that does not read is no properties, and refuses an edit with its
/// reason; the workbook opens and saves as it was.
#[test]
fn a_malformed_properties_part_reads_as_none_and_refuses_an_edit() {
    let mut workbook = with_part(
        "excel/budget.xlsx",
        "docProps/core.xml",
        b"<cp:coreProperties",
    );
    assert!(workbook.core_properties().is_none());
    let error = workbook
        .set_core_properties(CoreProperties::default())
        .unwrap_err();
    assert!(error.to_string().contains("do not read"), "{error}");
    assert!(workbook.to_bytes().is_ok());
}
