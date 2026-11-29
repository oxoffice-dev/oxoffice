//! Rich text: the runs of a cell are read from its shared string or its
//! inline string, written as a shared string with runs (reused when
//! identical, phonetics kept for the same text), and refused when a font is
//! not one Excel writes.

use oxoffice_xlsx::{Color, ColorSource, Error, Font, RichRun, Value, Workbook};

use crate::support::{package_parts, part_text, workbook_with_sheet, zip_of};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
const SST_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings";

/// A workbook whose sheet holds `cells` and whose shared strings are `items`.
fn workbook_with_strings(cells: &str, items: &str) -> Workbook {
    let sheet =
        format!("<worksheet {MAIN}><sheetData><row r=\"1\">{cells}</row></sheetData></worksheet>");
    let saved = workbook_with_sheet(&sheet).to_bytes().unwrap();
    let mut parts = package_parts(&saved);
    let sst = format!("<sst {MAIN} count=\"1\" uniqueCount=\"1\">{items}</sst>");
    parts.insert("xl/sharedStrings.xml".to_owned(), sst.into_bytes());
    for (name, end, add) in [
        (
            "xl/_rels/workbook.xml.rels",
            "</Relationships>",
            format!("<Relationship Id=\"rId99\" Type=\"{SST_REL}\" Target=\"sharedStrings.xml\"/>"),
        ),
        (
            "[Content_Types].xml",
            "</Types>",
            "<Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/>".to_owned(),
        ),
    ] {
        let text = String::from_utf8(parts[name].clone()).unwrap();
        parts.insert(name.to_owned(), text.replace(end, &format!("{add}{end}")).into_bytes());
    }
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

/// What a run says: its text and the parts of its font that are set.
fn describe(run: &RichRun) -> String {
    let font = &run.font;
    let mut parts = vec![format!("{:?}", run.text)];
    for (set, name) in [
        (font.bold, "bold"),
        (font.italic, "italic"),
        (font.strike, "strike"),
    ] {
        if set {
            parts.push(name.to_owned());
        }
    }
    if let Some(underline) = &font.underline {
        parts.push(format!("u={underline}"));
    }
    if let Some(align) = &font.vertical_align {
        parts.push(format!("va={align}"));
    }
    if let Some(size) = font.size {
        parts.push(format!("sz={size}"));
    }
    if let Some(color) = &font.color {
        parts.push(format!(
            "color={}{}",
            color.source.kind(),
            color
                .source
                .index()
                .map_or(String::new(), |i| i.to_string())
        ));
        if let Some(rgb) = color
            .rgb
            .as_ref()
            .filter(|_| color.source.index().is_none())
        {
            parts.push(rgb.clone());
        }
    }
    if let Some(name) = &font.name {
        parts.push(format!("name={name}"));
    }
    if let Some(family) = run.family {
        parts.push(format!("family={family}"));
    }
    if let Some(charset) = run.charset {
        parts.push(format!("charset={charset}"));
    }
    if let Some(scheme) = &run.scheme {
        parts.push(format!("scheme={scheme}"));
    }
    parts.join(" ")
}

fn runs(workbook: &Workbook, cell: &str) -> Vec<String> {
    let cell = workbook.sheet_at(0).unwrap().cell(cell).unwrap();
    cell.runs.iter().map(describe).collect()
}

fn run(text: &str, font: Font) -> RichRun {
    RichRun::new(text).with_font(font)
}

fn loud() -> Font {
    Font {
        bold: true,
        italic: true,
        strike: true,
        underline: Some("double".to_owned()),
        vertical_align: Some("superscript".to_owned()),
        size: Some(12.0),
        color: Some(Color::from_hex("#c00000")),
        name: Some("Arial".to_owned()),
    }
}

#[test]
fn the_runs_of_a_shared_or_an_inline_string_are_read_with_the_font_parts_they_name() {
    let workbook = workbook_with_strings(
        concat!(
            r#"<c r="A1" t="s"><v>0</v></c>"#,
            r#"<c r="B1" t="inlineStr"><is><r><rPr><i/><u/><color theme="4"/></rPr><t>in</t></r><r><t> line</t></r></is></c>"#,
            r#"<c r="C1" t="s"><v>1</v></c><c r="D1" t="inlineStr"><is><t>plain</t></is></c><c r="E1"><v>5</v></c>"#,
        ),
        concat!(
            r#"<si><r><rPr><b/><sz val="12"/><color rgb="FFC00000"/><rFont val="Arial"/><family val="2"/><charset val="1"/><scheme val="minor"/></rPr><t xml:space="preserve">bold </t></r><r><t>plain</t></r><rPh sb="0" eb="1"><t>x</t></rPh></si>"#,
            "<si><t>plain</t></si>",
        ),
    );
    let cases: [(&str, &[&str], &str); 5] = [
        (
            "A1",
            &[
                r#""bold " bold sz=12 color=rgb C00000 name=Arial family=2 charset=1 scheme=minor"#,
                r#""plain""#,
            ],
            "bold plain",
        ),
        (
            "B1",
            &[r#""in" italic u=single color=theme4"#, r#"" line""#],
            "in line",
        ),
        ("C1", &[], "plain"),
        ("D1", &[], "plain"),
        ("E1", &[], "5"),
    ];
    for (cell, expected, text) in cases {
        assert_eq!(runs(&workbook, cell), expected, "{cell}");
        let read = workbook.sheet_at(0).unwrap().cell(cell).unwrap();
        assert_eq!(read.text, text, "{cell}");
    }
}

#[test]
fn rich_text_is_a_shared_string_with_runs_reused_when_identical_and_plain_once_set_value_writes() {
    let mut workbook = workbook_with_sheet(&format!(
        "<worksheet {MAIN}><sheetData><row r=\"2\"><c r=\"B2\" t=\"inlineStr\"><is><t>old</t></is></c></row></sheetData></worksheet>"
    ));
    let written = vec![
        run("bold ", loud()),
        RichRun::new("plain "),
        run("", loud()),
    ];
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_rich_text("A1", written.clone()).unwrap();
    sheet.set_rich_text("A2", written.clone()).unwrap();
    sheet.set_rich_text("B2", written[..2].to_vec()).unwrap();
    sheet
        .set_rich_text("A3", vec![RichRun::new("bold plain")])
        .unwrap();
    sheet.set_value("A4", "bold plain").unwrap();
    let saved = workbook.to_bytes().unwrap();
    let strings = part_text(&saved, "xl/sharedStrings.xml");
    let item = concat!(
        "<si><r><rPr><b/><i/><strike/><u val=\"double\"/><vertAlign val=\"superscript\"/><sz val=\"12\"/>",
        "<color rgb=\"FFC00000\"/><rFont val=\"Arial\"/></rPr><t xml:space=\"preserve\">bold </t></r>",
        "<r><t xml:space=\"preserve\">plain </t></r></si>",
    );
    assert!(
        strings.contains(r#"count="5" uniqueCount="3""#),
        "{strings}"
    );
    assert!(strings.contains(item), "{strings}");
    assert_eq!(strings.matches("<rPr>").count(), 1, "{strings}");
    let sheet = part_text(&saved, "xl/worksheets/sheet1.xml");
    for cell in [
        r#"<c r="A1" t="s"><v>0</v></c>"#,
        r#"<c r="A2" t="s"><v>0</v></c>"#,
        r#"<c r="B2" t="s"><v>0</v></c>"#,
    ] {
        assert!(sheet.contains(cell), "{sheet}");
    }
    // A rich cell reads back as it was written, saves again byte for byte,
    // and a plain write over it leaves no runs.
    let mut again = Workbook::from_bytes(&saved).unwrap();
    assert_eq!(again.to_bytes().unwrap(), saved);
    assert_eq!(runs(&again, "A1").len(), 2);
    assert_eq!(
        runs(&again, "A1")[0],
        r#""bold " bold italic strike u=double va=superscript sz=12 color=rgb C00000 name=Arial"#
    );
    assert_eq!(
        again.sheet_at(0).unwrap().cell("A1").unwrap().value,
        Value::Text("bold plain ".to_owned())
    );
    assert_eq!(runs(&again, "A3"), [r#""bold plain""#]);
    assert!(runs(&again, "A4").is_empty());
    again
        .sheet_at_mut(0)
        .unwrap()
        .set_value("A1", "plain now")
        .unwrap();
    assert!(runs(&again, "A1").is_empty());
}

#[test]
fn the_phonetics_of_the_string_a_cell_held_stay_when_the_text_is_the_same() {
    let mut workbook = workbook_with_strings(
        r#"<c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>0</v></c>"#,
        r#"<si><r><t>ab</t></r><rPh sb="0" eb="2"><t>x</t></rPh><phoneticPr fontId="1"/></si>"#,
    );
    let bold = Font {
        bold: true,
        ..Font::default()
    };
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .set_rich_text("A1", vec![run("a", bold.clone()), RichRun::new("b")])
        .unwrap();
    sheet.set_rich_text("B1", vec![run("abc", bold)]).unwrap();
    let strings = part_text(&workbook.to_bytes().unwrap(), "xl/sharedStrings.xml");
    let kept = r#"<r><rPr><b/></rPr><t>a</t></r><r><t>b</t></r><rPh sb="0" eb="2"><t>x</t></rPh><phoneticPr fontId="1"/></si>"#;
    assert!(strings.contains(kept), "{strings}");
    assert!(
        strings.contains(r#"<si><r><rPr><b/></rPr><t>abc</t></r></si>"#),
        "{strings}"
    );
}

#[test]
fn a_font_excel_would_not_write_is_refused_and_no_text_clears_the_cell() {
    let mut workbook = workbook_with_sheet(&format!("<worksheet {MAIN}><sheetData/></worksheet>"));
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_value("A1", "kept").unwrap();
    let font = |change: fn(&mut Font)| {
        let mut font = Font::default();
        change(&mut font);
        vec![run("x", font)]
    };
    let part = |change: fn(&mut RichRun)| {
        let mut run = RichRun::new("x");
        change(&mut run);
        vec![run]
    };
    let refused = [
        font(|f| f.size = Some(0.5)),
        font(|f| f.size = Some(f64::NAN)),
        font(|f| f.name = Some(String::new())),
        font(|f| f.underline = Some("wavy".to_owned())),
        font(|f| f.vertical_align = Some("middle".to_owned())),
        font(|f| f.color = Some(Color::from_hex("red"))),
        part(|r| r.family = Some(15)),
        part(|r| r.charset = Some(256)),
        part(|r| r.scheme = Some("huge".to_owned())),
        vec![RichRun::new("x".repeat(32_768))],
    ];
    for runs in refused {
        let error = sheet.set_rich_text("A1", runs.clone()).unwrap_err();
        assert!(
            matches!(error, Error::InvalidArgument(_)),
            "{runs:?}: {error}"
        );
    }
    assert!(matches!(
        sheet.set_rich_text("A:A", vec![]).unwrap_err(),
        Error::NotACell { .. }
    ));
    assert_eq!(
        workbook.sheet_at(0).unwrap().cell("A1").unwrap().text,
        "kept"
    );
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .set_rich_text("A1", vec![RichRun::new("")])
        .unwrap();
    assert_eq!(
        workbook.sheet_at(0).unwrap().cell("A1").unwrap().value,
        Value::Empty
    );
}

fn colored(source: ColorSource, tint: f64) -> Font {
    Font {
        color: Some(Color {
            rgb: None,
            source,
            tint,
        }),
        ..Font::default()
    }
}

#[test]
fn each_font_part_of_a_run_is_written_as_excel_writes_it_and_reads_back_whole() {
    let mut sans = RichRun::new("c");
    (sans.family, sans.charset, sans.scheme) = (Some(2), Some(1), Some("minor".to_owned()));
    sans.font.name = Some("Calibri".to_owned());
    let single = Font {
        underline: Some("single".to_owned()),
        ..Font::default()
    };
    let rows: Vec<(RichRun, &str)> = vec![
        (run("a", single), "<rPr><u/></rPr>"),
        (
            run("b", colored(ColorSource::Theme(4), 0.4)),
            r#"<rPr><color theme="4" tint="0.4"/></rPr>"#,
        ),
        (
            run("d", colored(ColorSource::Indexed(10), -0.25)),
            r#"<rPr><color indexed="10" tint="-0.25"/></rPr>"#,
        ),
        (
            run("e", colored(ColorSource::Auto, 0.0)),
            r#"<rPr><color auto="1"/></rPr>"#,
        ),
        (
            sans,
            r#"<rPr><rFont val="Calibri"/><family val="2"/><charset val="1"/><scheme val="minor"/></rPr>"#,
        ),
    ];
    let mut workbook = workbook_with_sheet(&format!("<worksheet {MAIN}><sheetData/></worksheet>"));
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    for (position, (written, _)) in rows.iter().enumerate() {
        let cell = format!("A{}", position + 1);
        sheet.set_rich_text(&cell, vec![written.clone()]).unwrap();
    }
    let saved = workbook.to_bytes().unwrap();
    let strings = part_text(&saved, "xl/sharedStrings.xml");
    let mut reread = Workbook::from_bytes(&saved).unwrap();
    for (position, (written, properties)) in rows.iter().enumerate() {
        let item = format!("<si><r>{properties}<t>{}</t></r></si>", written.text);
        assert!(strings.contains(&item), "{item} in {strings}");
        let cell = format!("A{}", position + 1);
        let read = reread.sheet_at(0).unwrap().cell(&cell).unwrap();
        let [back] = read.runs.as_slice() else {
            panic!("one run in {cell}");
        };
        let source = |run: &RichRun| run.font.color.as_ref().map(|c| (c.source, c.tint));
        assert_eq!(source(written), source(back), "{cell}");
        assert_eq!(
            (
                &written.font.underline,
                written.family,
                written.charset,
                &written.scheme
            ),
            (
                &back.font.underline,
                back.family,
                back.charset,
                &back.scheme
            ),
            "{cell}"
        );
        // What was read writes back as it was, the same item reused.
        let copy = format!("C{}", position + 1);
        let mut sheet = reread.sheet_at_mut(0).unwrap();
        sheet.set_rich_text(&copy, read.runs.clone()).unwrap();
        assert_eq!(
            reread.sheet_at(0).unwrap().cell(&copy).unwrap().runs,
            read.runs,
            "{copy}"
        );
    }
    let copied = part_text(&reread.to_bytes().unwrap(), "xl/sharedStrings.xml");
    assert_eq!(copied.matches("<si>").count(), rows.len(), "{copied}");
}

#[test]
fn an_escape_is_read_in_its_own_text_so_the_value_and_the_runs_agree() {
    let mut workbook = workbook_with_sheet(&format!("<worksheet {MAIN}><sheetData/></worksheet>"));
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    let bold = Font {
        bold: true,
        ..Font::default()
    };
    // An escape split over two runs is not one; one inside a run is written
    // escaped, as a plain text is.
    let split = vec![RichRun::new("_x00"), run("41_", bold.clone())];
    sheet.set_rich_text("A1", split).unwrap();
    let whole = vec![RichRun::new("a _x0041_"), run("b", bold)];
    sheet.set_rich_text("A2", whole).unwrap();
    let saved = workbook.to_bytes().unwrap();
    let strings = part_text(&saved, "xl/sharedStrings.xml");
    assert!(
        strings.contains("<t>_x00</t>") && strings.contains("a _x005F_x0041_</t>"),
        "{strings}"
    );
    let reread = Workbook::from_bytes(&saved).unwrap();
    for (cell, value, read) in [
        ("A1", "_x0041_", [r#""_x00""#, r#""41_" bold"#]),
        ("A2", "a _x0041_b", [r#""a _x0041_""#, r#""b" bold"#]),
    ] {
        let at = reread.sheet_at(0).unwrap().cell(cell).unwrap();
        assert_eq!(at.value, Value::Text(value.to_owned()), "{cell}");
        assert_eq!(runs(&reread, cell), read, "{cell}");
    }
    // An inline string reads the same way.
    let inline = workbook_with_strings(
        r#"<c r="A1" t="inlineStr"><is><r><t>_x00</t></r><r><t>41_</t></r></is></c>"#,
        "<si><t>x</t></si>",
    );
    let at = inline.sheet_at(0).unwrap().cell("A1").unwrap();
    assert_eq!(at.value, Value::Text("_x0041_".to_owned()));
}
