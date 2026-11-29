//! The document properties of a workbook: read as the file holds them, set
//! field by field with the rest of the part kept as it was, and made, with
//! their relationship and content type, when the file has none.

use oxoffice_xlsx::{AppProperties, CoreProperties, CustomProperty, CustomPropertyValue, Workbook};

use crate::support::{corpus_bytes, package_parts, part_text};

const FMTID: &str = "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}";

fn open(path: &str) -> Workbook {
    Workbook::from_bytes(&corpus_bytes(path)).unwrap()
}

fn reopened(workbook: &Workbook) -> Workbook {
    Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap()
}

/// Application properties with only a company: the struct has private fields,
/// so it is not built with `..Default::default()`.
#[allow(clippy::field_reassign_with_default)]
fn company(name: &str) -> AppProperties {
    let mut app = AppProperties::default();
    app.company = Some(name.to_owned());
    app
}

fn custom(name: &str, pid: i32, value: CustomPropertyValue) -> CustomProperty {
    CustomProperty {
        fmtid: FMTID.to_owned(),
        pid,
        name: Some(name.to_owned()),
        value,
    }
}

/// What a workbook says of itself, by producer: the core title and creator
/// and the application company, each as the file wrote them.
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
        ("excel/strict.xlsx", Some("Purchase tracker"), None),
        ("google/budget.xlsx", None, None),
    ];
    for (path, title, company) in cases {
        let workbook = open(path);
        let core = workbook.core_properties();
        assert_eq!(core.and_then(|core| core.title.as_deref()), title, "{path}");
        assert_eq!(
            workbook
                .application_properties()
                .and_then(|app| app.company.as_deref()),
            company,
            "{path}"
        );
    }
}

/// A core property set is patched into its part and read back after a save;
/// the other fields and every other part keep their bytes, `modified`
/// included: a save changes none of them.
#[test]
fn setting_core_properties_changes_only_those_fields() {
    for path in [
        "excel/budget.xlsx",
        "libreoffice/budget.xlsx",
        "excel/strict.xlsx",
    ] {
        let before = corpus_bytes(path);
        let mut workbook = Workbook::from_bytes(&before).unwrap();
        let mut core = workbook.core_properties().cloned().unwrap();
        let modified = core.modified.clone();
        core.title = Some("Q3 & Q4 <draft>".to_owned());
        core.subject = Some("Budget".to_owned());
        core.keywords = Some("budget; 2027".to_owned());
        core.description = Some("Reviewed by finance".to_owned());
        core.category = Some("Finance".to_owned());
        core.content_status = Some("Draft".to_owned());
        core.creator = None;
        workbook.set_core_properties(core).unwrap();
        let after = workbook.to_bytes().unwrap();

        let core = Workbook::from_bytes(&after)
            .unwrap()
            .core_properties()
            .cloned()
            .unwrap();
        assert_eq!(core.title.as_deref(), Some("Q3 & Q4 <draft>"), "{path}");
        assert_eq!(core.subject.as_deref(), Some("Budget"), "{path}");
        assert_eq!(core.keywords.as_deref(), Some("budget; 2027"), "{path}");
        assert_eq!(
            core.description.as_deref(),
            Some("Reviewed by finance"),
            "{path}"
        );
        assert_eq!(core.category.as_deref(), Some("Finance"), "{path}");
        assert_eq!(core.content_status.as_deref(), Some("Draft"), "{path}");
        assert_eq!(core.creator, None, "{path}");
        assert_eq!(
            core.modified, modified,
            "{path}: a save leaves modified as it is"
        );
        assert_eq!(
            core.last_modified_by.as_deref(),
            Some("Corpus Author"),
            "{path}"
        );

        let (parts_before, parts_after) = (package_parts(&before), package_parts(&after));
        for (name, bytes) in &parts_before {
            if name != "docProps/core.xml" {
                assert_eq!(parts_after.get(name), Some(bytes), "{path}: {name} is kept");
            }
        }
        let xml = part_text(&after, "docProps/core.xml");
        assert!(xml.contains("Q3 &amp; Q4 &lt;draft&gt;"), "{path}: {xml}");
        assert!(
            !xml.contains("dc:creator"),
            "{path}: an unset field leaves the part"
        );
    }
}

