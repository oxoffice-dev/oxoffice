//! Fields (inserting, reading, updating, `update_fields_on_open`), bookmarks,
//! cross-references, captions with SEQ numbering and tables of contents.

use oxoffice_docx::{
    CaptionOptions, ContentLocation, CrossReferenceOptions, Document, Field, FieldDateTime,
    FieldEvaluationContext, FieldKind, FieldOutcome, ParagraphItemRef, RenderOptions, RevisionView,
    RunItemRef, RunPosition, RunRange, SequenceOptions, StoryId, StoryItemKind, StoryKind,
    StoryRunPosition, StoryRunRange, TabAlignment, TabLeader, TableOfFiguresOptions,
    TocRebuildReport,
};

use crate::support::{doc_with, doc_with_body, reopen, text_box_run, texts};

/// Every field held by a body run, as (kind, instruction, cached result).
fn field_list(doc: &Document) -> Vec<(FieldKind, String, String)> {
    let mut fields = Vec::new();
    for paragraph in doc.paragraphs() {
        for run in paragraph.runs() {
            for item in run.items() {
                if let RunItemRef::Field(field) = item {
                    fields.push((
                        field.kind(),
                        field.instruction().to_owned(),
                        field.cached_result().to_owned(),
                    ));
                }
            }
        }
    }
    fields
}

fn story(doc: &Document, kind: StoryKind) -> StoryId {
    doc.stories()
        .expect("stories are listed")
        .into_iter()
        .find(|story| story.kind() == kind)
        .unwrap_or_else(|| panic!("no {kind:?} story"))
}

/// The location of the first paragraph of a story whose text is `text`.
fn paragraph_at(doc: &Document, kind: StoryKind, text: &str) -> ContentLocation {
    doc.story_items(&story(doc, kind))
        .expect("story items are listed")
        .into_iter()
        .find(|item| {
            item.kind() == StoryItemKind::Paragraph
                && item.text().expect("item text").as_deref() == Some(text)
        })
        .unwrap_or_else(|| panic!("no {kind:?} paragraph {text:?}"))
        .location()
        .clone()
}

/// A run boundary in the body paragraph whose text is `text`.
fn body_position(doc: &Document, text: &str, run_index: usize) -> StoryRunPosition {
    StoryRunPosition {
        location: paragraph_at(doc, StoryKind::Body, text),
        run_index,
    }
}

/// Runs `start_run..end_run` from body child `start` to body child `end`.
fn runs(start: usize, start_run: usize, end: usize, end_run: usize) -> RunRange {
    RunRange {
        start: RunPosition {
            body_index: start,
            run_index: start_run,
        },
        end: RunPosition {
            body_index: end,
            run_index: end_run,
        },
    }
}

/// The main-story bookmarks as (name, text).
fn bookmark_list(doc: &Document) -> Vec<(String, String)> {
    doc.bookmarks()
        .iter()
        .map(|bookmark| {
            (
                bookmark.name().unwrap_or_default().to_owned(),
                bookmark.text().to_owned(),
            )
        })
        .collect()
}

/// The body hyperlinks as (text, internal anchor).
fn link_anchors(doc: &Document) -> Vec<(String, String)> {
    doc.links()
        .into_iter()
        .map(|link| (link.text, link.anchor.unwrap_or_default()))
        .collect()
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

fn merge_context(values: &[(&str, &str)]) -> FieldEvaluationContext {
    FieldEvaluationContext {
        merge_fields: pairs(values).into_iter().collect(),
        ..Default::default()
    }
}

fn no_context() -> FieldEvaluationContext {
    FieldEvaluationContext::default()
}

// ---- Fields ----

/// The text of the first hyperlink of a body paragraph.
fn link_text(doc: &Document, paragraph: usize) -> String {
    doc.paragraph(paragraph)
        .unwrap()
        .items()
        .find_map(|item| match item {
            ParagraphItemRef::Hyperlink(link) => Some(link.text()),
            _ => None,
        })
        .expect("the paragraph holds a link")
}

#[test]
fn a_simple_field_inside_a_hyperlink_reads_after_a_reopen() {
    let mut doc = Document::new();
    doc.add_paragraph("")
        .add_internal_hyperlink("See page ", "total", None)
        .add_field("PAGEREF total", "2")
        .unwrap();
    doc.add_paragraph("")
        .add_internal_hyperlink("", "total", None)
        .add_field("PAGEREF total", "2")
        .unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(
        texts(&doc),
        ["See page 2", "2"],
        "the link keeps the field result after a reopen"
    );
    assert_eq!(link_text(&doc, 0), "See page 2");
    assert_eq!(link_text(&doc, 1), "2", "alone in the link run");
}

#[test]
fn a_simple_field_inside_a_hyperlink_in_a_file_reads_and_saves_as_written() {
    // As a file writes it: a w:fldSimple with its result, and an empty one.
    let body = r#"<w:p><w:hyperlink w:anchor="total"><w:r><w:t xml:space="preserve">See page </w:t></w:r><w:fldSimple w:instr=" PAGEREF total "><w:r><w:t>2</w:t></w:r></w:fldSimple><w:r><w:t xml:space="preserve"> of </w:t></w:r><w:fldSimple w:instr=" NUMPAGES "/></w:hyperlink></w:p>"#;
    let mut doc = doc_with_body(body);
    let reopened = reopen(&mut doc);
    for doc in [&doc, &reopened] {
        assert_eq!(texts(doc), ["See page 2 of "]);
        assert_eq!(link_text(doc, 0), "See page 2 of ");
        let mut fields = Vec::new();
        for run in doc.paragraph(0).unwrap().runs() {
            for item in run.items() {
                if let RunItemRef::Field(field) = item {
                    fields.push((field.kind(), field.instruction().trim().to_owned()));
                }
            }
        }
        assert_eq!(
            fields,
            [
                (FieldKind::Simple, "PAGEREF total".to_owned()),
                (FieldKind::Simple, "NUMPAGES".to_owned())
            ]
        );
    }
    // An edit in the paragraph writes the link again, its fields in place.
    doc.paragraph_mut(0).unwrap().add_run(" tail");
    let package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let part = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
    let link = &xml[xml.find("<w:hyperlink").unwrap()..xml.find("</w:hyperlink>").unwrap()];
    let pageref = link
        .find("PAGEREF total")
        .expect("the PAGEREF stays in the link");
    let numpages = link
        .find("NUMPAGES")
        .expect("the NUMPAGES stays in the link");
    assert!(pageref < numpages, "{link}");
    assert_eq!(texts(&reopen(&mut doc)), ["See page 2 of  tail"]);

    // The story items read the field result, and a comparison of the file
    // with its own copy runs.
    let doc = doc_with_body(body);
    let items: Vec<_> = doc
        .story_items(&story(&doc, StoryKind::Body))
        .unwrap()
        .into_iter()
        .filter_map(|item| item.text().unwrap())
        .collect();
    // As for a simple field directly in a paragraph: the paragraph, then
    // the field with its result.
    assert_eq!(items, ["See page 2 of ", "2"]);
    let mut compared = doc_with_body(body);
    compared
        .compare(&doc_with_body(body), "Ana", "2026-01-01T00:00:00Z")
        .unwrap();
    assert_eq!(texts(&compared), ["See page 2 of "]);
    // A comparison with an edit in the link's text maps the link's runs,
    // its fields included.
    let mut compared = doc_with_body(body);
    compared
        .compare(
            &doc_with_body(&body.replace(" of </w:t>", " out of </w:t>")),
            "Ana",
            "2026-01-01T00:00:00Z",
        )
        .unwrap();
    assert_eq!(texts(&compared), ["See page 2 out of "]);
}

#[test]
fn a_word_complex_field_split_over_runs_reads_as_one_field() {
    // Word splits the instruction and the result over runs and marks the
    // field dirty when it wants it updated.
    let mut doc = doc_with_body(
        r#"<w:p><w:r w:rsidR="00A1"><w:t xml:space="preserve">Page </w:t></w:r><w:r><w:fldChar w:fldCharType="begin" w:dirty="true"/></w:r><w:r><w:instrText xml:space="preserve"> PA</w:instrText></w:r><w:r w:rsidR="00A2"><w:instrText xml:space="preserve">GE \* MERGEFORMAT </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r w:rsidR="00A3"><w:t>1</w:t></w:r><w:r w:rsidR="00A4"><w:t>2</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> of the report</w:t></w:r></w:p>"#,
    );
    let check = |doc: &Document| {
        assert_eq!(texts(doc), ["Page 12 of the report"]);
        let mut seen = Vec::new();
        for run in doc.paragraph(0).unwrap().runs() {
            for item in run.items() {
                if let RunItemRef::Field(field) = item {
                    seen.push((
                        field.kind(),
                        field.name().to_owned(),
                        field.instruction().to_owned(),
                        field.cached_result().to_owned(),
                        field.dirty(),
                    ));
                }
            }
        }
        assert_eq!(
            seen,
            [(
                FieldKind::Complex,
                "PAGE".to_owned(),
                r"PAGE \* MERGEFORMAT".to_owned(),
                "12".to_owned(),
                Some(true)
            )]
        );
    };
    check(&doc);
    check(&reopen(&mut doc));
}

#[test]
fn a_field_needs_a_name_and_xml_text() {
    let mut doc = doc_with(&["Body"]);
    let mut paragraph = doc.paragraph_mut(0).unwrap();
    let error = paragraph
        .add_run("")
        .add_field("  ", "x")
        .unwrap_err()
        .to_string();
    assert!(error.contains("field name"), "{error}");
    let error = paragraph
        .add_run("")
        .add_field("PAGE\u{1}", "x")
        .unwrap_err()
        .to_string();
    assert!(error.contains("U+0001"), "{error}");
    assert!(field_list(&doc).is_empty());
    assert_eq!(texts(&reopen(&mut doc)), ["Body"]);
}

#[test]
fn updating_fields_fills_date_file_name_and_merge_fields_from_the_context() {
    let mut doc = Document::new();
    for (label, instruction, stored) in [
        ("Date: ", r#"DATE \@ "yyyy-MM-dd""#, "2000-01-01"),
        ("File: ", "FILENAME", "old.docx"),
        ("Dear ", "MERGEFIELD Name", "«Name»"),
        ("City: ", "MERGEFIELD City", "«City»"),
    ] {
        doc.add_paragraph(label)
            .add_run("")
            .add_field(instruction, stored)
            .unwrap();
    }
    let context = FieldEvaluationContext {
        now: Some(FieldDateTime {
            year: 2026,
            month: 9,
            day: 15,
            hour: 10,
            minute: 30,
            second: 0,
        }),
        file_name: Some("report.docx".into()),
        ..merge_context(&[("Name", "Zoë Ångström")])
    };

    // Evaluation only reports: the stored results stay until an update.
    let outcomes: Vec<FieldOutcome> = doc
        .evaluate_fields(&context)
        .unwrap()
        .into_iter()
        .map(|field| field.outcome)
        .collect();
    assert_eq!(outcomes[0], FieldOutcome::Resolved("2026-09-15".into()));
    assert_eq!(outcomes[1], FieldOutcome::Resolved("report.docx".into()));
    assert_eq!(outcomes[2], FieldOutcome::Resolved("Zoë Ångström".into()));
    // A value missing from the context keeps what the document shows.
    assert!(
        matches!(&outcomes[3], FieldOutcome::KeepStored { diagnostic } if diagnostic.contains("City was not supplied")),
        "{:?}",
        outcomes[3]
    );

    let bytes = doc.to_bytes_with_field_updates(&context).unwrap();
    let doc = Document::from_bytes(&bytes).unwrap();
    assert_eq!(
        texts(&doc),
        [
            "Date: 2026-09-15",
            "File: report.docx",
            "Dear Zoë Ångström",
            "City: «City»"
        ]
    );
    assert_eq!(field_list(&doc)[2].1, "MERGEFIELD Name");
}

#[test]
fn a_locked_field_keeps_its_result_on_update() {
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin" w:fldLock="true"/></w:r><w:r><w:instrText>DATE \@ "yyyy"</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1999</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
        <w:p><w:fldSimple w:instr=" DATE \@ &quot;yyyy&quot; " w:fldLock="true"><w:r><w:t>1998</w:t></w:r></w:fldSimple></w:p>"#,
    );
    let context = FieldEvaluationContext {
        now: Some(FieldDateTime {
            year: 2026,
            month: 1,
            day: 2,
            hour: 3,
            minute: 4,
            second: 5,
        }),
        ..Default::default()
    };
    doc.update_fields(&context).unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["1999", "1998"]);
    let mut locked = Vec::new();
    for paragraph in doc.paragraphs() {
        for run in paragraph.runs() {
            for item in run.items() {
                if let RunItemRef::Field(field) = item {
                    locked.push(field.locked());
                }
            }
        }
    }
    assert_eq!(locked, [Some(true), Some(true)]);
}

#[test]
fn page_fields_take_their_numbers_from_the_layout_except_in_a_footer() {
    let mut doc = doc_with(&["Page one"]);
    doc.add_paragraph("Page ")
        .page_break_before(true)
        .add_run("")
        .add_field("PAGE", "7")
        .unwrap();
    let mut paragraph = doc.paragraph_mut(1).unwrap();
    paragraph.add_run(" of ");
    paragraph.add_run("").add_field("NUMPAGES", "9").unwrap();
    doc.set_footer("Footer page ");
    let footer = paragraph_at(&doc, StoryKind::Footer, "Footer page ");
    doc.insert_field(
        &StoryRunPosition {
            location: footer,
            run_index: 1,
        },
        Field::new("PAGE", "?"),
    )
    .unwrap();

    let report = doc.update_layout_backed_fields().unwrap();
    assert_eq!((report.page_fields, report.num_pages_fields), (1, 1));
    // Word keeps the stored result of a header or footer PAGE field and
    // draws the live number, so the footer field keeps its result.
    assert!(
        report
            .diagnostics
            .iter()
            .any(|line| line.contains("Word preserves dynamic header and footer caches")),
        "{:?}",
        report.diagnostics
    );
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["Page one", "Page 2 of 2"]);
    paragraph_at(&doc, StoryKind::Footer, "Footer page ?");
}

