//! Text boxes edited, deleted, replaced and reframed, and alternate content.

use super::*;

/// A run holding a text box, as each producer writes one: Word, LibreOffice
/// and Google write a DrawingML choice and a VML fallback, older files the
/// VML alone, some writers the DrawingML alone.
fn text_box_of_form(form: &str, content: &str) -> String {
    let run = crate::support::text_box_run(7, content);
    let between = |open: &str, close: &str| &run[run.find(open).unwrap()..run.find(close).unwrap()];
    match form {
        "alternate content" => run,
        "canvas" | "anchored canvas" => canvas_run(form == "anchored canvas", content),
        "drawing" => format!(
            r#"<w:r>{}</w:r>"#,
            between("<w:drawing>", "</mc:Choice>").replacen(
                "<w:drawing>",
                r#"<w:drawing xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">"#,
                1
            )
        ),
        _ => format!(
            r#"<w:r>{}</w:r>"#,
            between("<w:pict>", "</mc:Fallback>").replacen(
                "<w:pict>",
                r#"<w:pict xmlns:v="urn:schemas-microsoft-com:vml">"#,
                1
            )
        ),
    }
}

/// A run holding a drawing canvas, as Word writes its flowcharts: a
/// rectangle holding `content` and an arrow holding no text, inline or
/// anchored, DrawingML alone.
fn canvas_run(anchored: bool, content: &str) -> String {
    let (open, close) = if anchored {
        (
            concat!(
                r#"<wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" "#,
                r#"behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>"#,
                r#"<wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH>"#,
                r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>"#,
                r#"<wp:extent cx="1828800" cy="914400"/><wp:wrapNone/>"#
            ),
            "</wp:anchor>",
        )
    } else {
        (
            r#"<wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="1828800" cy="914400"/>"#,
            "</wp:inline>",
        )
    };
    format!(
        concat!(
            r#"<w:r><w:drawing xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" "#,
            r#"xmlns:wpc="http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas" "#,
            r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">{open}"#,
            r#"<wp:docPr id="2" name="Canvas 2"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas"><wpc:wpc><wpc:bg/><wpc:whole/>"#,
            r#"<wps:wsp><wps:cNvPr id="3" name="Rectangle 3"/><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr>"#,
            r#"<wps:txbx><w:txbxContent>{content}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp>"#,
            r#"<wps:wsp><wps:cNvPr id="5" name="Down Arrow 5"/><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="downArrow"><a:avLst/></a:prstGeom></wps:spPr><wps:bodyPr/></wps:wsp>"#,
            r#"</wpc:wpc></a:graphicData></a:graphic>{close}</w:drawing></w:r>"#
        ),
        open = open,
        close = close,
        content = content,
    )
}