/// A workbook without a core or application part gets it, with its
/// relationship and its content type, and a second set patches it.
#[test]
fn a_workbook_without_properties_parts_gets_them() {
    let mut workbook = open("google/budget.xlsx");
    assert!(workbook.core_properties().is_none());
    workbook
        .set_core_properties(CoreProperties {
            title: Some("From Google".to_owned()),
            ..CoreProperties::default()
        })
        .unwrap();
    workbook
        .set_application_properties(company("Acme"))
        .unwrap();
    let bytes = workbook.to_bytes().unwrap();
    let parts = package_parts(&bytes);
    assert!(parts.contains_key("docProps/core.xml") && parts.contains_key("docProps/app.xml"));
    let rels = part_text(&bytes, "_rels/.rels");
    assert!(
        rels.contains("docProps/core.xml") && rels.contains("docProps/app.xml"),
        "{rels}"
    );
    let types = part_text(&bytes, "[Content_Types].xml");
    assert!(types.contains("/docProps/core.xml") && types.contains("/docProps/app.xml"));
    assert!(!types.contains("/docProps/custom.xml") && !parts.contains_key("docProps/custom.xml"));
    let workbook = reopened(&workbook);
    assert_eq!(
        workbook
            .core_properties()
            .and_then(|core| core.title.as_deref()),
        Some("From Google")
    );
    assert_eq!(
        workbook
            .application_properties()
            .and_then(|app| app.company.as_deref()),
        Some("Acme")
    );
}

/// The company and the manager are patched into the part Excel wrote, and
/// the lists of sheet names beside them stay as they were.
#[test]
fn setting_the_company_and_the_manager_keeps_the_rest_of_the_application_part() {
    for path in ["excel/budget.xlsx", "libreoffice/budget.xlsx"] {
        let before = corpus_bytes(path);
        let mut workbook = Workbook::from_bytes(&before).unwrap();
        let mut app = workbook.application_properties().cloned().unwrap();
        let application = app.application.clone();
        app.company = Some("Acme & Sons".to_owned());
        app.manager = Some("Ada".to_owned());
        workbook.set_application_properties(app).unwrap();
        let after = workbook.to_bytes().unwrap();
        let reread = Workbook::from_bytes(&after).unwrap();
        let app = reread.application_properties().unwrap();
        assert_eq!(app.company.as_deref(), Some("Acme & Sons"), "{path}");
        assert_eq!(app.manager.as_deref(), Some("Ada"), "{path}");
        assert_eq!(app.application, application, "{path}");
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
    }
}