#[test]
fn updating_page_fields_keeps_a_table_of_contents_entry_saved_by_libreoffice() {
    // LibreOffice writes the whole entry as the result of its PAGEREF; Word
    // writes the page number alone.
    let entry = |result: &str| {
        format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">PAGEREF _Toc1 \h</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r>{result}</w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        )
    };
    // Word's `\p` writes "on page N", which is not computed either.
    let relative = entry("<w:t>on page 7</w:t>").replace(r"PAGEREF _Toc1 \h", r"PAGEREF _Toc1 \p");
    let mut doc = doc_with_body(&format!(
        r#"{}{}{relative}<w:p><w:bookmarkStart w:id="1" w:name="_Toc1"/><w:r><w:t>Motivation</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#,
        entry("<w:t>1.1</w:t><w:tab/><w:t>Motivation</w:t><w:tab/><w:t>7</w:t>"),
        entry("<w:t>7</w:t>"),
    ));
    let report = doc.update_layout_backed_fields().unwrap();
    assert_eq!(report.page_reference_fields, 1, "{:?}", report.diagnostics);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|line| line.contains("retained cache: the result holds more than a page number")),
        "{:?}",
        report.diagnostics
    );
    assert!(
        report
            .diagnostics
            .iter()
            .any(|line| line.contains(r"retained cache: unsupported switch \p")),
        "{:?}",
        report.diagnostics
    );
    let doc = reopen(&mut doc);
    assert_eq!(
        texts(&doc),
        ["1.1\tMotivation\t7", "1", "on page 7", "Motivation"]
    );
}

#[test]
fn update_fields_on_open_is_set_cleared_and_removed() {
    let mut doc = Document::new();
    assert_eq!(doc.update_fields_on_open(), None);
    for value in [Some(true), Some(false), None] {
        doc.set_update_fields_on_open(value).unwrap();
        doc = reopen(&mut doc);
        assert_eq!(doc.update_fields_on_open(), value);
    }
}

#[test]
fn an_if_field_whose_quoted_operand_joins_text_and_a_nested_field_is_updated() {
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> IF "Mr </w:instrText></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> MERGEFIELD Name </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>«Name»</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:instrText xml:space="preserve">" = "Mr Smith" "Known" "Unknown" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Unknown</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    );
    doc.update_fields(&merge_context(&[("Name", "Smith")]))
        .unwrap();
    assert_eq!(
        texts(&doc),
        ["Known"],
        "the IF field compares the text joined to its nested field"
    );
}

/// A complex field with one result run.
fn complex_field(instruction: &str, result: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instruction} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{result}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}

/// A simple field with one result run.
fn simple_field(instruction: &str, result: &str) -> String {
    format!(
        r#"<w:fldSimple w:instr=" {instruction} "><w:r><w:t>{result}</w:t></w:r></w:fldSimple>"#
    )
}

/// A paragraph that is the bookmark `name` around `content`.
fn bookmarked(id: u32, name: &str, content: &str) -> String {
    format!(
        r#"<w:p><w:bookmarkStart w:id="{id}" w:name="{name}"/>{content}<w:bookmarkEnd w:id="{id}"/></w:p>"#
    )
}