#[test]
fn a_text_box_edited_inside_is_tracked_inside_each_copy_of_the_box() {
    // An edit inside a box is marked inside it, in each copy an alternate
    // content holds, as Word marks it: the redline is valid and resolves to
    // either version, in the body or a header, formatting compared or
    // ignored, by run or by word, with a drawing inside the box or not, in
    // a drawing canvas too. Text typed into an empty box and an edit beside
    // the box as well compare the same.
    let paragraph = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let version = |part: &str, before: &str, form: &str, content: &str| {
        let boxed = text_box_of_form(form, content);
        if part == "document.xml" {
            return doc_with_body(&format!(
                r#"<w:p><w:r><w:t xml:space="preserve">{before} </w:t></w:r>{boxed}</w:p>{}"#,
                plain("Tail.")
            ));
        }
        let mut doc = doc_with(&["Body."]);
        doc.set_header(before);
        with_part(&mut doc, part, |xml| {
            xml.replacen("<w:r>", &format!("{boxed}<w:r>"), 1)
        })
    };
    let (body, header) = ("document.xml", "header1.xml");
    // A drawing inside the box, beside the edited words.
    let shape = concat!(
        r#"<w:r><w:drawing xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
        r#"xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
        r#"<wp:inline distT="0" distB="0" distL="0" distR="0">"#,
        r#"<wp:extent cx="91440" cy="91440"/><wp:docPr id="40" name="Shape 40"/>"#,
        r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
        r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
        r#"<wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#,
        r#"</wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    );
    let (run, word) = (ComparisonGranularity::Run, ComparisonGranularity::Word);
    for (form, case, part, ignore_formatting, granularity) in [
        ("alternate content", "edit inside", body, false, run),
        (
            "alternate content",
            "typed into an empty box",
            body,
            false,
            run,
        ),
        ("alternate content", "edit beside too", body, false, run),
        ("alternate content", "edit inside", body, true, run),
        ("alternate content", "edit inside", header, true, run),
        (
            "alternate content",
            "edit beside a drawing",
            body,
            false,
            word,
        ),
        ("drawing", "edit inside", body, false, run),
        ("drawing", "edit inside", body, false, word),
        ("drawing", "edit beside a drawing", body, false, run),
        ("drawing", "edit beside a drawing", body, false, word),
        ("vml", "edit inside", body, false, run),
        ("vml", "edit beside a drawing", body, false, word),
        ("canvas", "edit inside", body, false, word),
        ("anchored canvas", "edit inside", body, false, run),
        ("anchored canvas", "edit inside", body, false, word),
        ("anchored canvas", "edit beside only", body, false, word),
    ] {
        let copies = if form == "alternate content" { 2 } else { 1 };
        // An edit beside an unchanged box leaves the box as written.
        let unchanged = case == "edit beside only";
        let (from, to, text) = if case == "typed into an empty box" {
            ("<w:p/>".to_owned(), paragraph("Typed"), "Typed")
        } else if case == "edit beside only" {
            let inside = paragraph("Inside the box");
            (inside.clone(), inside, "Inside the box")
        } else if case == "edit beside a drawing" {
            let inside = |text: &str| paragraph(text).replace("</w:p>", &format!("{shape}</w:p>"));
            (
                inside("Inside the box"),
                inside("Within the box"),
                "Within the box",
            )
        } else {
            (
                paragraph("Inside the box"),
                paragraph("Within the box"),
                "Within the box",
            )
        };
        let beside = if matches!(case, "edit beside too" | "edit beside only") {
            "After"
        } else {
            "Before"
        };
        let case = format!(
            "{form}, {case}, {part}, ignore formatting {ignore_formatting}, {granularity:?}"
        );
        let options = ComparisonOptions {
            ignore_formatting,
            granularity,
            ..ComparisonOptions::default()
        };
        let edited = version(part, beside, form, &to);
        let mut doc = version(part, "Before", form, &from);
        let diagnostics = doc
            .compare_with_options(&edited, AUTHOR, DATE, &options)
            .unwrap_or_else(|error| panic!("{case}: {error}"));
        assert!(diagnostics.is_empty(), "{case}: {diagnostics:?}");
        let mut doc = reopen(&mut doc);
        let report = doc.validate().unwrap();
        assert!(report.is_valid(), "{case}: {:?}", report.findings);
        let xml = part_xml(&mut doc, part);
        let marked = xml
            .split("</w:txbxContent>")
            .filter(|piece| {
                piece
                    .rfind("<w:txbxContent")
                    .is_some_and(|at| piece[at..].contains("<w:ins "))
            })
            .count();
        assert_eq!(marked, if unchanged { 0 } else { copies }, "{case}: {xml}");
        let (mut accepted, mut rejected) = (accepted(&mut doc), rejected(&mut doc));
        // The first word is the changed one, whole by run or by word.
        let first = text.split(' ').next().unwrap();
        let written =
            |doc: &mut Document| part_xml(doc, part).matches(&format!(">{first}")).count();
        assert_eq!(written(&mut accepted), copies, "{case}");
        assert_eq!(
            written(&mut rejected),
            if unchanged { copies } else { 0 },
            "{case}"
        );
        assert_eq!(story_texts(&accepted), story_texts(&edited), "{case}");
        assert_eq!(
            story_texts(&rejected),
            story_texts(&version(part, "Before", form, &from)),
            "{case}"
        );
    }
}

#[test]
fn a_text_box_host_written_again_alike_is_compared_inside() {
    // An in-place edit may write the run holding a box again, alike: its
    // declarations repeated from its part, its properties written otherwise.
    // The box is the same box, and an edit inside it is tracked inside it,
    // not as the run deleted and inserted again.
    let run = crate::support::text_box_run(7, &plain("Inside the box"));
    let start = run.find("<mc:AlternateContent").unwrap() + "<mc:AlternateContent".len();
    let declarations = &run[start..start + run[start..].find('>').unwrap()];
    let version = |text: &str, host_start: &str| {
        let host = run
            .replacen(declarations, "", 1)
            .replace("Inside the box", text);
        let host = host.replacen("<w:r>", host_start, 1);
        with_part(
            &mut doc_with_body(&plain("Placeholder.")),
            "document.xml",
            |xml| {
                let body = xml.replacen("<w:body>", &format!("<w:body{declarations}>"), 1);
                body.replacen(&plain("Placeholder."), &format!("<w:p>{host}</w:p>"), 1)
            },
        )
    };
    // The last row differs by a property the model does not read: the run is
    // not alike, and the box is redlined whole.
    for (original, edited, alike) in [
        ("<w:r>".to_owned(), format!("<w:r{declarations}>"), true),
        ("<w:r><w:rPr/>".to_owned(), "<w:r>".to_owned(), true),
        (
            r#"<w:r><w:rPr><w:b w:val="1"/></w:rPr>"#.to_owned(),
            "<w:r><w:rPr><w:b/></w:rPr>".to_owned(),
            true,
        ),
        (
            "<w:r><w:rPr><w:b/></w:rPr>".to_owned(),
            "<w:r><w:rPr><w:b/><w:futureEffect/></w:rPr>".to_owned(),
            false,
        ),
    ] {
        let mut doc = version("Inside the box", &original);
        let diagnostics = doc
            .compare(&version("Within the box", &edited), AUTHOR, DATE)
            .unwrap();
        assert!(diagnostics.is_empty(), "{original}: {diagnostics:?}");
        let xml = part_xml(&mut reopen(&mut doc), "document.xml");
        if !alike {
            assert!(xml.matches("<mc:AlternateContent").count() > 1, "{xml}");
            continue;
        }
        assert_eq!(
            xml.matches("<mc:AlternateContent").count(),
            1,
            "{original}: {xml}"
        );
        assert_eq!(xml.matches(">Within the box</w:t>").count(), 2, "{xml}");
    }
}

#[test]
fn a_text_box_deleted_replaced_or_reframed_is_redlined_with_its_text_deleted_inside() {
    // A box deleted or replaced, or whose frame or run changed as well as
    // its text, is deleted and inserted whole: each copy of the deleted box
    // holds its text deleted inside, as the deletion around it needs. The
    // redline is valid and resolves to either version, in each copy, in the
    // body, a header or a note, formatting compared or ignored, the text box
    // story compared or ignored.
    let paragraph = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let (inside, within) = ("Inside the box", "Within the box");
    let anchored = |run: String| {
        run.replacen(
            r#"<wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="914400" cy="914400"/>"#,
            concat!(
                r#"<wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" "#,
                r#"relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">"#,
                r#"<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset>"#,
                r#"</wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset>"#,
                r#"</wp:positionV><wp:extent cx="914400" cy="914400"/><wp:wrapSquare wrapText="bothSides"/>"#,
            ),
            1,
        )
        .replacen("</wp:inline>", "</wp:anchor>", 1)
    };
    // The original box run, the edited one and the edited tail paragraph.
    let shape = |form: &str, shape: &str| -> (String, String, String) {
        let from = text_box_of_form(form, &paragraph(inside));
        let to = text_box_of_form(form, &paragraph(within));
        let tail = "Tail.".to_owned();
        match shape {
            "deleted" => (from, String::new(), "Tails.".to_owned()),
            "replaced by text" => (from, "<w:r><w:t>Instead</w:t></w:r>".to_owned(), tail),
            "resized" => (
                from,
                to.replace(r#"cy="914400""#, r#"cy="1828800""#).replace(
                    r#"<v:shape id="tb7">"#,
                    r#"<v:shape id="tb7" style="height:144pt">"#,
                ),
                tail,
            ),
            "anchored" => (from, anchored(to), tail),
            "edited anchored" => (anchored(from), anchored(to), tail),
            "run formatted" => (
                from,
                to.replacen("<w:r>", "<w:r><w:rPr><w:b/></w:rPr>", 1),
                tail,
            ),
            "text beside" => (
                from.replacen("<w:r>", "<w:r><w:t>A</w:t>", 1),
                to.replacen("<w:r>", "<w:r><w:t>B</w:t>", 1),
                tail,
            ),
            "moved" => (
                from,
                String::new(),
                format!("Tail.</w:t></w:r>{to}<w:r><w:t>"),
            ),
            "nested" => {
                // A box holding a VML box, both edited inside.
                let nested = |outer: &str, inner: &str| {
                    let inner = text_box_of_form("vml", &paragraph(inner)).replace("tb7", "tb8");
                    text_box_of_form(form, &format!("{}<w:p>{inner}</w:p>", paragraph(outer)))
                };
                (nested(inside, "Inner"), nested(within, "Inner box"), tail)
            }
            _ => (from, to, tail),
        }
    };
    let version = |part: &str, boxed: &str, tail: &str| {
        if part == "document.xml" {
            return doc_with_body(&format!(
                r#"<w:p><w:r><w:t xml:space="preserve">Before </w:t></w:r>{boxed}</w:p>{}"#,
                plain(tail)
            ));
        }
        let mut doc = if part == "header1.xml" {
            let mut doc = doc_with(&[tail]);
            doc.set_header("Before");
            doc
        } else {
            doc_with_notes(&[(tail, Some("Before"))])
        };
        if boxed.is_empty() {
            return reopen(&mut doc);
        }
        with_part(&mut doc, part, |xml| {
            let at = xml.rfind("<w:r>").unwrap();
            format!("{}{boxed}{}", &xml[..at], &xml[at..])
        })
    };
    // A document as another writer writes it, the main namespaces under
    // other prefixes (`ox0:r`).
    let other_prefixes = |mut doc: Document| {
        let bytes = doc.to_bytes().unwrap();
        let rewritten =
            oxoffice_xml_test::rewrite_package(&bytes, oxoffice_xml_test::Writing::OtherPrefixes);
        Document::from_bytes(&rewritten.unwrap().0).unwrap()
    };
    // The part as `w` and `wp` write it, whatever prefixes it binds them to.
    let plain_prefixes = |mut xml: String| {
        for (uri, plain) in [
            (
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
                "w",
            ),
            (
                "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
                "wp",
            ),
        ] {
            let declared = xml.split(&format!(r#"="{uri}""#)).next().unwrap();
            let prefix = declared.rsplit("xmlns:").next().unwrap().to_owned();
            if prefix != plain && !prefix.contains(['<', ' ']) {
                xml = xml
                    .replace(&format!("<{prefix}:"), &format!("<{plain}:"))
                    .replace(&format!("</{prefix}:"), &format!("</{plain}:"));
            }
        }
        xml
    };
    let (body, header, notes) = ("document.xml", "header1.xml", "footnotes.xml");
    let rows = [
        ("alternate content", "deleted", body, false, false),
        ("alternate content", "replaced by text", body, true, false),
        ("alternate content", "resized", body, false, false),
        ("alternate content", "anchored", body, true, false),
        ("alternate content", "run formatted", body, true, false),
        ("alternate content", "text beside", body, true, false),
        ("alternate content", "moved", body, false, false),
        ("alternate content", "run formatted", body, false, false),
        ("alternate content", "nested", body, false, false),
        ("drawing", "deleted", body, false, false),
        ("drawing", "anchored", body, false, false),
        ("vml", "resized", body, false, false),
        ("alternate content", "deleted", header, false, false),
        ("alternate content", "edited", notes, false, false),
        ("alternate content", "resized", notes, true, false),
        ("alternate content", "deleted", body, false, true),
        ("alternate content", "nested", body, false, true),
        ("vml", "run formatted", body, true, true),
    ];
    // Under other prefixes, a box tracked inside (body, header, note,
    // ignored) and one replaced whole.
    let written_otherwise = [
        ("alternate content", "edited", body, false, false),
        ("alternate content", "edited anchored", body, false, false),
        ("alternate content", "nested", body, false, false),
        ("alternate content", "edited", header, false, false),
        ("alternate content", "edited", header, true, false),
        ("alternate content", "edited", notes, false, false),
        ("alternate content", "nested", body, false, true),
        ("alternate content", "resized", body, false, false),
    ];
    let rows = rows.map(|row| (row, false));
    for ((form, change, part, ignore_formatting, boxes_ignored), otherwise) in rows
        .into_iter()
        .chain(written_otherwise.map(|row| (row, true)))
    {
        let case = format!(
            "{form}, {change}, {part}, ignore formatting {ignore_formatting}, boxes ignored {boxes_ignored}, other prefixes {otherwise}"
        );
        let (from, to, tail) = shape(form, change);
        let version = |part: &str, boxed: &str, tail: &str| {
            let doc = version(part, boxed, tail);
            if otherwise { other_prefixes(doc) } else { doc }
        };
        let original = version(part, &from, "Tail.");
        let edited = version(part, &to, &tail);
        let mut options = ComparisonOptions {
            ignore_formatting,
            ..ComparisonOptions::default()
        };
        if boxes_ignored {
            options.ignored_stories.push(ComparisonStoryKind::TextBox);
        }
        let mut doc = version(part, &from, "Tail.");
        let diagnostics = doc
            .compare_with_options(&edited, AUTHOR, DATE, &options)
            .unwrap_or_else(|error| panic!("{case}: {error}"));
        assert!(diagnostics.is_empty(), "{case}: {diagnostics:?}");
        let mut doc = reopen(&mut doc);
        let report = doc.validate().unwrap();
        assert!(report.is_valid(), "{case}: {:?}", report.findings);
        let copies = if form == "alternate content" { 2 } else { 1 };
        let part_xml = |doc: &mut Document, part: &str| plain_prefixes(part_xml(doc, part));
        // A box deleted and inserted whole has a drawing id of its own.
        let xml = part_xml(&mut doc, part);
        let mut ids = xml
            .split(r#"<wp:docPr id=""#)
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap())
            .collect::<Vec<_>>();
        let drawings = ids.len();
        assert!(form == "vml" || drawings > 0, "{case}: {xml}");
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), drawings, "{case}: {xml}");
        // The route a row pins: a box compared inside keeps its one
        // alternate content, one replaced whole is deleted and inserted.
        let alternate_contents = match (change, ignore_formatting) {
            ("nested" | "edited" | "edited anchored", _) => Some(1),
            ("run formatted", false) => Some(2),
            ("resized", _) if form == "alternate content" => Some(2),
            _ => None,
        };
        if let Some(expected) = alternate_contents {
            let written = xml.matches("<mc:AlternateContent").count();
            assert_eq!(written, expected, "{case}: {xml}");
        }
        if !boxes_ignored {
            let deleted = xml.matches(&format!(">{inside}</w:delText>")).count();
            assert_eq!(deleted, copies, "{case}: {xml}");
        }
        // Ignored, a box both versions hold keeps the original's text.
        let texts = |doc: &Document| {
            story_texts(doc)
                .into_iter()
                .filter(|(_, text)| {
                    !boxes_ignored
                        || ![inside, within, "Inner", "Inner box"].contains(&text.as_str())
                })
                .collect::<Vec<_>>()
        };
        let (mut accepted, mut rejected) = (accepted(&mut doc), rejected(&mut doc));
        assert_eq!(texts(&accepted), texts(&edited), "{case}");
        assert_eq!(texts(&rejected), texts(&original), "{case}");
        let (mut edited, mut original) = (edited, original);
        // Each document saved once; both texts are counted in its part.
        let (rejected_xml, original_xml) =
            (part_xml(&mut rejected, part), part_xml(&mut original, part));
        let kept =
            (!boxes_ignored).then(|| (part_xml(&mut accepted, part), part_xml(&mut edited, part)));
        for text in [inside, within] {
            let text = format!(">{text}<");
            if let Some((accepted_xml, edited_xml)) = &kept {
                assert_eq!(
                    accepted_xml.matches(&text).count(),
                    edited_xml.matches(&text).count(),
                    "{case}"
                );
            }
            assert_eq!(
                rejected_xml.matches(&text).count(),
                original_xml.matches(&text).count(),
                "{case}"
            );
        }
    }
}

/// A run holding a group of two rectangles holding text, as Word writes one:
/// a DrawingML group in `mc:Choice`, anchored or inline, and a VML group of the same
/// boxes in `mc:Fallback`.
fn text_box_group_run(anchored: bool, first: &str, second: &str) -> String {
    let shape = |id: u32, content: &str| {
        format!(
            concat!(
                r#"<wps:wsp><wps:cNvPr id="{id}" name="Rectangle {id}"/><wps:cNvSpPr/><wps:spPr>"#,
                r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>"#,
                r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent>"#,
                r#"{content}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp>"#,
            ),
            id = id,
            content = content,
        )
    };
    let copy = |id: u32, content: &str| {
        format!(
            r#"<v:shape id="s{id}"><v:textbox><w:txbxContent>{content}</w:txbxContent></v:textbox></v:shape>"#
        )
    };
    let graphic = format!(
        concat!(
            r#"<wp:extent cx="1828800" cy="914400"/><wp:effectExtent l="0" t="0" r="0" b="0"/>{wrap}"#,
            r#"<wp:docPr id="9" name="Group 9"/><wp:cNvGraphicFramePr/>"#,
            r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><wpg:wgp>"#,
            r#"<wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/>"#,
            r#"<a:chOff x="0" y="0"/><a:chExt cx="1828800" cy="914400"/></a:xfrm></wpg:grpSpPr>"#,
            r#"{first}{second}</wpg:wgp></a:graphicData></a:graphic>"#,
        ),
        wrap = if anchored { "<wp:wrapNone/>" } else { "" },
        first = shape(10, first),
        second = shape(11, second),
    );
    let frame = if anchored {
        format!(
            concat!(
                r#"<wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" "#,
                r#"behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>"#,
                r#"<wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH>"#,
                r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>"#,
                r#"{graphic}</wp:anchor>"#,
            ),
            graphic = graphic
        )
    } else {
        format!(r#"<wp:inline distT="0" distB="0" distL="0" distR="0">{graphic}</wp:inline>"#)
    };
    format!(
        concat!(
            r#"<w:r><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" "#,
            r#"xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" "#,
            r#"xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" "#,
            r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
            r#"xmlns:v="urn:schemas-microsoft-com:vml"><mc:Choice Requires="wpg"><w:drawing>{frame}</w:drawing>"#,
            r#"</mc:Choice><mc:Fallback><w:pict><v:group id="g9">{first}{second}</v:group></w:pict>"#,
            r#"</mc:Fallback></mc:AlternateContent></w:r>"#,
        ),
        frame = frame,
        first = copy(10, first),
        second = copy(11, second),
    )
}

#[test]
fn a_group_of_text_boxes_compares_inside_each_box_and_beside_it() {
    // Each box of a group is compared as its own story and the group around
    // them once, anchored or inline, in the body or a header: an edit
    // beside the group or inside one of its boxes resolves to either
    // version, compared by run or by word.
    let paragraph = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let version = |part: &str, anchored: bool, before: &str, inside: &str| {
        let group = text_box_group_run(anchored, &paragraph(inside), &paragraph("Second box"));
        if part == "document.xml" {
            return doc_with_body(&format!(
                r#"<w:p><w:r><w:t xml:space="preserve">{before} </w:t></w:r>{group}</w:p>{}"#,
                plain("Tail.")
            ));
        }
        let mut doc = doc_with(&[before]);
        doc.set_header("Header.");
        with_part(&mut doc, part, |xml| {
            xml.replacen("<w:r>", &format!("{group}<w:r>"), 1)
        })
    };
    let (body, header) = ("document.xml", "header1.xml");
    let (unchanged, changed) = ("First box", "Changed box");
    for (part, anchored, edited_before, edited_inside) in [
        (body, true, "After", unchanged),
        (body, false, "After", unchanged),
        (body, true, "Before", changed),
        (body, false, "Before", changed),
        (header, true, "After", unchanged),
    ] {
        for granularity in [ComparisonGranularity::Run, ComparisonGranularity::Word] {
            let case = format!(
                "{part}, anchored {anchored}, {edited_before}, {edited_inside}, {granularity:?}"
            );
            let options = ComparisonOptions {
                granularity,
                ..ComparisonOptions::default()
            };
            let original = || version(part, anchored, "Before", unchanged);
            let edited = version(part, anchored, edited_before, edited_inside);
            let mut doc = original();
            doc.compare_with_options(&edited, AUTHOR, DATE, &options)
                .unwrap_or_else(|error| panic!("{case}: {error}"));
            let mut doc = reopen(&mut doc);
            assert_eq!(
                story_texts(&accepted(&mut doc)),
                story_texts(&edited),
                "{case}"
            );
            assert_eq!(
                story_texts(&rejected(&mut doc)),
                story_texts(&original()),
                "{case}"
            );
        }
    }
}

#[test]
fn an_edit_inside_alternate_content_holding_runs_or_paragraphs_is_refused_naming_it() {
    // An mc:AlternateContent holding runs or paragraphs is kept as written:
    // the model reads none of its branches, so a change inside one is
    // refused with a message naming it, in a paragraph, the body or a cell,
    // in the choice or the fallback. One holding a text box compares inside
    // the box.
    let alternate = |choice: &str, fallback: &str| {
        format!(
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="w14">{choice}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback></mc:AlternateContent>"#
        )
    };
    let run = |text: &str| format!("<w:r><w:t>{text}</w:t></w:r>");
    let paragraph = |text: &str| format!("<w:p>{}</w:p>", run(text));
    let version = |shape: &str, choice: &str, fallback: &str| {
        let body = match shape {
            "paragraph" => format!(
                "<w:p>{}{}</w:p>",
                run("Before "),
                alternate(&run(choice), &run(fallback))
            ),
            "body" => alternate(&paragraph(choice), &paragraph(fallback)),
            "body text box" => alternate(
                &format!(
                    "<w:p>{}</w:p>",
                    text_box_of_form("drawing", &paragraph(choice))
                ),
                &format!(
                    "<w:p>{}</w:p>",
                    text_box_of_form("vml", &paragraph(fallback))
                ),
            ),
            _ => format!(
                "<w:tbl><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid><w:tr><w:tc>{}{}</w:tc></w:tr></w:tbl>",
                paragraph("Cell."),
                alternate(&paragraph(choice), &paragraph(fallback))
            ),
        };
        doc_with_body(&format!("{body}{}", plain("Tail.")))
    };
    for (shape, choice, fallback) in [
        ("paragraph", "Changed choice", "Fallback"),
        ("body", "Choice", "Changed fallback"),
        ("cell", "Changed choice", "Fallback"),
        ("body text box", "Changed choice", "Changed fallback"),
    ] {
        let mut doc = version(shape, "Choice", "Fallback");
        let edited = version(shape, choice, fallback);
        let result = doc.compare(&edited, AUTHOR, DATE);
        if shape == "body text box" {
            result.unwrap_or_else(|error| panic!("{shape}: {error}"));
            let mut doc = reopen(&mut doc);
            assert_eq!(story_texts(&accepted(&mut doc)), story_texts(&edited));
            continue;
        }
        let error = result.unwrap_err().to_string();
        assert!(
            error.contains("inside an mc:AlternateContent holding runs or paragraphs")
                && error.contains("make the edit outside it"),
            "{shape}: {error}"
        );
    }
    // One holding a text box, as DrawingML or VML, is never taken for one
    // holding runs or paragraphs, even when it is removed whole.
    for form in ["drawing", "vml"] {
        let boxed = format!("<w:p>{}</w:p>", text_box_of_form(form, &paragraph("Box")));
        let mut doc = doc_with_body(&format!(
            "{}{}",
            alternate(&boxed, "<w:p/>"),
            plain("Tail.")
        ));
        let error = doc
            .compare(&doc_with_body(&plain("Tail.")), AUTHOR, DATE)
            .map_or_else(|error| error.to_string(), |_| String::new());
        assert!(
            !error.contains("holding runs or paragraphs"),
            "{form}: {error}"
        );
    }
}