/// A custom property of each type is set, kept in order across a save, set
/// again in place and removed; the part is made with its relationship and
/// content type when the file has none, and patched when it has one.
#[test]
fn custom_properties_are_set_typed_changed_in_place_and_removed() {
    for path in ["excel/budget.xlsx", "libreoffice/budget.xlsx"] {
        let mut workbook = open(path);
        assert!(workbook.custom_properties().is_empty(), "{path}");
        let values = [
            ("Project", CustomPropertyValue::Lpwstr("Falcon".to_owned())),
            ("Budget", CustomPropertyValue::R8(12.5)),
            ("Revision", CustomPropertyValue::I4(3)),
            ("Approved", CustomPropertyValue::Bool(true)),
            (
                "Due",
                CustomPropertyValue::FileTime("2026-12-01T00:00:00Z".to_owned()),
            ),
        ];
        for (index, (name, value)) in values.iter().enumerate() {
            let pid = i32::try_from(index).unwrap() + 2;
            workbook
                .set_custom_property(custom(name, pid, value.clone()))
                .unwrap();
        }
        let mut workbook = reopened(&workbook);
        let names: Vec<_> = workbook
            .custom_properties()
            .iter()
            .map(|property| property.name.clone().unwrap())
            .collect();
        assert_eq!(
            names,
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
        let workbook = Workbook::from_bytes(&bytes).unwrap();
        let names: Vec<_> = workbook
            .custom_properties()
            .iter()
            .map(|property| property.name.clone().unwrap())
            .collect();
        assert_eq!(names, ["Project", "Revision", "Approved", "Due"], "{path}");
        let rels = part_text(&bytes, "_rels/.rels");
        assert_eq!(rels.matches("custom.xml").count(), 1, "{path}: {rels}");
        let types = part_text(&bytes, "[Content_Types].xml");
        assert_eq!(
            types.matches("/docProps/custom.xml").count(),
            1,
            "{path}: {types}"
        );
    }
}

/// What leaves the custom part, and the workbook, alone: a property set to
/// the value it has, a removal of a name the workbook lacks, and a save.
#[test]
fn a_workbook_without_custom_properties_gets_no_custom_part_unless_one_is_set() {
    let mut workbook = open("excel/budget.xlsx");
    assert!(
        workbook
            .remove_custom_property("Nothing")
            .unwrap()
            .is_none()
    );
    let bytes = workbook.to_bytes().unwrap();
    assert_eq!(
        package_parts(&bytes),
        package_parts(&corpus_bytes("excel/budget.xlsx"))
    );
    assert!(!package_parts(&bytes).contains_key("docProps/custom.xml"));
    workbook
        .set_custom_property(custom(
            "Project",
            2,
            CustomPropertyValue::Lpwstr("A".to_owned()),
        ))
        .unwrap();
    let before = workbook.to_bytes().unwrap();
    workbook
        .set_custom_property(custom(
            "Project",
            7,
            CustomPropertyValue::Lpwstr("A".to_owned()),
        ))
        .unwrap();
    assert_eq!(workbook.to_bytes().unwrap(), before);
}

/// What is refused, with the workbook as it was: a property id that is taken
/// or below 2, a nameless property, a character XML cannot hold, an
/// application version that is not XX.YYYY, and the application and custom
/// parts of a Strict workbook, which the property models do not read.
#[test]
fn what_cannot_be_written_is_refused_and_changes_nothing() {
    let mut workbook = open("libreoffice/budget.xlsx");
    workbook
        .set_custom_property(custom("A", 2, CustomPropertyValue::Bool(false)))
        .unwrap();
    let before = workbook.to_bytes().unwrap();
    let text = |value: &str| CustomPropertyValue::Lpwstr(value.to_owned());
    let refusals = [
        custom("B", 2, text("x")),
        custom("B", 1, text("x")),
        custom("", 5, text("x")),
        custom("B", 5, text("bell \u{7}")),
        custom("B", 5, CustomPropertyValue::R8(f64::NAN)),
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
    let mut app = company("Acme");
    app.application_version = Some("16".to_owned());
    assert!(workbook.set_application_properties(app).is_err());
    assert_eq!(workbook.to_bytes().unwrap(), before);

    let mut strict = open("excel/strict.xlsx");
    let refused = strict
        .set_application_properties(company("Acme"))
        .unwrap_err();
    assert!(refused.to_string().contains("Strict"), "{refused}");
    let refused = strict
        .set_custom_property(custom("A", 2, CustomPropertyValue::Bool(true)))
        .unwrap_err();
    assert!(refused.to_string().contains("Strict"), "{refused}");
    assert_eq!(
        package_parts(&strict.to_bytes().unwrap()),
        package_parts(&corpus_bytes("excel/strict.xlsx"))
    );
}

/// A part that does not read is no properties, and refuses an edit with its
/// reason; the workbook opens and saves as it was.
#[test]
fn a_malformed_properties_part_reads_as_none_and_refuses_an_edit() {
    let mut workbook = crate::support::with_part(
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