fn plain(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

/// The paragraph texts after each of three updates and after a reopen.
fn texts_over_updates(body: &str) -> Vec<Vec<String>> {
    let mut doc = doc_with_body(body);
    let mut rounds = Vec::new();
    for _ in 0..3 {
        doc.update_fields(&no_context()).unwrap();
        rounds.push(texts(&doc));
    }
    rounds.push(texts(&reopen(&mut doc)));
    rounds
}

#[test]
fn a_ref_evaluates_to_its_bookmark_as_a_reader_sees_it() {
    let doc = doc_with_body(&format!(
        "{}<w:p>{}</w:p>",
        bookmarked(
            0,
            "b",
            &(plain("X ") + &simple_field("QUOTE 5", "5") + &simple_field("REF b", "old"))
        ),
        complex_field("REF b", "old")
    ));
    let outcomes = doc
        .evaluate_fields(&no_context())
        .unwrap()
        .into_iter()
        .map(|evaluation| evaluation.outcome)
        .collect::<Vec<_>>();
    assert!(
        outcomes.contains(&FieldOutcome::Resolved("X 5".into())),
        "{outcomes:?}"
    );
}

#[test]
fn a_ref_to_a_footnote_bookmark_that_refers_to_itself_is_stable() {
    let mut doc = Document::new();
    let id = doc.add_footnote("NOTE");
    doc.add_paragraph("See").add_footnote_ref(id);
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let notes = package
        .zip_entries()
        .unwrap()
        .into_iter()
        .map(|(name, _)| format!("/{name}"))
        .find(|name| name.ends_with("footnotes.xml"))
        .expect("a footnotes part");
    let xml = String::from_utf8(package.get_part(&notes).unwrap().to_vec()).unwrap();
    let edited = xml.replacen(
        "NOTE</w:t></w:r>",
        &format!(
            r#"NOTE</w:t></w:r><w:bookmarkStart w:id="90" w:name="fn"/>{}{}<w:bookmarkEnd w:id="90"/>"#,
            plain("N "),
            simple_field("REF fn", "old")
        ),
        1,
    );
    assert_ne!(edited, xml, "the note holds the bookmark");
    package.set_part(&notes, edited.into_bytes());
    let body = package.main_document_part().unwrap();
    let main = String::from_utf8(package.get_part(&body).unwrap().to_vec()).unwrap();
    let main = main.replacen(
        "<w:sectPr",
        &format!("<w:p>{}</w:p><w:sectPr", complex_field("REF fn", "old")),
        1,
    );
    package.set_part(&body, main.into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut doc = Document::from_bytes(&out.into_inner()).unwrap();
    for _ in 0..3 {
        doc.update_fields(&no_context()).unwrap();
        assert_eq!(texts(&doc).last().unwrap(), "N ");
    }
}

#[test]
fn a_ref_draws_its_bookmark_as_a_reader_sees_it() {
    // Drawn without an update: the layout reads the bookmark itself.
    let dropdown = word_dropdown(r#"<w:result w:val="1"/>"#);
    for (body, drawn) in [
        (
            format!(
                "{}<w:p>{}</w:p>",
                bookmarked(
                    0,
                    "total",
                    &(plain("Total: ") + &simple_field("QUOTE 5", "5"))
                ),
                complex_field("REF total", "old")
            ),
            "Total: 5Total: 5",
        ),
        (
            format!(
                "{}<w:p>{}</w:p>",
                bookmarked(0, "PaymentTerms", &dropdown),
                complex_field("REF PaymentTerms", "old")
            ),
            "30 days30 days",
        ),
        // A REF to the bookmark itself, and two bookmarks that copy each
        // other, draw what update_fields writes.
        (
            bookmarked(0, "b", &(plain("X ") + &simple_field("REF b", "old"))),
            "X X ",
        ),
        (
            bookmarked(0, "a", &(plain("a ") + &simple_field("REF b", "x")))
                + &bookmarked(1, "b", &(plain("b ") + &simple_field("REF a", "y"))),
            "a b b a ",
        ),
    ] {
        assert_eq!(drawn_text(&doc_with_body(&body)), drawn, "{body}");
    }
}

#[test]
fn a_bookmark_start_with_no_end_is_no_bookmark_to_a_field() {
    // LibreOffice writes a start with no end beside a copied form field,
    // next to the whole bookmark of the same name (libreoffice/form.docx):
    // a field finds the whole bookmark, updated and drawn.
    let unclosed = format!(
        r#"<w:p><w:bookmarkStart w:id="9" w:name="Total"/>{}</w:p>"#,
        plain("Copy")
    );
    for instruction in ["REF total", r"REF total \f"] {
        let body = format!(
            "{unclosed}{}<w:p>{}</w:p>",
            bookmarked(0, "total", &plain("Total: 5")),
            complex_field(instruction, "old")
        );
        for round in texts_over_updates(&body) {
            assert_eq!(round, ["Copy", "Total: 5", "Total: 5"], "{instruction}");
        }
        assert_eq!(
            drawn_text(&doc_with_body(&body)),
            "CopyTotal: 5Total: 5",
            "{instruction}"
        );
    }
    // A page reference lands on the whole bookmark, not on the start with
    // no end a page later.
    let mut doc = doc_with_body(&format!(
        r#"<w:p>{}</w:p>{}<w:p><w:r><w:br w:type="page"/></w:r></w:p>{unclosed}"#,
        complex_field("PAGEREF total", "?"),
        bookmarked(0, "total", &plain("Total: 5")),
    ));
    doc.update_layout_backed_fields().unwrap();
    assert_eq!(texts(&reopen(&mut doc))[0], "1");
    // A list item holding a start with no end gives the bookmark neither
    // its number nor its place.
    let mut doc = Document::new();
    let definition = doc
        .add_numbering_definition(&[oxoffice_docx::ListLevel::decimal()])
        .unwrap();
    let list = doc.add_numbering_instance(definition, &[]).unwrap();
    doc.add_paragraph("First").numbering(list, 0);
    doc.add_paragraph("Second").numbering(list, 0);
    doc.add_bookmark("Clause", runs(0, 0, 0, 1)).unwrap();
    for instruction in [r"REF clause \n \h", r"REF clause \p"] {
        doc.add_paragraph("See ")
            .add_run("")
            .add_field(instruction, "?")
            .unwrap();
    }
    let mut doc = with_main_xml(&mut doc, |xml| {
        xml.replacen(
            "Second</w:t></w:r>",
            r#"Second</w:t></w:r><w:bookmarkStart w:id="99" w:name="Clause"/>"#,
            1,
        )
    });
    assert!(
        drawn_text(&doc).ends_with("See 1See above"),
        "{}",
        drawn_text(&doc)
    );
    doc.update_fields(&no_context()).unwrap();
    assert_eq!(texts(&doc)[2..], ["See 1", "See above"]);
    // Nor does it lift the suppressed numbering of the bookmark's paragraph.
    let body = format!(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="0"/></w:numPr></w:pPr>{}</w:p><w:p><w:bookmarkStart w:id="9" w:name="Clause"/>{}</w:p><w:p>{}</w:p>"#,
        r#"<w:bookmarkStart w:id="0" w:name="Clause"/><w:r><w:t>Kept</w:t></w:r><w:bookmarkEnd w:id="0"/>"#,
        plain("Copy"),
        complex_field(r"REF clause \n", "?")
    );
    assert_eq!(texts_over_updates(&body)[3], ["Kept", "Copy", "0"]);
    // Nor does a sequence field find it by its bookmark operand.
    let body = format!(
        r#"<w:p><w:bookmarkStart w:id="9" w:name="Second"/>{}</w:p>{}<w:p>{}</w:p>"#,
        simple_field("SEQ Figure", "1"),
        bookmarked(0, "Second", &simple_field("SEQ Figure", "2")),
        complex_field("SEQ Figure SECOND", "?")
    );
    assert_eq!(texts_over_updates(&body)[3], ["1", "2", "2"]);
}

/// A copy of `doc` whose main part `edit` writes again.
fn with_main_xml(doc: &mut Document, edit: impl FnOnce(String) -> String) -> Document {
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let main = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&main).unwrap().to_vec()).unwrap();
    let edited = edit(xml.clone());
    assert_ne!(edited, xml, "the edit applies");
    package.set_part(&main, edited.into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn a_reference_written_in_another_case_reaches_its_bookmark() {
    // Word compares bookmark names without regard to case.
    let body = format!(
        "{}<w:p>{}</w:p>",
        bookmarked(0, "Total", &plain("Total: 5")),
        complex_field("REF TOTAL", "old")
    );
    assert_eq!(drawn_text(&doc_with_body(&body)), "Total: 5Total: 5");
    for round in texts_over_updates(&body) {
        assert_eq!(round, ["Total: 5", "Total: 5"]);
    }
    let formatted = format!(
        "{}<w:p>{}</w:p>",
        bookmarked(0, "Total", &plain("Total: 5")),
        complex_field(r"REF total \f \h", "old")
    );
    for round in texts_over_updates(&formatted) {
        assert_eq!(round, ["Total: 5", "Total: 5"], "{formatted}");
    }
    // A REF in another case to the bookmark around it is a self-reference
    // too, left out of the bookmark's value.
    assert_eq!(
        texts_over_updates(&bookmarked(
            0,
            "b",
            &(plain("X ") + &simple_field("REF B", "old"))
        ))[3],
        ["X X "]
    );

    let mut doc = doc_with(&["See page "]);
    doc.add_paragraph("Target").page_break_before(true);
    doc.add_bookmark("Target", runs(1, 0, 1, 1)).unwrap();
    doc.paragraph_mut(0)
        .unwrap()
        .add_run("")
        .add_field(r"PAGEREF TARGET \h", "?")
        .unwrap();
    let report = doc.update_layout_backed_fields().unwrap();
    assert_eq!(report.page_reference_fields, 1);
    assert_eq!(texts(&reopen(&mut doc)), ["See page 2", "Target"]);

    // A numbered reference reads the number of the bookmarked item.
    let mut doc = Document::new();
    let definition = doc
        .add_numbering_definition(&[oxoffice_docx::ListLevel::decimal()])
        .unwrap();
    let list = doc.add_numbering_instance(definition, &[]).unwrap();
    doc.add_paragraph("First").numbering(list, 0);
    doc.add_paragraph("Second").numbering(list, 0);
    doc.add_bookmark("Clause", runs(1, 0, 1, 1)).unwrap();
    doc.add_paragraph("See ")
        .add_run("")
        .add_field(r"REF CLAUSE \r \h", "?")
        .unwrap();
    doc.add_paragraph("See ")
        .add_run("")
        .add_field(r"REF clause \p", "?")
        .unwrap();
    let mut doc = reopen(&mut doc);
    doc.update_fields(&no_context()).unwrap();
    assert_eq!(texts(&doc)[2..], ["See 2", "See above"]);

    // A REF \f copies a header bookmark named in another case.
    let mut doc = doc_with(&["See "]);
    doc.set_header("Header words");
    let header = paragraph_at(&doc, StoryKind::Header, "Header words");
    let position = |run_index| StoryRunPosition {
        location: header.clone(),
        run_index,
    };
    doc.add_story_bookmark(
        "Head",
        StoryRunRange {
            start: position(0),
            end: position(1),
        },
    )
    .unwrap();
    doc.paragraph_mut(0)
        .unwrap()
        .add_run("")
        .add_field(r"REF HEAD \f \h", "?")
        .unwrap();
    let mut doc = reopen(&mut doc);
    doc.update_fields(&no_context()).unwrap();
    assert_eq!(texts(&doc), ["See Header words"]);

    // Two bookmarks whose names differ only in case are one name twice:
    // a REF to either keeps its stored result.
    let body = format!(
        "{}{}<w:p>{}</w:p>",
        bookmarked(0, "Total", &plain("A")),
        bookmarked(1, "TOTAL", &plain("B")),
        complex_field("REF total", "old")
    );
    assert_eq!(drawn_text(&doc_with_body(&body)), "ABold");
    for round in texts_over_updates(&body) {
        assert_eq!(round, ["A", "B", "old"]);
    }

    // So does a SEQ field's bookmark operand.
    let body = format!(
        "<w:p>{}</w:p>{}<w:p>{}</w:p>",
        simple_field("SEQ Figure", "?"),
        bookmarked(0, "Second", &simple_field("SEQ Figure", "?")),
        simple_field("SEQ Figure SECOND", "?")
    );
    let mut doc = doc_with_body(&body);
    doc.update_fields(&no_context()).unwrap();
    assert_eq!(texts(&doc), ["1", "2", "2"]);
}

#[test]
fn inserting_a_toc_takes_no_name_or_id_of_a_bookmark_between_paragraphs() {
    // A `_Toc1` bookmark starting between paragraphs.
    let mut doc = doc_with_body(concat!(
        r#"<w:bookmarkStart w:id="100" w:name="_Toc1"/><w:p><w:r><w:t>Note</w:t></w:r><w:bookmarkEnd w:id="100"/></w:p>"#,
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Scope</w:t></w:r></w:p>"#,
    ));
    doc.insert_toc(0, 1).unwrap();
    let bytes = doc.to_bytes().unwrap();
    let xml = String::from_utf8(crate::support::package_parts(&bytes)["word/document.xml"].clone())
        .unwrap();
    let starts: Vec<_> = xml
        .match_indices("<w:bookmarkStart ")
        .map(|(at, _)| &xml[at..at + xml[at..].find("/>").unwrap()])
        .collect();
    let attribute = |start: &str, name: &str| {
        let at = start.find(&format!(r#"{name}=""#)).unwrap() + name.len() + 2;
        start[at..at + start[at..].find('"').unwrap()].to_owned()
    };
    let names: std::collections::BTreeSet<_> = starts
        .iter()
        .map(|start| attribute(start, "w:name"))
        .collect();
    let ids: std::collections::BTreeSet<_> = starts
        .iter()
        .map(|start| attribute(start, "w:id"))
        .collect();
    assert_eq!(starts.len(), 2, "{xml}");
    assert_eq!((names.len(), ids.len()), (2, 2), "{starts:?}");
}

#[test]
fn a_ref_that_depends_on_its_own_bookmark_gives_the_same_text_on_every_update() {
    // Word refuses a bookmark self-reference: the REF's result is left out of
    // the bookmark's value, so it cannot grow from one update to the next.
    let if_around = |reference: &str| {
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> IF 1 = 1 "</w:instrText></w:r>{reference}<w:r><w:instrText xml:space="preserve">" "no" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>old</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
        )
    };
    for (body, expected) in [
        (
            bookmarked(0, "b", &(plain("X ") + &simple_field("REF b", "old"))),
            vec!["X X "],
        ),
        (
            bookmarked(0, "b", &(plain("X ") + &complex_field("REF b", "old"))),
            vec!["X X "],
        ),
        (
            bookmarked(
                0,
                "b",
                &(plain("X ") + &if_around(&complex_field("REF b", "in"))),
            ),
            vec!["X X "],
        ),
        (
            bookmarked(0, "a", &(plain("a ") + &simple_field("REF b", "x")))
                + &bookmarked(1, "b", &(plain("b ") + &simple_field("REF a", "y"))),
            vec!["a b ", "b a "],
        ),
    ] {
        let rounds = texts_over_updates(&body);
        for round in &rounds {
            assert_eq!(round, &expected, "{body}: {rounds:?}");
        }
    }
}

#[test]
fn a_tracked_deletion_of_its_only_citation_leaves_a_category_empty() {
    let ta = |category: u8| {
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:{{text}} xml:space="preserve"> TA \l "Case {category}" \s "C{category}" \c {category} </w:{{text}}></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
        )
    };
    let deleted = format!(
        r#"<w:del w:id="9" w:author="A" w:date="2026-01-01T00:00:00Z">{}</w:del>"#,
        ta(2).replace("{text}", "delInstrText")
    );
    // A later citation marked with its short form alone, as Word's Mark All
    // writes it, has no category of its own.
    let short = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TA \s "C1" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let mut doc = doc_with_body(&format!(
        "<w:p>{}{deleted}{short}</w:p><w:p>{}</w:p>",
        ta(1).replace("{text}", "instrText"),
        plain("End")
    ));
    let end = ContentLocation::end(body_story(&doc));
    doc.insert_table_of_authorities(&end, &Default::default())
        .unwrap();
    let categories = field_list(&doc)
        .into_iter()
        .filter(|(_, instruction, _)| instruction.starts_with("TOA"))
        .map(|(_, instruction, _)| instruction)
        .collect::<Vec<_>>();
    assert_eq!(categories.len(), 1, "{categories:?}");
    assert!(categories[0].contains(r"\c 1"), "{categories:?}");

    let mut doc = doc_with_body(&format!("<w:p>{}{deleted}</w:p>", plain("Body")));
    let end = ContentLocation::end(body_story(&doc));
    let error = doc
        .insert_table_of_authorities(&end, &Default::default())
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("no populated authority category"),
        "{error}"
    );
}

/// An IF field whose bookmark starts among its instruction runs, as
/// LibreOffice writes a form field's bookmark, with LibreOffice's empty runs.
const FIELD_WITH_INSTRUCTION_BOOKMARK: &str = r#"<w:p><w:r><w:t xml:space="preserve">Before </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> IF 1 = 1 "new" "no" </w:instrText></w:r><w:bookmarkStart w:id="0" w:name="Mark"/><w:r></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>old</w:t></w:r><w:r></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r></w:r><w:bookmarkEnd w:id="0"/><w:r><w:t xml:space="preserve"> after</w:t></w:r></w:p>"#;

/// The main part's body, from `<w:body>` to the section properties.
fn saved_body(doc: &mut Document) -> String {
    let package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(
        doc.to_bytes().expect("document saves"),
    ))
    .expect("package opens");
    let part = package.main_document_part().expect("main document part");
    let xml = String::from_utf8(package.get_part(&part).expect("main part").to_vec())
        .expect("main part is UTF-8");
    let start = xml.find("<w:body>").expect("body start");
    let end = xml.find("<w:sectPr").expect("section properties");
    xml[start..end].to_owned()
}

#[test]
fn a_complex_field_with_a_bookmark_before_its_result_is_read_and_updated() {
    for body in [
        FIELD_WITH_INSTRUCTION_BOOKMARK.to_owned(),
        // At the start of the result, as LibreOffice writes a drop-down's.
        FIELD_WITH_INSTRUCTION_BOOKMARK
            .replace(r#"<w:bookmarkStart w:id="0" w:name="Mark"/>"#, "")
            .replace(
                r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
                r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:bookmarkStart w:id="0" w:name="Mark"/>"#,
            ),
    ] {
        let mut doc = doc_with_body(&body);
        assert_eq!(
            field_list(&doc),
            [(FieldKind::Complex, r#"IF 1 = 1 "new" "no""#.into(), "old".into())]
        );
        let bookmark_text = |doc: &Document| {
            doc.bookmarks()
                .iter()
                .map(|bookmark| (bookmark.name().map(str::to_owned), bookmark.text().to_owned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(bookmark_text(&doc), [(Some("Mark".into()), "old".into())]);
        assert_eq!(saved_body(&mut doc), format!("<w:body>{body}"), "saved unchanged");

        assert_eq!(
            doc.update_fields(&FieldEvaluationContext::default())
                .unwrap(),
            1
        );
        assert_eq!(texts(&doc), ["Before new after"]);
        assert_eq!(bookmark_text(&doc), [(Some("Mark".into()), "new".into())]);
        let saved = saved_body(&mut doc);
        assert_eq!(
            saved,
            format!("<w:body>{body}")
                .replace(r#"w:fldCharType="begin"/>"#, r#"w:fldCharType="begin" w:dirty="0"/>"#)
                .replace("<w:t>old</w:t>", "<w:t>new</w:t>"),
            "the bookmark keeps its place"
        );
        let reopened = reopen(&mut doc);
        assert_eq!(bookmark_text(&reopened), [(Some("Mark".into()), "new".into())]);
    }
}

#[test]
fn a_bookmark_after_a_picture_a_field_shows_keeps_its_place() {
    // The picture in the result is displayed: a bookmark after it does not
    // read at the field's start.
    let body = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> INCLUDEPICTURE "x.png" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:pict><v:rect xmlns:v="urn:schemas-microsoft-com:vml" style="width:10pt;height:10pt"/></w:pict></w:r><w:bookmarkStart w:id="0" w:name="After"/><w:r></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t>tail</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#;
    let doc = doc_with_body(body);
    let starts = doc
        .bookmarks()
        .iter()
        .map(|bookmark| bookmark.range().expect("a whole bookmark").start.run_index)
        .collect::<Vec<_>>();
    assert_ne!(starts, [0], "the bookmark does not start before the field");
}

/// A complex field with this instruction, `{ ... }` marking each nested
/// MERGEFIELD by name, and this stored result.
fn merge_instruction_field(instruction: &str, result: &str) -> String {
    let mut runs = String::from(r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#);
    let mut rest = instruction;
    while let Some(open) = rest.find('{') {
        let close = rest[open..].find('}').expect("closed nested field") + open;
        runs.push_str(&format!(
            r#"<w:r><w:instrText xml:space="preserve">{}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> MERGEFIELD {} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>«x»</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
            &rest[..open],
            rest[open + 1..close].trim()
        ));
        rest = &rest[close + 1..];
    }
    runs.push_str(&format!(
        r#"<w:r><w:instrText xml:space="preserve">{rest}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{result}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    ));
    format!("<w:p>{runs}</w:p>")
}

#[test]
fn an_operand_joining_nested_fields_is_their_results_joined() {
    let context = merge_context(&[("First", "Ada"), ("Last", "Lovelace"), ("Qty", "4")]);
    for (instruction, expected) in [
        // Two nested fields with a space between them, quoted.
        (
            r#" IF "{First} {Last}" = "Ada Lovelace" "yes" "no" "#,
            "yes",
        ),
        // Text and a nested field side by side, without quotes.
        (" = {Qty}*2 ", "8"),
        // Two nested fields side by side, without quotes.
        (r#" IF {First}{Last} = "AdaLovelace" "yes" "no" "#, "yes"),
        // The field name written against a nested field, as Word's Ctrl+F9
        // leaves it.
        (" ={Qty}*2 ", "8"),
        (r#" IF{First} = "Ada" "yes" "no" "#, "yes"),
    ] {
        let mut doc = doc_with_body(&merge_instruction_field(instruction, "old"));
        doc.update_fields(&context).unwrap();
        assert_eq!(texts(&doc), [expected], "{instruction}");
        // Saved and opened again, the same operands evaluate the same way.
        let mut doc = reopen(&mut doc);
        doc.update_fields(&context).unwrap();
        assert_eq!(texts(&doc), [expected], "{instruction} after a reopen");
    }
}

#[test]
fn a_joined_operand_without_one_nested_result_keeps_the_stored_result() {
    let mut doc = doc_with_body(&merge_instruction_field(
        r#" IF "Mr {Name}" = "Mr Smith" "Known" "Unknown" "#,
        "stored",
    ));
    let outcome = doc
        .evaluate_fields(&no_context())
        .unwrap()
        .remove(0)
        .outcome;
    let FieldOutcome::KeepStored { diagnostic } = outcome else {
        panic!("a missing merge field keeps the stored result: {outcome:?}");
    };
    assert!(
        diagnostic.contains("nested field was not resolved"),
        "{diagnostic}"
    );
    doc.update_fields(&no_context()).unwrap();
    assert_eq!(texts(&doc), ["stored"]);
}

#[test]
fn a_new_field_with_a_joined_operand_is_written_and_read_back() {
    use oxoffice_docx_oxml::text::{FieldArgument, FieldForm, FieldInstruction};
    let instruction = FieldInstruction::new(
        "IF",
        vec![
            // Text with a quote and a backslash, then a nested field.
            FieldArgument::Joined(vec![
                FieldArgument::Text(r#"Mr "\ "#.into()),
                FieldArgument::Nested(Box::new(Field::new("MERGEFIELD Name", "«Name»"))),
            ]),
            FieldArgument::Text("=".into()),
            FieldArgument::Text(r#"Mr "\ Smith"#.into()),
            FieldArgument::Text("Known".into()),
            FieldArgument::Text("Unknown".into()),
        ],
        Vec::new(),
    )
    .unwrap();
    let field = Field::from_instruction(instruction, FieldForm::Complex, Vec::new()).unwrap();
    let mut doc = doc_with(&["x"]);
    doc.insert_field(&body_position(&doc, "x", 1), field)
        .unwrap();
    let mut doc = reopen(&mut doc);
    doc.update_fields(&merge_context(&[("Name", "Smith")]))
        .unwrap();
    assert_eq!(texts(&doc), ["xKnown"]);
}

#[test]
fn a_new_joined_operand_needs_a_nested_field_and_no_adjacent_text() {
    use oxoffice_docx_oxml::text::{FieldArgument, FieldInstruction};
    let nested = || FieldArgument::Nested(Box::new(Field::new("MERGEFIELD Name", "x")));
    let text = |value: &str| FieldArgument::Text(value.into());
    for pieces in [
        Vec::new(),
        vec![nested()],
        vec![text("a"), text("b")],
        vec![text("a"), text("b"), nested()],
        vec![text(""), nested()],
    ] {
        let joined = FieldArgument::Joined(pieces);
        assert!(
            FieldInstruction::new("QUOTE", vec![joined.clone()], Vec::new()).is_err(),
            "{joined:?}"
        );
    }
    let joined = FieldArgument::Joined(vec![text("a"), nested()]);
    assert!(FieldInstruction::new("QUOTE", vec![joined], Vec::new()).is_ok());
}

// ---- Sequences and captions ----

#[test]
fn a_sequence_needs_a_word_identifier_and_consistent_switches() {
    let mut doc = doc_with(&["Table "]);
    let position = body_position(&doc, "Table ", 1);
    for (identifier, options, message) in [
        (
            "1Table",
            SequenceOptions::default(),
            "invalid Word reference",
        ),
        (
            "My Table",
            SequenceOptions::default(),
            "invalid Word reference",
        ),
        (
            "Table",
            SequenceOptions {
                repeat: true,
                restart: Some(1),
                ..Default::default()
            },
            "mutually exclusive",
        ),
        (
            "Table",
            SequenceOptions {
                restart_heading: Some(10),
                ..Default::default()
            },
            "heading level",
        ),
    ] {
        let error = doc
            .insert_sequence(&position, identifier, &options)
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{identifier}: {error}");
    }
    assert!(field_list(&doc).is_empty());
}

#[test]
fn a_table_of_figures_numbered_by_chapter_keeps_its_prefix_out_of_the_page_reference() {
    let mut doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t>Intro</w:t></w:r></w:p>"#,
        r#"<w:p><w:fldSimple w:instr=" SEQ Chapter "><w:r><w:t>1</w:t></w:r></w:fldSimple><w:r><w:t xml:space="preserve"> Chapter</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>chart</w:t></w:r></w:p>"#,
    ));
    let location = paragraph_at(&doc, StoryKind::Body, "chart");
    doc.insert_caption(
        &location,
        &CaptionOptions {
            text: "Sales".into(),
            ..Default::default()
        },
    )
    .unwrap();
    doc.update_fields(&no_context()).unwrap();
    let location = paragraph_at(&doc, StoryKind::Body, "Intro");
    doc.insert_table_of_figures(&location, &TableOfFiguresOptions::default())
        .unwrap();
    // Number the pages by chapter: `\s Chapter`.
    let bytes = doc.to_bytes().unwrap();
    let mut package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
    let xml = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let numbered = xml.replacen(r" TOC \c Figure ", r" TOC \s Chapter \c Figure ", 1);
    assert_ne!(numbered, xml, "the table of figures takes \\s");
    package.set_part("/word/document.xml", numbered.into_bytes());
    let mut out = Vec::new();
    package
        .write_to(&mut std::io::Cursor::new(&mut out))
        .unwrap();
    let mut doc = Document::from_bytes(&out).unwrap();

    doc.rebuild_generated_tables().unwrap();
    let entry = |doc: &Document| {
        texts(doc)
            .into_iter()
            .find(|text| text.contains("Sales\t"))
            .expect("the entry")
    };
    assert!(entry(&doc).ends_with("\t1-1"), "{}", entry(&doc));
    // The page update recomputes the page and keeps the prefix before it.
    let report = doc.update_layout_backed_fields().unwrap();
    assert_eq!(report.page_reference_fields, 1, "{:?}", report.diagnostics);
    let doc = reopen(&mut doc);
    assert!(entry(&doc).ends_with("\t1-1"), "{}", entry(&doc));
}

// ---- Bookmarks ----

#[test]
fn bookmark_names_follow_word_rules() {
    let mut doc = doc_with(&["Alpha", "Beta"]);
    let longest = "x".repeat(40);
    doc.add_bookmark(&longest, runs(0, 0, 0, 1)).unwrap();
    doc.add_bookmark("chapter_2", runs(0, 0, 0, 1)).unwrap();
    for (name, message) in [
        ("", "must not be empty"),
        ("2chapter", "not a valid Word bookmark name"),
        ("has space", "not a valid Word bookmark name"),
        ("résumé", "not a valid Word bookmark name"),
        (&"x".repeat(41), "not a valid Word bookmark name"),
        // Names starting with an underscore are Word's own (`_Toc`, `_Ref`).
        ("_Toc9", "reserved for producer use"),
        ("chapter_2", "already exists"),
        // Word compares bookmark names without regard to case.
        ("Chapter_2", "already exists"),
    ] {
        let error = doc
            .add_bookmark(name, runs(1, 0, 1, 1))
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{name:?}: {error}");
    }
    let names: Vec<_> = bookmark_list(&reopen(&mut doc))
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, [longest.as_str(), "chapter_2"]);

    // A name a start holds between blocks (as Google Docs writes heading
    // bookmarks) or in a table cell is taken too.
    let mut taken = doc_with_body(&format!(
        r#"<w:bookmarkStart w:id="1" w:name="between"/><w:p>{}</w:p><w:bookmarkEnd w:id="1"/><w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl><w:p>{}</w:p>"#,
        plain("Alpha"),
        bookmarked(2, "in_cell", &plain("Cell")),
        plain("Beta"),
    ));
    for name in ["BETWEEN", "In_Cell"] {
        // Beta is the fifth child of the body, after the markers and the table.
        let error = taken
            .add_bookmark(name, runs(4, 0, 4, 1))
            .unwrap_err()
            .to_string();
        assert!(error.contains("already exists"), "{name}: {error}");
    }

    // A bookmark in a header too.
    doc.set_header("Header");
    let header = paragraph_at(&doc, StoryKind::Header, "Header");
    let range = |location: &ContentLocation| StoryRunRange {
        start: StoryRunPosition {
            location: location.clone(),
            run_index: 0,
        },
        end: StoryRunPosition {
            location: location.clone(),
            run_index: 1,
        },
    };
    let error = doc
        .add_story_bookmark("CHAPTER_2", range(&header))
        .unwrap_err()
        .to_string();
    assert!(error.contains("already exists"), "{error}");
}

#[test]
fn removing_a_bookmark_keeps_the_text_and_references_keep_their_last_result() {
    let mut doc = doc_with(&["Target", "See "]);
    let id = doc.add_bookmark("target", runs(0, 0, 0, 1)).unwrap();
    let position = body_position(&doc, "See ", 1);
    doc.insert_cross_reference(&position, "target", &CrossReferenceOptions::default())
        .unwrap();
    doc.update_fields(&no_context()).unwrap();
    assert_eq!(texts(&doc), ["Target", "See Target"]);

    assert!(doc.remove_story_bookmark(id).unwrap());
    assert!(!doc.remove_story_bookmark(id).unwrap());
    let outcome = doc
        .evaluate_fields(&no_context())
        .unwrap()
        .remove(0)
        .outcome;
    assert!(
        matches!(&outcome, FieldOutcome::KeepStored { diagnostic } if diagnostic.contains("not found")),
        "{outcome:?}"
    );
    doc.update_fields(&no_context()).unwrap();
    let doc = reopen(&mut doc);
    assert!(doc.bookmarks().is_empty());
    assert_eq!(texts(&doc), ["Target", "See Target"]);
}

// ---- Cross-references ----

#[test]
fn a_cross_reference_with_position_says_above_or_below() {
    let mut doc = doc_with(&["Before ", "Target", "After "]);
    doc.add_bookmark("target", runs(1, 0, 1, 1)).unwrap();
    for text in ["Before ", "After "] {
        let position = body_position(&doc, text, 1);
        doc.insert_cross_reference(
            &position,
            "target",
            &CrossReferenceOptions {
                position: true,
                ..Default::default()
            },
        )
        .unwrap();
    }
    doc.update_fields(&no_context()).unwrap();
    assert_eq!(
        texts(&reopen(&mut doc)),
        ["Before below", "Target", "After above"]
    );
}

// ---- Tables of contents ----

#[test]
fn generated_tables_and_captions_name_bookmarks_in_any_case() {
    // A TOC limited to a bookmark, and an index entry whose pages are a
    // bookmark's, written in another case.
    let field = |instruction: &str| {
        format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instruction} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>old</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        )
    };
    let heading = |id: u32, name: &str, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:bookmarkStart w:id="{id}" w:name="{name}"/><w:r><w:t>{text}</w:t></w:r><w:bookmarkEnd w:id="{id}"/></w:p>"#
        )
    };
    let mut doc = doc_with_body(&format!(
        "{}{}{}{}{}",
        concat!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \b ANNEX </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p>"#,
            r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        ),
        heading(1, "Intro", "Intro"),
        heading(2, "Annex", "Annex"),
        field(r#"XE "Apple" \r RANGE"#),
        bookmarked(3, "Range", &plain("Fruit"))
            + &field("INDEX")
            // A name the index's own bookmark would take.
            + &bookmarked(5, "generatedtable_0", &plain("Aside"))
    ));
    let report = doc.rebuild_generated_tables().unwrap();
    assert_eq!(report.index_entries, 1, "{report:?}");
    assert_eq!(doc.rebuild_toc().unwrap().entry_count, 1);
    let shown = texts(&doc);
    assert!(shown.contains(&"Apple, 1–1".to_owned()), "{shown:?}");
    assert!(
        shown.iter().any(|text| text.starts_with("Annex\t")),
        "{shown:?}"
    );
    assert!(
        !shown.iter().any(|text| text.starts_with("Intro\t")),
        "{shown:?}"
    );
    let names: Vec<_> = bookmark_list(&reopen(&mut doc))
        .into_iter()
        .map(|(name, _)| name.to_lowercase())
        .collect();
    let distinct: std::collections::BTreeSet<_> = names.iter().collect();
    assert_eq!(distinct.len(), names.len(), "{names:?}");
    assert!(names.contains(&"generatedtable_1".to_owned()), "{names:?}");

    // So does the bookmark a rebuilt TOC gives a heading.
    let mut doc = doc_with_body(&format!(
        "{}{}{}",
        concat!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p>"#,
            r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Intro</w:t></w:r></w:p>"#
        ),
        bookmarked(4, "_toc1", &plain("Note")),
        "<w:p/>"
    ));
    assert_eq!(doc.rebuild_toc().unwrap().entry_count, 1);
    let names: Vec<_> = bookmark_list(&reopen(&mut doc))
        .into_iter()
        .map(|(name, _)| name.to_lowercase())
        .collect();
    let distinct: std::collections::BTreeSet<_> = names.iter().collect();
    assert_eq!(distinct.len(), names.len(), "{names:?}");

    // A caption's bookmark takes a name no bookmark has in any case.
    let mut doc = doc_with_body(&format!(
        "{}<w:p><w:r><w:t>chart</w:t></w:r></w:p>",
        bookmarked(0, "fig1", &plain("Intro"))
    ));
    let location = paragraph_at(&doc, StoryKind::Body, "chart");
    doc.insert_caption(
        &location,
        &CaptionOptions {
            text: "Sales".into(),
            bookmark: "Fig1".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let names: Vec<_> = bookmark_list(&reopen(&mut doc))
        .into_iter()
        .map(|(name, _)| name.to_lowercase())
        .collect();
    let distinct: std::collections::BTreeSet<_> = names.iter().collect();
    assert_eq!(distinct.len(), names.len(), "{names:?}");

    // An internal link names its bookmark in any case.
    let mut doc = doc_with_body(&bookmarked(0, "Total", &plain("Total")));
    doc.add_paragraph("See");
    let location = paragraph_at(&doc, StoryKind::Body, "See");
    doc.add_internal_hyperlink_at(&location, " the total", "TOTAL", None)
        .unwrap();
}

#[test]
fn a_toc_rebuilds_its_pages_after_a_page_reference_to_its_heading_in_another_case() {
    let mut doc = Document::new();
    for heading in ["Scope", "Results"] {
        doc.add_paragraph(heading).style("Heading1");
    }
    doc.insert_toc(0, 1).unwrap();
    let mut doc = reopen(&mut doc);
    let (name, _) = bookmark_list(&doc).remove(0);
    doc.insert_paragraph(0, "See page ")
        .add_run("")
        .add_field(&format!(r"PAGEREF {} \h", name.to_uppercase()), "?")
        .unwrap();

    let report = doc.rebuild_toc().unwrap();
    assert_eq!(report.entry_count, 2);
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc)[2..4], ["Scope\t1", "Results\t1"]);
}

#[test]
fn rebuilding_a_toc_follows_renamed_added_and_removed_headings() {
    let mut doc = Document::new();
    for heading in ["Scope", "Method", "Results"] {
        doc.add_paragraph(heading).style("Heading1");
    }
    doc.insert_toc(0, 1).unwrap();

    let scope = texts(&doc)
        .iter()
        .rposition(|text| text == "Scope")
        .unwrap();
    doc.paragraph_mut(scope)
        .unwrap()
        .run_mut(0)
        .unwrap()
        .set_text("Purpose");
    let method = *doc.find_content_indices("Method").last().unwrap();
    assert!(doc.remove_content(method));
    doc.add_paragraph("Outlook").style("Heading1");

    let report = doc.rebuild_toc().unwrap();
    assert_eq!(report.entry_count, 3);
    let doc = reopen(&mut doc);
    assert_eq!(
        texts(&doc)[1..4],
        ["Purpose\t1", "Results\t1", "Outlook\t1"]
    );
    let anchors: Vec<_> = link_anchors(&doc)
        .into_iter()
        .map(|(_, anchor)| anchor)
        .collect();
    let names: Vec<_> = bookmark_list(&doc)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(anchors, names, "every entry links to its heading bookmark");
}

#[test]
fn inserting_a_second_toc_keeps_bookmark_names_unique() {
    let mut doc = Document::new();
    doc.add_paragraph("A").style("Heading1");
    doc.add_paragraph("B").style("Heading1");
    doc.insert_toc(0, 1).unwrap();
    doc.insert_toc(0, 1).unwrap();
    let doc = reopen(&mut doc);
    let mut names: Vec<_> = bookmark_list(&doc)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    names.sort();
    assert_eq!(names, ["_Toc1", "_Toc2", "_Toc3", "_Toc4"]);
    assert!(
        doc.bookmarks()
            .iter()
            .all(|bookmark| bookmark.issue().is_none())
    );
    for (_, anchor) in link_anchors(&doc) {
        assert!(names.contains(&anchor), "{anchor} has no bookmark");
    }
}

#[test]
fn rebuilding_changes_nothing_without_a_toc_it_supports() {
    let mut doc = Document::new();
    doc.add_paragraph("Heading").style("Heading1");
    assert_eq!(doc.rebuild_toc().unwrap(), TocRebuildReport::default());

    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>TOC \x</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p>
        <w:p><w:r><w:t>kept entry</w:t></w:r></w:p>
        <w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
        <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Heading</w:t></w:r></w:p>"#,
    );
    let before = doc.part_xml("word/document.xml").unwrap();
    let report = doc.rebuild_toc().unwrap();
    assert_eq!(report.entry_count, 0);
    assert_eq!(
        report.diagnostics,
        ["field TOC uses unsupported switch \\x, stored display retained"]
    );
    assert_eq!(doc.part_xml("word/document.xml").unwrap(), before);
}

/// Every glyph run a laid-out document draws, as (text, size, font family).
fn drawn_runs(doc: &Document) -> Vec<(String, f64, String)> {
    let result = doc.layout().expect("the document lays out");
    let mut runs = Vec::new();
    for page in &result.layout.pages {
        oxoffice_layout::walk(&page.elements, &mut |element, _| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                let family = result
                    .layout
                    .fonts
                    .iter()
                    .find(|font| font.id == run.font_id)
                    .map(|font| font.family.clone())
                    .unwrap_or_default();
                runs.push((run.text.clone(), run.font_size, family));
            }
        });
    }
    runs
}

/// A legacy checkbox as Word saves it: `w:ffData` and no result run.
fn word_checkbox(size: &str, checked: bool) -> String {
    format!(
        r#"<w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:fldChar w:fldCharType="begin"><w:ffData><w:name w:val="Check1"/><w:enabled/><w:calcOnExit w:val="0"/><w:checkBox>{size}<w:default w:val="0"/>{checked}</w:checkBox></w:ffData></w:fldChar></w:r><w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:instrText xml:space="preserve"> FORMCHECKBOX </w:instrText></w:r><w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:fldChar w:fldCharType="end"/></w:r>"#,
        checked = if checked { r#"<w:checked/>"# } else { "" },
    )
}

#[test]
fn a_word_saved_legacy_checkbox_draws_its_box_at_its_size() {
    let doc = doc_with_body(&format!(
        "<w:p>{}<w:r><w:t xml:space=\"preserve\"> I agree</w:t></w:r></w:p><w:p>{}</w:p>",
        word_checkbox(r#"<w:size w:val="24"/>"#, true),
        word_checkbox("<w:sizeAuto/>", false),
    ));
    let runs = drawn_runs(&doc);
    let checked = runs
        .iter()
        .find(|(text, _, _)| text == "\u{2612}")
        .expect("checked box drawn");
    assert_eq!(checked.1, 12.0, "w:size is in half-points");
    let unchecked = runs
        .iter()
        .find(|(text, _, _)| text == "\u{2610}")
        .expect("empty box drawn");
    assert_eq!(unchecked.1, 10.0, "w:sizeAuto takes the run's size");
    assert_eq!(
        unchecked.2, "Noto Sans Symbols 2",
        "a font that has the box"
    );
}

#[test]
fn a_legacy_checkbox_reads_its_opening_run_under_any_prefix() {
    let doc = doc_with_body(
        r#"<ns0:p xmlns:ns0="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><ns0:r><ns0:rPr><ns0:sz ns0:val="20"/></ns0:rPr><ns0:fldChar ns0:fldCharType="begin"><ns0:ffData><ns0:name ns0:val="Check1"/><ns0:enabled/><ns0:calcOnExit ns0:val="0"/><ns0:checkBox><ns0:sizeAuto/><ns0:default ns0:val="0"/></ns0:checkBox></ns0:ffData></ns0:fldChar></ns0:r><ns0:r><ns0:instrText xml:space="preserve"> FORMCHECKBOX </ns0:instrText></ns0:r><ns0:r><ns0:fldChar ns0:fldCharType="end"/></ns0:r></ns0:p>"#,
    );
    let runs = drawn_runs(&doc);
    let unchecked = runs
        .iter()
        .find(|(text, _, _)| text == "\u{2610}")
        .expect("empty box");
    assert_eq!(unchecked.1, 10.0, "the opening run's size under ns0");
}

#[test]
fn a_legacy_checkbox_set_through_the_facade_keeps_its_opening_run_formatting() {
    let mut doc = doc_with_body(&format!(
        "<w:p>{}</w:p>",
        word_checkbox("<w:sizeAuto/>", false)
    ));
    let field = doc.legacy_form_fields().unwrap().remove(0);
    doc.set_legacy_form_field_value(
        &field.source_part,
        field.ordinal,
        oxoffice_docx::LegacyFormFieldValue::Checked(true),
    )
    .unwrap();
    let reopened = reopen(&mut doc);
    for doc in [&doc, &reopened] {
        let runs = drawn_runs(doc);
        let checked = runs
            .iter()
            .find(|(text, _, _)| text == "\u{2612}")
            .expect("checked box");
        assert_eq!(
            checked.1, 10.0,
            "the opening run's size, the stored result has none"
        );
    }
}

/// A legacy drop-down as Word saves it: `w:ffData` with its entries and the
/// selected one, and no result run.
fn word_dropdown(result: &str) -> String {
    format!(
        r#"<w:r><w:rPr><w:sz w:val="28"/></w:rPr><w:fldChar w:fldCharType="begin"><w:ffData><w:name w:val="PaymentTerms"/><w:enabled/><w:calcOnExit w:val="0"/><w:ddList>{result}<w:listEntry w:val="On receipt"/><w:listEntry w:val="30 days"/><w:listEntry w:val="60 days"/></w:ddList></w:ffData></w:fldChar></w:r><w:r><w:instrText xml:space="preserve"> FORMDROPDOWN </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}

fn drawn_text(doc: &Document) -> String {
    drawn_runs(doc)
        .into_iter()
        .map(|(text, _, _)| text)
        .collect()
}

#[test]
fn a_word_saved_legacy_dropdown_draws_its_entry_nested_locked_or_by_default() {
    let nested = doc_with_body(&format!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> IF 1 = 1 "yes" "no" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        word_dropdown(r#"<w:result w:val="1"/>"#)
    ));
    assert_eq!(
        drawn_text(&nested),
        "30 days",
        "nested in another field's result"
    );
    let by_default = doc_with_body(&format!(
        "<w:p>{}</w:p>",
        word_dropdown(r#"<w:default w:val="2"/>"#)
    ));
    assert_eq!(drawn_text(&by_default), "60 days", "its default entry");
    let locked = doc_with_body(&format!(
        "<w:p>{}</w:p>",
        word_dropdown("").replace(
            r#"w:fldCharType="begin">"#,
            r#"w:fldCharType="begin" w:fldLock="1">"#
        )
    ));
    assert_eq!(drawn_text(&locked), "On receipt", "locked, it still draws");
}

/// A PAGE field deleted in Word, as Word saves the deletion: its code in
/// `w:delInstrText`, its result in `w:delText`.
const WORD_DELETED_PAGE: &str = r#"<w:del w:id="7" w:author="Ada" w:date="2026-01-01T00:00:00Z"><w:r w:rsidDel="00A1B2C3"><w:fldChar w:fldCharType="begin"/></w:r><w:r w:rsidDel="00A1B2C3"><w:delInstrText xml:space="preserve"> PAGE </w:delInstrText></w:r><w:r w:rsidDel="00A1B2C3"><w:fldChar w:fldCharType="separate"/></w:r><w:r w:rsidDel="00A1B2C3"><w:delText>3</w:delText></w:r><w:r w:rsidDel="00A1B2C3"><w:fldChar w:fldCharType="end"/></w:r></w:del>"#;

/// The text drawn on the pages in this revision view.
fn drawn_text_in(doc: &Document, view: RevisionView) -> String {
    let options = RenderOptions::default().with_revision_view(view);
    let result = doc.layout_with_options(options).unwrap();
    let mut text = String::new();
    for page in &result.layout.pages {
        oxoffice_layout::walk(&page.elements, &mut |element, _| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                text.push_str(&run.text);
            }
        });
    }
    text
}

/// A heading as Google Docs writes it: its `_Toc` bookmark starts between
/// paragraphs, a direct child of the body, and ends inside the heading.
const GOOGLE_HEADING: &str = r#"<w:bookmarkStart w:colFirst="0" w:colLast="0" w:name="_Toc217000001" w:id="4"/><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Introduction</w:t></w:r><w:bookmarkEnd w:id="4"/></w:p>"#;

/// A TOC field as Google Docs writes it, with one stale entry.
const GOOGLE_TOC: &str = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \h \u \z \t "Heading 1,1,Heading 2,2," </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p><w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:hyperlink w:anchor="_Toc217000001"><w:r><w:t>Old entry</w:t></w:r><w:r><w:tab/><w:t>9</w:t></w:r></w:hyperlink></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;

#[test]
fn a_heading_bookmark_that_starts_between_paragraphs_is_reused_by_the_toc_rebuild() {
    let mut doc = doc_with_body(&format!("{GOOGLE_TOC}{GOOGLE_HEADING}"));
    let report = doc.rebuild_toc().unwrap();
    assert_eq!((report.entry_count, report.bookmark_count), (1, 0));
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc)[1], "Introduction\t1");
    assert_eq!(
        link_anchors(&doc),
        pairs(&[("Introduction", "_Toc217000001")]),
        "the entry links to the heading's own bookmark"
    );
}

#[test]
fn an_index_entry_after_a_toc_ending_in_a_tracked_link_with_a_simple_page_field_is_indexed() {
    // The TOC's last entry is a tracked insertion of a link whose page number
    // is a simple field; its end follows in the same paragraph, then an XE in
    // a tracked insertion. The XE is outside the TOC: the index lists it.
    let toc = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p><w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:ins w:id="5" w:author="A" w:date="2026-01-01T00:00:00Z"><w:hyperlink w:anchor="_Toc1"><w:r><w:t>Intro</w:t></w:r><w:fldSimple w:instr=" PAGEREF _Toc1 \h "><w:r><w:t>3</w:t></w:r></w:fldSimple></w:hyperlink></w:ins><w:r><w:fldChar w:fldCharType="end"/></w:r><w:ins w:id="6" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> XE "Apple" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:ins></w:p>"#;
    let heading = r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:bookmarkStart w:id="1" w:name="_Toc1"/><w:r><w:t>Intro</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#;
    let index = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> INDEX </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>old</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let mut doc = doc_with_body(&format!("{toc}{heading}{index}"));
    let report = doc.rebuild_generated_tables().unwrap();
    assert_eq!(report.index_entries, 1, "{report:?}");
    assert!(
        texts(&doc).contains(&"Apple, 1".to_owned()),
        "{:?}",
        texts(&doc)
    );
}

/// The main document part of a saved package.
fn main_part_xml(bytes: &[u8]) -> String {
    let package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let part = package.main_document_part().unwrap();
    String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap()
}

#[test]
fn a_field_deleted_in_word_keeps_its_deleted_code_through_saves_and_updates() {
    let mut doc = doc_with_body(&format!(
        r#"<w:p>{WORD_DELETED_PAGE}<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> MERGEFIELD Name </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>«Name»</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
    ));
    let context = merge_context(&[("Name", "Ada")]);
    // The deleted field is not a live field: only the merge field evaluates.
    assert_eq!(doc.evaluate_fields(&context).unwrap().len(), 1);
    let updated = doc.to_bytes_with_field_updates(&context).unwrap();
    for bytes in [doc.to_bytes().unwrap(), updated.clone()] {
        let xml = main_part_xml(&bytes);
        assert!(xml.contains(WORD_DELETED_PAGE), "{xml}");
    }
    assert_eq!(texts(&Document::from_bytes(&updated).unwrap()), ["Ada"]);
}

#[test]
fn a_caption_retyped_with_tracked_changes_keeps_its_tables_rebuildable() {
    // Word saves a retyped caption as the old one deleted, its SEQ code in
    // w:delInstrText, and the new one inserted.
    let field = |code: &str, text: &str, result: &str| {
        format!(
            r#"<w:r><w:{text}>Figure </w:{text}></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:{code} xml:space="preserve"> SEQ Figure \* ARABIC </w:{code}></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:{text}>{result}</w:{text}></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
        )
    };
    let mut doc = doc_with_body(&format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Caption"/></w:pPr><w:del w:id="1" w:author="Ana" w:date="2026-01-01T00:00:00Z">{}</w:del><w:ins w:id="2" w:author="Ana" w:date="2026-01-01T00:00:00Z">{}</w:ins><w:r><w:t xml:space="preserve">: Sales</w:t></w:r></w:p>"#,
        field("delInstrText", "delText", "1"),
        field("instrText", "t", "1"),
    ));
    doc.rebuild_generated_tables().unwrap();
}

#[test]
fn a_standing_field_whose_code_was_deleted_is_no_story_item() {
    // Its markers stand, its whole code was deleted with tracking on.
    let doc = doc_with_body(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:del w:id="1" w:author="Ana" w:date="2026-01-01T00:00:00Z"><w:r><w:delInstrText xml:space="preserve"> PAGE </w:delInstrText></w:r></w:del><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>3</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    );
    let kinds: Vec<_> = doc
        .story_items(&story(&doc, StoryKind::Body))
        .unwrap()
        .into_iter()
        .map(|item| item.kind())
        .collect();
    assert!(!kinds.contains(&StoryItemKind::Field), "{kinds:?}");
}

#[test]
fn a_page_field_deleted_in_word_shows_the_page_it_stands_on_in_the_tracked_view() {
    // Not the result Word stored (3): a page number is where the field is.
    let doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r>{WORD_DELETED_PAGE}</w:p>"#
    ));
    assert_eq!(drawn_text_in(&doc, RevisionView::Tracked), "one2");
    assert_eq!(drawn_text_in(&doc, RevisionView::Accepted), "one");
}

#[test]
fn a_heading_holding_a_field_deleted_in_word_keeps_its_result_in_tracked_navigation_text() {
    // STYLEREF reads the heading's navigation text, the deleted result
    // included in the tracked view, as the page draws it.
    // A field whose result is the text it stored, not a page number.
    let deleted = WORD_DELETED_PAGE
        .replace(" PAGE ", " TITLE ")
        .replace("<w:delText>3</w:delText>", "<w:delText>Q3</w:delText>");
    let doc = doc_with_body(&format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t xml:space="preserve">Results </w:t></w:r>{deleted}</w:p><w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> STYLEREF "Heading 1" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>old</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
    ));
    assert_eq!(
        drawn_text_in(&doc, RevisionView::Tracked),
        "Results Q3Results Q3"
    );
}

#[test]
fn a_toc_leaves_out_a_heading_deleted_with_tracked_changes_as_word_writes_it() {
    // Word records a whole deleted heading as its runs in w:del and its
    // paragraph mark in w:pPr/w:rPr/w:del; a heading whose mark alone is
    // deleted joins the next paragraph, whose entry it opens.
    let toc = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p><w:p><w:r><w:t>stale</w:t></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let deleted_mark =
        r#"<w:rPr><w:del w:id="9" w:author="Ana" w:date="2026-01-01T00:00:00Z"/></w:rPr>"#;
    let mut doc = doc_with_body(&format!(
        r#"{toc}<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Kept</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/>{deleted_mark}</w:pPr><w:del w:id="8" w:author="Ana" w:date="2026-01-01T00:00:00Z"><w:r><w:delText>Removed</w:delText></w:r></w:del></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Next</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/>{deleted_mark}</w:pPr><w:r><w:t xml:space="preserve">Joined </w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/>{deleted_mark}</w:pPr><w:r><w:t xml:space="preserve">twice </w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>tail</w:t></w:r></w:p>"#
    ));
    let revisions = doc.revisions().len();
    let report = doc.rebuild_toc().unwrap();
    assert_eq!(report.entry_count, 3, "{report:?}");
    let doc = reopen(&mut doc);
    assert_eq!(
        texts(&doc)[1..4],
        ["Kept\t1", "Next\t1", "Joined twice tail\t1"]
    );
    assert_eq!(
        doc.paragraph(3).unwrap().style_id(),
        Some("TOC2"),
        "the joined entry takes the level of the paragraph it joins"
    );
    assert_eq!(doc.revisions().len(), revisions, "the revisions stay");
}

#[test]
fn a_toc_joins_a_heading_with_a_deleted_mark_inside_a_block_control_as_in_the_body() {
    let toc = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p><w:p><w:r><w:t>stale</w:t></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let heading = |mark: &str, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/>{mark}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let deleted =
        r#"<w:rPr><w:del w:id="9" w:author="Ana" w:date="2026-01-01T00:00:00Z"/></w:rPr>"#;
    let pair = format!("{}{}", heading(deleted, "Joined "), heading("", "title"));
    let control = format!(
        r#"<w:sdt><w:sdtPr><w:tag w:val="c"/></w:sdtPr><w:sdtContent>{pair}</w:sdtContent></w:sdt>"#
    );
    for (place, body) in [("body", pair), ("control", control)] {
        let mut doc = doc_with_body(&format!("{toc}{body}"));
        let report = doc.rebuild_toc().unwrap();
        assert_eq!(report.entry_count, 1, "{place}: {report:?}");
        let doc = reopen(&mut doc);
        assert_eq!(texts(&doc)[1], "Joined title\t1", "{place}");
    }
}

/// What a tool does after each edit pass on a long document: rebuild the
/// table of contents, refresh the page fields from the layout, save. The TOC
/// lists the headings to its depth, in the file's own TOC styles, with the
/// pages of the layout; the header and footer parts keep the page caches
/// Word left there; a second pass changes no byte; and the PDF has as many
/// pages as the layout. With every copy, it walks the record copies too.
#[test]
fn a_page_number_pass_on_a_thesis_is_stable_and_follows_the_layout() {
    let copies = crate::support::page_numbers_copies();
    crate::support::run_workflow("page-numbers", &copies, |path| {
        let source = crate::support::workflow_source(path);
        let pass = |bytes: &[u8]| {
            let mut doc = Document::from_bytes(bytes).unwrap();
            let toc = doc
                .rebuild_toc()
                .unwrap_or_else(|e| panic!("{path}: rebuild: {e}"));
            let fields = doc.update_layout_backed_fields().unwrap();
            (toc, fields, doc.to_bytes().unwrap())
        };
        let (toc, fields, once) = pass(&source);
        let (_, _, twice) = pass(&once);
        assert!(once == twice, "{path}: a second pass changes no byte");

        // Only the body's caches move; header and footer parts stay as saved.
        // A file without TOC styles (the small thesis, Google's copy) gets them.
        let before = crate::support::package_parts(&source);
        let after = crate::support::package_parts(&once);
        let changed = after
            .iter()
            .filter(|(name, bytes)| before.get(*name) != Some(*bytes))
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        let has_toc_styles = String::from_utf8_lossy(&before["word/styles.xml"])
            .contains(r#"w:styleId="TOC1""#)
            || String::from_utf8_lossy(&before["word/styles.xml"]).contains(r#"w:styleId="TM1""#);
        let expected: &[&str] = if !has_toc_styles {
            &["word/document.xml", "word/styles.xml"]
        } else {
            &["word/document.xml"]
        };
        assert_eq!(changed, expected, "{path}");
        assert!(fields.page_reference_fields > 0, "{path}: {fields:?}");

        // Two fields: the contents (`\o "1-3" \u`) list the headings of levels
        // 1 to 3, the list of figures and tables (`\t "Caption,1"`) the
        // captions; each entry in the TOC style of its level as the file
        // names it (Word in French calls them TM1, TM2...). Google rewrites
        // the list of figures as a second contents of the heading styles, so
        // its copy lists the headings twice.
        let doc = Document::from_bytes(&once).unwrap();
        let mut expected = doc
            .headings()
            .into_iter()
            .filter(|(level, _)| *level <= 3)
            .collect::<Vec<_>>();
        let first_list = expected.len();
        if path.starts_with("google/") {
            expected.extend(expected.clone());
        } else {
            expected.extend(
                (0..doc.paragraph_count())
                    .map(|index| doc.paragraph(index).unwrap())
                    .filter(|paragraph| matches!(paragraph.style_id(), Some("Caption" | "Lgende")))
                    .map(|paragraph| (1, paragraph.text())),
            );
        }
        let toc_style = |level: u32| {
            if path.starts_with("word/") {
                format!("TM{level}")
            } else {
                format!("TOC{level}")
            }
        };
        let entries = (0..doc.paragraph_count())
            .map(|index| doc.paragraph(index).unwrap())
            .filter(|paragraph| {
                paragraph
                    .style_id()
                    .is_some_and(|style| style.starts_with("TOC") || style.starts_with("TM"))
            })
            .map(|paragraph| {
                let text = paragraph.text();
                let parts = text.split('\t').collect::<Vec<_>>();
                let title = parts[parts.len().saturating_sub(2)].to_owned();
                // The page number sits on a right tab with a dotted leader.
                let dotted = (0..)
                    .map_while(|index| paragraph.tab_stop(index))
                    .any(|tab| {
                        tab.checked_values().ok()
                            == Some((TabAlignment::Right, Some(TabLeader::Dot)))
                    });
                assert!(dotted, "{path}: {title} has a dotted right tab");
                (
                    paragraph.style_id().unwrap().to_owned(),
                    title,
                    parts.last().unwrap().to_string(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(entries.len(), toc.entry_count, "{path}");
        assert_eq!(
            entries
                .iter()
                .map(|(_, title, _)| title.as_str())
                .collect::<Vec<_>>(),
            expected
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<Vec<_>>(),
            "{path}"
        );
        for ((style, title, page), (level, _)) in entries.iter().zip(&expected) {
            assert_eq!(style, &toc_style(*level), "{path}: {title}");
            assert!(
                page.chars()
                    .all(|c| c.is_ascii_digit() || "ivxlc".contains(c))
                    && !page.is_empty(),
                "{path}: {title} has a page, {page:?}"
            );
        }
        // The pages follow the layout: on the small thesis each chapter starts
        // a page; on a corpus copy the arabic pages of the contents, then of
        // the list of figures, go back only where a section restarts at 1,
        // and spread over the document.
        let pages = entries
            .iter()
            .map(|(_, _, page)| page.as_str())
            .collect::<Vec<_>>();
        if path == crate::support::SMALL_THESIS {
            assert_eq!(
                pages,
                ["1", "2", "2", "2", "3", "3", "3", "4", "4"],
                "{path}"
            );
        } else {
            let headings = first_list;
            for list in [&pages[..headings], &pages[headings..]] {
                let arabic = list
                    .iter()
                    .filter_map(|page| page.parse::<u32>().ok())
                    .collect::<Vec<_>>();
                // A section that restarts its numbering goes back to 1
                // (Google numbers the front matter in arabic too).
                assert!(
                    arabic
                        .windows(2)
                        .all(|pair| pair[0] <= pair[1] || pair[1] == 1),
                    "{path}: {pages:?}"
                );
            }
            let mut distinct = pages[..headings].to_vec();
            distinct.dedup();
            // The record is three pages long.
            assert!(
                distinct.len() > 5 || path.ends_with("record.docx"),
                "{path}: {pages:?}"
            );
        }

        // The PDF on the copies the walks render.
        if !crate::support::walk_renders(path) {
            return;
        }
        let pdf = oxoffice_render_test::pdf::Pdf::read(&doc.to_pdf().unwrap());
        assert_eq!(
            pdf.page_count(),
            doc.layout_deterministic().unwrap().layout.pages.len(),
            "{path}: the PDF has the layout's pages"
        );
    });
}

// A bookmark start written between blocks, as Google Docs writes a heading's
// `_Toc` bookmark, belongs to the block after it: inserting before that block
// goes before the start, and moving or removing the block takes the start.

/// A paragraph, a heading led by its Google bookmark start, a paragraph:
/// body items `Before`, the start, the heading, `After`.
const LED_HEADING: &str = r#"<w:p><w:r><w:t>Before</w:t></w:r></w:p><w:bookmarkStart w:colFirst="0" w:colLast="0" w:name="_Toc217000001" w:id="4"/><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Introduction</w:t></w:r><w:bookmarkEnd w:id="4"/></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p>"#;

/// The body index of the heading of [`LED_HEADING`].
const LED_HEADING_INDEX: usize = 2;

fn heading_keeps_its_bookmark(doc: &mut Document) {
    let reopened = reopen(doc);
    for doc in [&*doc, &reopened] {
        assert_eq!(
            bookmark_list(doc),
            pairs(&[("_Toc217000001", "Introduction")]),
            "the heading's bookmark wraps the heading alone"
        );
        assert!(
            doc.bookmarks()
                .iter()
                .all(|bookmark| bookmark.issue().is_none())
        );
    }
}

fn body_story(doc: &Document) -> StoryId {
    doc.stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .unwrap()
}

/// The location of the direct body paragraph that reads `text`.
fn paragraph_location(doc: &Document, text: &str) -> ContentLocation {
    doc.story_items(&body_story(doc))
        .unwrap()
        .into_iter()
        .find(|item| {
            item.kind() == StoryItemKind::Paragraph && item.text().unwrap().as_deref() == Some(text)
        })
        .unwrap()
        .location()
        .clone()
}

#[test]
fn a_paragraph_inserted_before_a_google_heading_goes_before_its_bookmark() {
    let mut doc = doc_with_body(LED_HEADING);
    doc.insert_paragraph(LED_HEADING_INDEX, "New");
    assert_eq!(texts(&doc), ["Before", "New", "Introduction", "After"]);
    heading_keeps_its_bookmark(&mut doc);
    let mut doc = doc_with_body(LED_HEADING);
    doc.try_insert_paragraph(LED_HEADING_INDEX, "New").unwrap();
    heading_keeps_its_bookmark(&mut doc);
    // An insertion at the start itself keeps its exact place.
    let mut doc = doc_with_body(LED_HEADING);
    doc.insert_paragraph(LED_HEADING_INDEX - 1, "New");
    heading_keeps_its_bookmark(&mut doc);
}

#[test]
fn a_removed_range_takes_only_the_leading_bookmarks_that_end_inside_it() {
    // `_Toc1` ends in the heading and goes with the range; `Span` ends in
    // `Last`, after the range, and stays.
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:t>Before</w:t></w:r></w:p><w:bookmarkStart w:id="1" w:name="_Toc1"/><w:bookmarkStart w:id="5" w:name="Span"/><w:p><w:r><w:t>Introduction</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p><w:p><w:r><w:t>Last</w:t></w:r><w:bookmarkEnd w:id="5"/></w:p>"#,
    );
    assert_eq!(doc.remove_content_range(3, 5).unwrap(), 3);
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["Before", "Last"]);
    assert_eq!(bookmark_list(&doc), pairs(&[("Span", "Last")]));
}

#[test]
fn a_range_that_starts_at_a_google_heading_takes_its_bookmark_start() {
    let doc = doc_with_body(LED_HEADING);
    let fragment = oxoffice_docx::DocumentFragment::from_range(
        &doc,
        &paragraph_location(&doc, "Introduction"),
        &paragraph_location(&doc, "After"),
        false,
    )
    .unwrap();
    let mut target = doc_with(&["Target"]);
    target
        .import_fragment(
            &ContentLocation::end(body_story(&target)),
            &fragment,
            oxoffice_docx::FragmentConflictPolicy::default(),
        )
        .unwrap();
    let target = reopen(&mut target);
    assert_eq!(texts(&target), ["Target", "Introduction"]);
    assert_eq!(
        bookmark_list(&target),
        pairs(&[("_Toc217000001", "Introduction")])
    );
}

#[test]
fn a_range_with_a_leading_bookmark_that_ends_outside_it_imports_without_the_half() {
    // `_Toc1` ends in the range and `Span` after it: the range keeps its
    // start, so its copy holds `_Toc1`'s end without its start (taking the
    // starts would leave `Span` without its end). The import leaves that
    // half out, as Word pastes no half bookmark, rather than writing it.
    let doc = doc_with_body(
        r#"<w:p><w:r><w:t>Before</w:t></w:r></w:p><w:bookmarkStart w:id="1" w:name="_Toc1"/><w:bookmarkStart w:id="5" w:name="Span"/><w:p><w:r><w:t>Introduction</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p><w:p><w:r><w:t>Last</w:t></w:r><w:bookmarkEnd w:id="5"/></w:p>"#,
    );
    let fragment = oxoffice_docx::DocumentFragment::from_range(
        &doc,
        &paragraph_location(&doc, "Introduction"),
        &paragraph_location(&doc, "After"),
        false,
    )
    .unwrap();
    let mut target = doc_with(&["Target"]);
    target
        .import_fragment(
            &ContentLocation::end(body_story(&target)),
            &fragment,
            oxoffice_docx::FragmentConflictPolicy::default(),
        )
        .unwrap();
    let target = reopen(&mut target);
    assert_eq!(texts(&target), ["Target", "Introduction"]);
    assert!(target.bookmarks().is_empty());
}

/// A paragraph ending page 1 with a page break, so that what follows is on page 2.
const PAGE_ONE: &str = r#"<w:p><w:r><w:t>One</w:t></w:r><w:r><w:br w:type="page"/></w:r></w:p>"#;

/// Updates the layout-backed fields, every PAGEREF finding its bookmark: a
/// PAGEREF whose bookmark is not found keeps its stored result, so an
/// earlier update's result alone proves nothing.
fn no_pageref_retained(doc: &mut Document) {
    let report = doc.update_layout_backed_fields().unwrap();
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|line| line.contains("PAGEREF")),
        "{:?}",
        report.diagnostics
    );
}

/// A paragraph holding `PAGEREF name` with the stale result 9.
fn pageref(name: &str) -> String {
    format!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGEREF {name} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>9</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
    )
}

#[test]
fn a_bookmark_between_blocks_of_a_paragraph_that_receives_an_accepted_join_has_its_page() {
    // The deleted mark of `Joined` joins it to `Target` in the accepted
    // view. The bookmark written after `Target`, at the end of the body,
    // belongs to it, and is on page 2.
    let mut doc = doc_with_body(&format!(
        r#"{}{PAGE_ONE}<w:p><w:pPr><w:rPr><w:del w:id="9" w:author="Ana" w:date="2026-01-01T00:00:00Z"/></w:rPr></w:pPr><w:r><w:t xml:space="preserve">Joined </w:t></w:r></w:p><w:p><w:r><w:t>Target</w:t></w:r></w:p><w:bookmarkStart w:id="1" w:name="target"/><w:bookmarkEnd w:id="1"/>"#,
        pageref("target")
    ));
    doc.update_layout_backed_fields().unwrap();
    assert_eq!(texts(&reopen(&mut doc))[0], "2");
}

#[test]
fn a_bookmark_between_blocks_before_a_table_has_its_page_after_another_layout() {
    // The start before the table belongs to the paragraph of its first cell,
    // a plain one or one that starts with a tracked insertion, as Google
    // writes a suggestion: a second layout, which may retain the table,
    // still finds it.
    let insertion = r#"<w:ins w:id="5" w:author="Ana" w:date="2026-01-01T00:00:00Z"><w:r><w:t>Cell</w:t></w:r></w:ins>"#;
    for cell in [r#"<w:r><w:t>Cell</w:t></w:r>"#, insertion] {
        let mut doc = doc_with_body(&format!(
            r#"{PAGE_ONE}<w:bookmarkStart w:id="2" w:name="cell"/><w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p>{cell}<w:bookmarkEnd w:id="2"/></w:p></w:tc></w:tr></w:tbl>{}"#,
            pageref("cell")
        ));
        no_pageref_retained(&mut doc);
        assert_eq!(texts(&doc).last().unwrap(), "2", "{cell}");
        doc.add_paragraph("Added.");
        no_pageref_retained(&mut doc);
        let texts = texts(&reopen(&mut doc));
        assert_eq!(texts[texts.len() - 2], "2", "{cell}");
    }
}

#[test]
fn a_bookmark_start_that_comes_to_a_table_after_a_layout_has_its_page() {
    // The start belongs to `X` until `X` goes: then to the paragraph of the
    // table's first cell, whose table the first layout may have retained.
    let mut doc = doc_with_body(&format!(
        r#"{PAGE_ONE}<w:bookmarkStart w:id="2" w:name="cell"/><w:p><w:r><w:t>X</w:t></w:r></w:p><w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r><w:bookmarkEnd w:id="2"/></w:p></w:tc></w:tr></w:tbl>{}"#,
        pageref("cell")
    ));
    no_pageref_retained(&mut doc);
    assert_eq!(texts(&doc).last().unwrap(), "2");
    let x = paragraph_location(&doc, "X");
    doc.remove_content_at(&x).unwrap();
    no_pageref_retained(&mut doc);
    assert_eq!(texts(&reopen(&mut doc)).last().unwrap(), "2");
}

#[test]
fn a_bookmark_between_cells_of_a_row_in_a_row_control_wraps_the_next_cell() {
    let mut doc = doc_with_body(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:sdt><w:sdtPr><w:tag w:val="row"/></w:sdtPr><w:sdtContent><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:bookmarkStart w:id="3" w:name="second"/><w:tc><w:p><w:r><w:t>B</w:t></w:r><w:bookmarkEnd w:id="3"/></w:p></w:tc></w:tr></w:sdtContent></w:sdt></w:tbl><w:p/>"#,
    );
    assert_eq!(bookmark_list(&doc), pairs(&[("second", "B")]));
    assert_eq!(bookmark_list(&reopen(&mut doc)), pairs(&[("second", "B")]));
}

// A bookmark marker between blocks is a story range of the flow it sits in,
// read as the paragraph it wraps reads it, and moves or goes away like one
// written inside a paragraph.

/// The story range of the bookmark named `name`.
fn bookmark_range(doc: &Document, name: &str) -> oxoffice_docx::StoryRangeRef {
    doc.story_ranges()
        .unwrap()
        .into_iter()
        .find(|range| {
            matches!(range.kind(), oxoffice_docx::StoryRangeKind::Bookmark { name: listed, .. } if listed == name)
        })
        .unwrap_or_else(|| panic!("no story range for bookmark {name}"))
}

/// The first run of the paragraph at `location`.
fn first_run(location: &ContentLocation) -> StoryRunRange {
    let at = |run_index| StoryRunPosition {
        location: location.clone(),
        run_index,
    };
    StoryRunRange {
        start: at(0),
        end: at(1),
    }
}

#[test]
fn a_google_heading_bookmark_is_removed_or_moved_like_any_story_range() {
    let gone = |doc: &mut Document| {
        let reopened = reopen(doc);
        for doc in [&*doc, &reopened] {
            assert_eq!(bookmark_list(doc), pairs(&[]));
            assert_eq!(texts(doc), ["Before", "Introduction", "After"]);
        }
        assert!(!main_part_xml(&doc.to_bytes().unwrap()).contains("bookmarkStart"));
    };
    let mut doc = doc_with_body(LED_HEADING);
    assert!(
        doc.remove_story_range(&bookmark_range(&doc, "_Toc217000001"))
            .unwrap()
    );
    gone(&mut doc);
    let mut doc = doc_with_body(LED_HEADING);
    assert!(doc.remove_story_bookmark(4).unwrap());
    gone(&mut doc);

    let mut doc = doc_with_body(LED_HEADING);
    let after = paragraph_location(&doc, "After");
    doc.move_story_range(&bookmark_range(&doc, "_Toc217000001"), first_run(&after))
        .unwrap();
    let reopened = reopen(&mut doc);
    for doc in [&doc, &reopened] {
        assert_eq!(bookmark_list(doc), pairs(&[("_Toc217000001", "After")]));
        assert_eq!(texts(doc), ["Before", "Introduction", "After"]);
    }
}

/// A one-cell table whose cell holds `cell`, raw markup.
fn one_cell_table(cell: &str) -> String {
    format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>{cell}</w:tc></w:tr></w:tbl>"#
    )
}

/// A paragraph reading `text` that bookmark `id` named `name` wraps, its
/// markers inside it.
fn bookmarked_paragraph(text: &str, id: u32, name: &str) -> String {
    format!(
        r#"<w:p><w:bookmarkStart w:id="{id}" w:name="{name}"/><w:r><w:t>{text}</w:t></w:r><w:bookmarkEnd w:id="{id}"/></w:p>"#
    )
}

#[test]
fn ranges_beside_a_bookmark_between_blocks_still_move_and_go_away() {
    // A Google heading, then a table whose cell holds a bookmark of its
    // own, then a body paragraph with another: the cell is a story of its
    // own, the body paragraph shares the heading's story.
    let body = format!(
        "{LED_HEADING}{}{}",
        one_cell_table(&format!(
            "{}{}",
            bookmarked_paragraph("In cell", 20, "cell"),
            "<w:p><w:r><w:t>Cell two</w:t></w:r></w:p>"
        )),
        bookmarked_paragraph("Closing", 21, "closing")
    );
    for name in ["cell", "closing", "_Toc217000001"] {
        let mut doc = doc_with_body(&body);
        assert!(
            doc.remove_story_range(&bookmark_range(&doc, name)).unwrap(),
            "{name}"
        );
        let left = bookmark_list(&reopen(&mut doc));
        assert_eq!(left.len(), 2, "{name}: {left:?}");
        assert!(
            left.iter().all(|(listed, _)| listed != name),
            "{name}: {left:?}"
        );
    }
    let mut doc = doc_with_body(&body);
    let after = paragraph_location(&doc, "After");
    doc.move_story_range(&bookmark_range(&doc, "closing"), first_run(&after))
        .unwrap();
    assert!(bookmark_list(&reopen(&mut doc)).contains(&("closing".to_owned(), "After".to_owned())));
    let mut doc = doc_with_body(&body);
    let cell_two = paragraph_at(&doc, StoryKind::TableCell, "Cell two");
    doc.move_story_range(&bookmark_range(&doc, "cell"), first_run(&cell_two))
        .unwrap();
    assert!(bookmark_list(&reopen(&mut doc)).contains(&("cell".to_owned(), "Cell two".to_owned())));

    // A heading bookmark between the blocks of a cell, then a body range
    // after the table.
    let body = format!(
        "{}{}",
        one_cell_table(
            r#"<w:bookmarkStart w:id="4" w:name="_Toc217000001"/><w:p><w:r><w:t>Heading in cell</w:t></w:r><w:bookmarkEnd w:id="4"/></w:p>"#
        ),
        bookmarked_paragraph("Closing", 21, "closing")
    );
    for name in ["closing", "_Toc217000001"] {
        let mut doc = doc_with_body(&body);
        assert!(
            doc.remove_story_range(&bookmark_range(&doc, name)).unwrap(),
            "{name}"
        );
        assert_eq!(bookmark_list(&reopen(&mut doc)).len(), 1, "{name}");
    }
}

#[test]
fn a_bookmark_between_the_paragraphs_of_a_text_box_is_a_range_of_the_text_box() {
    let content = concat!(
        r#"<w:bookmarkStart w:id="7" w:name="boxed"/><w:p><w:r><w:t>Boxed</w:t></w:r></w:p>"#,
        r#"<w:bookmarkEnd w:id="7"/><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#,
    );
    let mut doc = doc_with_body(&format!(
        "<w:p><w:r><w:t>Host</w:t></w:r>{}</w:p>",
        text_box_run(1, content)
    ));
    let range = bookmark_range(&doc, "boxed");
    let (start, end) = (&range.range().start, &range.range().end);
    assert_eq!(start.location.story().kind(), StoryKind::TextBox);
    assert_eq!(
        start.location, end.location,
        "the bookmark wraps the first text box paragraph"
    );
    assert_eq!((start.run_index, end.run_index), (0, 1));

    assert!(doc.remove_story_range(&range).unwrap());
    let xml = main_part_xml(&doc.to_bytes().unwrap());
    assert_eq!(
        xml.matches("bookmarkStart").count(),
        1,
        "the text box's story range is its mc:Choice copy; the VML fallback keeps its own"
    );
    assert!(doc.story_ranges().unwrap().is_empty());
}

/// A document with two footnotes, "First note" and "Second note", where
/// `edit` rewrites the footnotes part.
fn doc_with_notes(edit: impl Fn(&str) -> String) -> Document {
    let mut doc = doc_with(&["Body"]);
    for text in ["First note", "Second note"] {
        let body = doc.paragraph_story_location(0).unwrap().unwrap();
        doc.create_footnote(&body, text).unwrap();
    }
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let xml = String::from_utf8(package.get_part("/word/footnotes.xml").unwrap().to_vec()).unwrap();
    package.set_part("/word/footnotes.xml", edit(&xml).into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn a_bookmark_after_the_last_paragraph_of_a_note_belongs_to_that_note() {
    // A collapsed bookmark after the first note's paragraph, before the
    // second note starts, as a producer that keeps a note's trailing
    // bookmark writes it.
    let doc = doc_with_notes(|xml| {
        let first = xml.find("First note").unwrap();
        let end = first + xml[first..].find("</w:footnote>").unwrap();
        format!(
            r#"{}<w:bookmarkStart w:id="11" w:name="noted"/><w:bookmarkEnd w:id="11"/>{}"#,
            &xml[..end],
            &xml[end..]
        )
    });
    let range = bookmark_range(&doc, "noted");
    let note = doc
        .story_items(range.range().start.location.story())
        .unwrap()
        .into_iter()
        .find_map(|item| item.text().unwrap())
        .unwrap();
    assert!(note.contains("First note"), "{note:?}");
    assert_eq!(
        range.range().start,
        range.range().end,
        "a collapsed bookmark at the note's end"
    );
}

/// `doc` with its header part edited by `edit`, reopened.
fn with_header_xml(doc: &mut Document, edit: impl Fn(&str) -> String) -> Document {
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let header = package
        .zip_entries()
        .unwrap()
        .into_iter()
        .map(|(name, _)| format!("/{name}"))
        .find(|name| name.contains("header"))
        .expect("a header part");
    let xml = String::from_utf8(package.get_part(&header).unwrap().to_vec()).unwrap();
    let edited = edit(&xml);
    assert_ne!(edited, xml, "the header was edited");
    package.set_part(&header, edited.into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn a_ref_reads_a_header_bookmark_that_starts_between_paragraphs() {
    // As Google Docs writes a bookmark: its start before the paragraph,
    // its end inside it.
    let mut doc = doc_with(&["See "]);
    doc.set_header("Header words");
    doc.paragraph_mut(0)
        .unwrap()
        .add_run("")
        .add_field(r"REF Head \h", "?")
        .unwrap();
    let mut doc = with_header_xml(&mut doc, |xml| {
        let start = xml.find("<w:p>").or_else(|| xml.find("<w:p ")).unwrap();
        let end = xml.rfind("</w:p>").unwrap();
        format!(
            r#"{}<w:bookmarkStart w:id="77" w:name="Head"/>{}<w:bookmarkEnd w:id="77"/>{}"#,
            &xml[..start],
            &xml[start..end],
            &xml[end..]
        )
    });
    doc.update_fields(&no_context()).unwrap();
    assert_eq!(texts(&doc), ["See Header words"]);
}

#[test]
fn a_ref_reads_a_header_bookmark_by_where_its_markers_sit() {
    // `wrap(start, paragraph, end)` places both markers in or around the
    // header paragraph; the REF reads what they wrap.
    let header_ref = |wrap: fn(&str, &str, &str) -> String, expected: &str| {
        let mut doc = doc_with(&["See "]);
        doc.set_header("Header words");
        doc.paragraph_mut(0)
            .unwrap()
            .add_run("")
            .add_field(r"REF Head \h", "?")
            .unwrap();
        let mut doc = with_header_xml(&mut doc, |xml| {
            let start = xml.find("<w:p>").or_else(|| xml.find("<w:p ")).unwrap();
            let end = xml.rfind("</w:p>").unwrap() + "</w:p>".len();
            format!(
                "{}{}{}",
                &xml[..start],
                wrap(
                    r#"<w:bookmarkStart w:id="77" w:name="Head"/>"#,
                    &xml[start..end],
                    r#"<w:bookmarkEnd w:id="77"/>"#
                ),
                &xml[end..]
            )
        });
        doc.update_fields(&no_context()).unwrap();
        assert_eq!(texts(&doc), [format!("See {expected}")]);
    };
    // Both markers between paragraphs, around the paragraph.
    header_ref(
        |start, paragraph, end| format!("{start}{paragraph}{end}"),
        "Header words",
    );
    // A collapsed bookmark before the paragraph: both lead it, empty.
    header_ref(
        |start, paragraph, end| format!("{start}{end}{paragraph}"),
        "",
    );
}

#[test]
fn finding_a_heading_never_finds_its_entry_in_the_table_of_contents() {
    let mut doc = Document::new();
    doc.add_paragraph("Scope").style("Heading1");
    doc.add_paragraph("Body text");
    doc.insert_toc(0, 1).unwrap();
    let doc = reopen(&mut doc);
    let heading = texts(&doc)
        .iter()
        .rposition(|text| text == "Scope")
        .unwrap();
    assert_eq!(doc.find_content_indices("Scope"), vec![heading]);
    assert_eq!(doc.find_content_index("Scope"), Some(heading));
    assert!(heading > 1, "the entry sits before the heading");
}

#[test]
fn finding_content_skips_toc_entry_styles_and_a_toc_block_control() {
    let toc_control = r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p><w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:r><w:t>Scope</w:t></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:sdtContent></w:sdt>"#;
    let styled =
        r#"<w:p><w:pPr><w:pStyle w:val="TOC2"/></w:pPr><w:r><w:t>Scope detail</w:t></w:r></w:p>"#;
    let heading =
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Scope</w:t></w:r></w:p>"#;
    let doc = doc_with_body(&format!("{toc_control}{styled}{heading}"));
    assert_eq!(doc.find_content_indices("Scope"), vec![2]);
}

const TOC_BEGIN: &str = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p>"#;
const TOC_END: &str = r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;

fn plain_paragraph(style: &str, text: &str) -> String {
    let style = if style.is_empty() {
        String::new()
    } else {
        format!(r#"<w:pPr><w:pStyle w:val="{style}"/></w:pPr>"#)
    };
    format!(r#"<w:p>{style}<w:r><w:t>{text}</w:t></w:r></w:p>"#)
}

#[test]
fn a_built_in_toc_control_is_found_by_its_title_but_not_by_its_entries() {
    let control = format!(
        r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr><w:sdtContent>{}{TOC_BEGIN}{}{TOC_END}</w:sdtContent></w:sdt>"#,
        plain_paragraph("TOCHeading", "Contents"),
        plain_paragraph("TOC1", "Scope"),
    );
    let heading = plain_paragraph("Heading1", "Scope");
    let doc = doc_with_body(&format!("{control}{heading}"));
    assert_eq!(doc.find_content_indices("Contents"), vec![0]);
    assert_eq!(doc.find_content_indices("Scope"), vec![1]);
}

#[test]
fn a_group_control_around_a_template_with_a_toc_is_found_by_its_other_paragraphs() {
    let group = format!(
        r#"<w:sdt><w:sdtPr><w:group/></w:sdtPr><w:sdtContent>{TOC_BEGIN}{}{TOC_END}{}{}</w:sdtContent></w:sdt>"#,
        plain_paragraph("TOC1", "Scope"),
        plain_paragraph("Heading1", "Scope"),
        plain_paragraph("", "Body text"),
    );
    let doc = doc_with_body(&group);
    assert_eq!(doc.find_content_indices("Scope"), vec![0]);
    assert_eq!(doc.find_content_indices("Body text"), vec![0]);
}

#[test]
fn a_toc_whose_end_sits_in_a_tracked_insertion_stops_there() {
    let end = r#"<w:p><w:ins w:id="9" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:fldChar w:fldCharType="end"/></w:r></w:ins></w:p>"#;
    let doc = doc_with_body(&format!(
        "{TOC_BEGIN}{}{end}{}{}",
        plain_paragraph("", "Scope entry"),
        plain_paragraph("Heading1", "Intro"),
        plain_paragraph("Heading1", "Scope"),
    ));
    assert_eq!(doc.find_content_indices("Scope"), vec![4]);
}

#[test]
fn a_toc_field_without_an_end_never_takes_the_rest_of_the_body() {
    let doc = doc_with_body(&format!(
        "{TOC_BEGIN}{}{}{}",
        plain_paragraph("TOC1", "Scope"),
        plain_paragraph("Heading1", "Intro"),
        plain_paragraph("Heading1", "Scope"),
    ));
    assert_eq!(doc.find_content_indices("Scope"), vec![3]);
}

#[test]
fn a_toc_instruction_split_across_runs_is_still_a_toc() {
    let begin = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TO</w:instrText></w:r><w:r><w:instrText xml:space="preserve">C \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p>"#;
    let doc = doc_with_body(&format!(
        "{begin}{}{TOC_END}{}",
        plain_paragraph("", "Scope"),
        plain_paragraph("Heading1", "Scope"),
    ));
    assert_eq!(doc.find_content_indices("Scope"), vec![3]);
}

#[test]
fn toc_entries_in_a_localized_style_are_skipped_by_the_style_name() {
    let mut doc = doc_with_body(&format!(
        "{}{}",
        plain_paragraph("TM1", "Scope"),
        plain_paragraph("Heading1", "Scope"),
    ));
    doc.add_style(oxoffice_docx::StyleBuilder::paragraph("TM1", "toc 1"))
        .unwrap();
    assert_eq!(doc.find_content_indices("Scope"), vec![1]);
}

const TITLED_TOC_BEGIN: &str = r#"<w:p><w:r><w:t>Contents</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-1" \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Scope entry</w:t></w:r></w:p>"#;

#[test]
fn a_title_before_the_toc_begin_is_found_but_not_the_entry_after_the_separator() {
    let doc = doc_with_body(&format!(
        "{TITLED_TOC_BEGIN}{}{TOC_END}{}",
        plain_paragraph("TOC1", "Scope entry two"),
        plain_paragraph("Heading1", "Scope entry"),
    ));
    assert_eq!(doc.find_content_indices("Contents"), vec![0]);
    assert_eq!(doc.find_content_indices("Scope entry"), vec![3]);
}

#[test]
fn a_titled_toc_in_a_block_control_is_found_by_its_title() {
    let doc = doc_with_body(&format!(
        r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr><w:sdtContent>{TITLED_TOC_BEGIN}{TOC_END}</w:sdtContent></w:sdt>{}"#,
        plain_paragraph("Heading1", "Scope entry"),
    ));
    assert_eq!(doc.find_content_indices("Contents"), vec![0]);
    assert_eq!(doc.find_content_indices("Scope entry"), vec![1]);
}

#[test]
fn the_title_insert_toc_writes_is_found_after_a_save_and_reopen() {
    let mut doc = Document::new();
    doc.add_paragraph("Scope").style("Heading1");
    doc.insert_toc(0, 1).unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(doc.find_content_indices("Table of Contents"), vec![0]);
    let heading = texts(&doc)
        .iter()
        .rposition(|text| text == "Scope")
        .unwrap();
    assert_eq!(doc.find_content_indices("Scope"), vec![heading]);
}

/// A paragraph of `depth` complex IF fields, each inside the one before.
fn nested_if_fields(depth: usize) -> String {
    let run = |inner: &str| format!("<w:r>{inner}</w:r>");
    let begin = run(r#"<w:fldChar w:fldCharType="begin"/>"#)
        + &run(r#"<w:instrText xml:space="preserve"> IF 1 = 1 </w:instrText>"#);
    let close = run(r#"<w:fldChar w:fldCharType="separate"/>"#)
        + &run("<w:t>x</w:t>")
        + &run(r#"<w:fldChar w:fldCharType="end"/>"#);
    format!(
        "<w:p>{}{}{}</w:p>",
        begin.repeat(depth),
        run("<w:t>x</w:t>"),
        close.repeat(depth)
    )
}

// Each field is admitted over its whole source, nested fields included, so a
// paragraph of fields nested n deep costs n squared at best: past the depth
// Word itself allows (20) a document is refused, naming the limit, rather
// than read for minutes.
#[test]
fn fields_nested_past_the_limit_are_refused_and_those_within_it_read() {
    let before = oxoffice_docx::typed_field_parse_count();
    let within = doc_with_body(&nested_if_fields(32));
    assert_eq!(texts(&within), ["x"]);
    // The text report reads every story: the typed scan of the fields.
    within.other_story_texts().unwrap();
    // The fields nested in the outermost come out of its parse: without that
    // each of the 32 is parsed on its own and the cost is cubic.
    let parses = oxoffice_docx::typed_field_parse_count() - before;
    assert!(
        parses <= 2,
        "{parses} paragraph parses for 32 nested fields"
    );
    let error = Document::from_bytes(&crate::support::docx_with_body(&nested_if_fields(33)))
        .err()
        .expect("33 nested fields are refused")
        .to_string();
    assert!(
        error.contains("nested more than 32 deep") && error.contains("word/document.xml"),
        "{error}"
    );
}

// The refusal names the part it came from, whichever story holds the fields.
#[test]
fn fields_nested_past_the_limit_in_a_header_a_note_or_a_comment_name_their_part() {
    for (part, end_tag) in [
        ("header", "</w:hdr>"),
        ("footnotes", "</w:footnote>"),
        ("comments", "</w:comment>"),
    ] {
        let mut doc = doc_with(&["body"]);
        doc.set_header("h");
        let id = doc.add_footnote("n");
        doc.paragraph_mut(0).unwrap().add_footnote_ref(id);
        doc.add_comment_on_text(
            "body",
            "me",
            "CM",
            oxoffice_docx::TextCommentOptions::default(),
        )
        .unwrap();
        let bytes = doc.to_bytes().unwrap();
        let name = crate::support::package_parts(&bytes)
            .into_keys()
            .find(|name| name.starts_with("word/") && name.contains(part))
            .map(|name| format!("/{name}"))
            .unwrap_or_else(|| panic!("a {part} part"));
        let mut package =
            oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
        let xml = String::from_utf8(package.get_part(&name).unwrap().to_vec()).unwrap();
        let end = xml.rfind(end_tag).expect("the end of the story");
        let deep = format!("{}{}{}", &xml[..end], nested_if_fields(33), &xml[end..]);
        package.set_part(&name, deep.into_bytes());
        let mut out = std::io::Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        // A comment part is read when the document opens, the others when its fields are listed.
        let error = Document::from_bytes(&out.into_inner())
            .and_then(|doc| doc.fields())
            .err()
            .unwrap_or_else(|| panic!("33 nested fields in {part} are refused"))
            .to_string();
        assert!(
            error.contains("nested more than 32 deep") && error.contains(&name),
            "{error}"
        );
    }
}

// A document of table cells has one story per cell: the paragraph positions
// are read in one pass over each part, not one pass per story, so the parts
// scanned for their story owners do not depend on the number of cells (400
// cells took 52 s when each story scanned the part again, 2.5 s now).
#[test]
fn rebuilding_the_generated_tables_of_a_document_of_table_cells_scans_its_parts_not_its_cells() {
    let scans = |cells: usize| {
        let rows: String = (0..cells)
            .map(|index| {
                format!(
                    r#"<w:tr><w:tc><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>H{index}</w:t></w:r></w:p></w:tc></w:tr>"#
                )
            })
            .collect();
        let body = format!(
            r#"<w:p><w:r><w:t>intro</w:t></w:r></w:p><w:tbl><w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid>{rows}</w:tbl><w:p/>"#
        );
        let mut doc = doc_with_body(&body);
        doc.insert_toc(0, 1).unwrap();
        let mut doc = reopen(&mut doc);
        let before = oxoffice_docx::story_owner_scan_count();
        doc.rebuild_generated_tables().unwrap();
        oxoffice_docx::story_owner_scan_count() - before
    };
    let (small, large) = (scans(5), scans(40));
    assert!(small > 0, "the rebuild scans no part");
    assert_eq!(small, large, "5 cells: {small} scans, 40 cells: {large}");
}
