//! `validate --fix`: the faults of form it rewrites, the ones it leaves, and
//! what it keeps (every other byte, the text of the deck, its own output).

use std::io::Cursor;

use oxoffice_opc::OpcPackage;
use oxoffice_pptx::{Emu, Presentation};

use crate::support::new_deck;

const SLIDE: &str = "/ppt/slides/slide1.xml";
const NOTES: &str = "/ppt/notesSlides/notesSlide1.xml";
const PRESENTATION: &str = "/ppt/presentation.xml";
const NOTES_MASTER: &str = "/ppt/notesMasters/notesMaster1.xml";

/// One blank slide holding a textbox of one paragraph, with speaker notes:
/// the issue's deck, before its faults are written in.
fn plain_deck() -> Vec<u8> {
    let mut prs = new_deck();
    prs.add_slide(6).expect("the blank layout");
    prs.slide_mut(0)
        .unwrap()
        .add_textbox(Emu(914_400), Emu(914_400), Emu(7_315_200), Emu(914_400))
        .unwrap()
        .set_text("Term and its definition")
        .unwrap();
    prs.set_notes_text(0, "Speaker notes").unwrap();
    prs.to_bytes().unwrap()
}

/// A rewrite of a part's XML.
type Edit<'a> = &'a dyn Fn(&str) -> String;

/// `bytes` with each part of `edits` rewritten by its function.
fn edited(bytes: &[u8], edits: &[(&str, Edit<'_>)]) -> Vec<u8> {
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    for (part, edit) in edits {
        let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
        let changed = edit(&xml);
        assert_ne!(changed, xml, "the edit of {part} changes it");
        package.set_part(part, changed.into_bytes());
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    out.into_inner()
}

/// The first paragraph's properties written before its run, then `repeat`
/// after the run.
fn properties_twice(first: &'static str, repeat: &'static str) -> impl Fn(&str) -> String {
    move |xml| {
        let paragraph = xml.find("<a:p>").expect("a paragraph") + "<a:p>".len();
        let run_end = xml[paragraph..].find("</a:r>").unwrap() + paragraph + "</a:r>".len();
        format!(
            "{}{first}{}{repeat}{}",
            &xml[..paragraph],
            &xml[paragraph..run_end],
            &xml[run_end..]
        )
    }
}

/// The paragraph's end properties written twice, identical.
fn end_properties_twice(xml: &str) -> String {
    let end = xml.find("</a:p>").unwrap();
    let properties = "<a:endParaRPr lang=\"en-US\" dirty=\"0\"/>";
    format!("{}{properties}{properties}{}", &xml[..end], &xml[end..])
}

/// The first `name` element written twice, identical.
fn twice(name: &'static str) -> impl Fn(&str) -> String {
    move |xml| {
        let start = [" ", ">", "/"]
            .iter()
            .filter_map(|next| xml.find(&format!("<{name}{next}")))
            .min()
            .unwrap_or_else(|| panic!("a {name}"));
        let open_end = xml[start..].find('>').unwrap() + start + 1;
        let end = if xml[..open_end].ends_with("/>") {
            open_end
        } else {
            let close = format!("</{name}>");
            xml[start..].find(&close).unwrap() + start + close.len()
        };
        format!("{}{}{}", &xml[..end], &xml[start..end], &xml[end..])
    }
}

/// `element` written twice right after the first `anchor` closes.
fn inserted_twice(anchor: &'static str, element: &'static str) -> impl Fn(&str) -> String {
    move |xml| {
        let at = xml.find(anchor).unwrap_or_else(|| panic!("a {anchor}")) + anchor.len();
        format!("{}{element}{element}{}", &xml[..at], &xml[at..])
    }
}

/// A complete shape style.
const STYLE: &str = "<p:style><a:lnRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:lnRef>\
    <a:fillRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:fillRef>\
    <a:effectRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:effectRef>\
    <a:fontRef idx=\"minor\"><a:schemeClr val=\"tx1\"/></a:fontRef></p:style>";

/// `<p:notesMasterIdLst>` moved after `<p:sldIdLst>`.
fn notes_list_after_slides(xml: &str) -> String {
    let start = xml.find("<p:notesMasterIdLst>").unwrap();
    let end = xml.find("</p:notesMasterIdLst>").unwrap() + "</p:notesMasterIdLst>".len();
    let list = &xml[start..end];
    let without = format!("{}{}", &xml[..start], &xml[end..]);
    let slides = without.find("</p:sldIdLst>").unwrap() + "</p:sldIdLst>".len();
    format!("{}{list}{}", &without[..slides], &without[slides..])
}

/// `<p:sldSz>` written twice.
fn slide_size_twice(xml: &str) -> String {
    let start = xml.find("<p:sldSz").unwrap();
    let end = xml[start..].find('>').unwrap() + start + 1;
    format!("{}{}{}", &xml[..end], &xml[start..end], &xml[end..])
}

/// The notes master on the slide master's theme part, its own theme removed
/// (the shared theme of #1039).
fn notes_master_on_the_slide_theme(bytes: &[u8]) -> Vec<u8> {
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let relationships = package.get_part_rels_mut(NOTES_MASTER).unwrap();
    let theme = relationships
        .items
        .iter_mut()
        .find(|item| item.target.contains("theme"))
        .unwrap();
    let own = OpcPackage::resolve_rel_target(NOTES_MASTER, &theme.target);
    theme.target = "../theme/theme1.xml".to_owned();
    assert_ne!(own, "/ppt/theme/theme1.xml");
    package.remove_part(&own);
    package.content_types.remove_override(&own);
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    out.into_inner()
}

/// The shared theme moved to `/ppt/look/theme1.xml`, with a relative
/// relationship to a picture (`../media/image9.png`).
fn shared_theme_outside_the_theme_folder(bytes: &[u8]) -> Vec<u8> {
    let (old, new) = ("/ppt/theme/theme1.xml", "/ppt/look/theme1.xml");
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let data = package.get_part(old).unwrap().to_vec();
    let content_type = package
        .content_types
        .content_type_for(old)
        .unwrap()
        .to_owned();
    let mut relationships = package.remove_part_rels(old).unwrap_or_default();
    relationships.add(
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
        "../media/image9.png",
    );
    package.remove_part(old);
    package.content_types.remove_override(old);
    package.set_part(new, data);
    package.set_part_rels(new, relationships);
    package.content_types.add_override(new, &content_type);
    package.set_part("/ppt/media/image9.png", b"\x89PNG\r\n\x1a\n".to_vec());
    package.content_types.add_default("png", "image/png");
    let names: Vec<String> = package.parts.keys().cloned().collect();
    for name in names {
        if let Some(relationships) = package.get_part_rels_mut(&name) {
            for item in &mut relationships.items {
                if OpcPackage::resolve_rel_target(&name, &item.target) == old {
                    item.target = item.target.replace("theme/theme1.xml", "look/theme1.xml");
                }
            }
        }
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    out.into_inner()
}

struct Row {
    name: &'static str,
    input: Vec<u8>,
    /// Kind, rewrite and part of each fix, in order.
    fixed: &'static [(&'static str, &'static str, &'static str)],
    /// Kind of each issue left and a phrase of its reason.
    left: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    let plain = plain_deck();
    let identical = properties_twice("<a:pPr algn=\"l\"/>", "<a:pPr algn=\"l\"/>");
    let differing = properties_twice("<a:pPr algn=\"l\"/>", "<a:pPr algn=\"r\"/>");
    vec![
        Row {
            name: "a deck without faults is copied",
            input: plain.clone(),
            fixed: &[],
            left: &[],
        },
        Row {
            name: "an identical repeat of a:pPr is dropped",
            input: edited(&plain, &[(SLIDE, &identical)]),
            fixed: &[("repeated_xml_child", "drop_identical_copy", SLIDE)],
            left: &[],
        },
        Row {
            name: "an identical repeat in speaker notes is dropped",
            input: edited(&plain, &[(NOTES, &identical)]),
            fixed: &[("repeated_xml_child", "drop_identical_copy", NOTES)],
            left: &[],
        },
        Row {
            name: "an identical repeat of a:endParaRPr is dropped, and the deck opens",
            input: edited(&plain, &[(SLIDE, &end_properties_twice)]),
            fixed: &[("repeated_xml_child", "drop_identical_copy", SLIDE)],
            left: &[],
        },
        Row {
            name: "an identical repeat of p:spPr is dropped",
            input: edited(&plain, &[(SLIDE, &twice("p:spPr"))]),
            fixed: &[("repeated_xml_child", "drop_identical_copy", SLIDE)],
            left: &[],
        },
        Row {
            name: "an identical repeat of p:style is dropped",
            input: edited(&plain, &[(SLIDE, &inserted_twice("</p:spPr>", STYLE))]),
            fixed: &[("repeated_xml_child", "drop_identical_copy", SLIDE)],
            left: &[],
        },
        Row {
            name: "an identical repeat of a:avLst is dropped",
            input: edited(&plain, &[(SLIDE, &twice("a:avLst"))]),
            fixed: &[("repeated_xml_child", "drop_identical_copy", SLIDE)],
            left: &[],
        },
        Row {
            name: "an identical repeat of p:clrMapOvr is dropped",
            input: edited(&plain, &[(SLIDE, &twice("p:clrMapOvr"))]),
            fixed: &[("repeated_xml_child", "drop_identical_copy", SLIDE)],
            left: &[],
        },
        Row {
            name: "an identical repeat of the content p:txBody is left",
            input: edited(&plain, &[(SLIDE, &twice("p:txBody"))]),
            fixed: &[],
            left: &[("repeated_xml_child", "holds content")],
        },
        Row {
            name: "an identical repeat of the content p:transition is left",
            input: edited(
                &plain,
                &[(SLIDE, &inserted_twice("</p:clrMapOvr>", "<p:transition/>"))],
            ),
            fixed: &[],
            left: &[("repeated_xml_child", "holds content")],
        },
        Row {
            name: "a part oxoffice refuses for another cause stays reported",
            input: edited(
                &plain,
                &[
                    (SLIDE, &identical),
                    (NOTES, &|xml: &str| {
                        xml.replace("<p:notes ", "<p:bad ")
                            .replace("</p:notes>", "</p:bad>")
                    }),
                ],
            ),
            fixed: &[("repeated_xml_child", "drop_identical_copy", SLIDE)],
            left: &[("invalid_xml_child", "no rewrite of the closed list")],
        },
        Row {
            name: "two fills of one choice slot are not called misplaced",
            input: edited(
                &plain,
                &[(SLIDE, &|xml: &str| {
                    let geometry = xml.find("</a:prstGeom>").unwrap() + "</a:prstGeom>".len();
                    let fills = "<a:noFill/><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>";
                    let rest = &xml[geometry..];
                    // A fill the textbox already has goes, so the slot holds
                    // exactly the two.
                    let rest = rest.replacen("<a:noFill/>", "", 1);
                    format!("{}{fills}{rest}", &xml[..geometry])
                })],
            ),
            // p:spPr is not a frontier validate checks, so nothing names the
            // pair; were it one, the pair would not be called misplaced.
            fixed: &[],
            left: &[],
        },
        Row {
            name: "copies that differ are left",
            input: edited(&plain, &[(SLIDE, &differing)]),
            fixed: &[],
            left: &[("repeated_xml_child", "copies differ")],
        },
        Row {
            name: "the notes master list goes back before the slide list",
            input: edited(&plain, &[(PRESENTATION, &notes_list_after_slides)]),
            fixed: &[("misplaced_xml_child", "move_to_schema_place", PRESENTATION)],
            left: &[],
        },
        Row {
            name: "a notes master on the slide theme gets its own, then its list moves",
            input: notes_master_on_the_slide_theme(&edited(
                &plain,
                &[(PRESENTATION, &notes_list_after_slides)],
            )),
            fixed: &[
                ("shared_master_theme", "give_master_own_theme", NOTES_MASTER),
                ("misplaced_xml_child", "move_to_schema_place", PRESENTATION),
            ],
            left: &[],
        },
        Row {
            name: "a notes master on the slide theme gets its own in the schema's order",
            input: notes_master_on_the_slide_theme(&plain),
            fixed: &[("shared_master_theme", "give_master_own_theme", NOTES_MASTER)],
            left: &[],
        },
        Row {
            name: "a shared theme outside /ppt/theme/ is copied in its own folder",
            input: shared_theme_outside_the_theme_folder(&notes_master_on_the_slide_theme(&plain)),
            fixed: &[("shared_master_theme", "give_master_own_theme", NOTES_MASTER)],
            left: &[],
        },
        Row {
            name: "a root that writes a slot twice is not reordered",
            input: edited(
                &plain,
                &[(PRESENTATION, &|xml: &str| {
                    slide_size_twice(&notes_list_after_slides(xml))
                })],
            ),
            fixed: &[],
            left: &[
                ("misplaced_xml_child", "writes p:sldSz twice"),
                ("repeated_xml_child", "not a property element"),
            ],
        },
        Row {
            name: "two faults of the issue are fixed together",
            input: edited(
                &plain,
                &[
                    (SLIDE, &identical),
                    (PRESENTATION, &notes_list_after_slides),
                ],
            ),
            fixed: &[
                ("misplaced_xml_child", "move_to_schema_place", PRESENTATION),
                ("repeated_xml_child", "drop_identical_copy", SLIDE),
            ],
            left: &[],
        },
    ]
}

/// The text a reader sees: every slide's text and speaker notes, or `None`
/// for a deck oxoffice does not open.
fn texts(bytes: &[u8]) -> Option<Vec<(String, Option<String>)>> {
    let prs = Presentation::from_bytes(bytes).ok()?;
    Some(
        prs.slides()
            .map(|slide| (slide.text(), slide.notes_text()))
            .collect(),
    )
}

/// Every part of the package but `except`, with its bytes.
fn parts_but(bytes: &[u8], except: &[&str]) -> Vec<(String, Vec<u8>)> {
    let package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let mut parts: Vec<(String, Vec<u8>)> = package
        .parts
        .iter()
        .filter(|(name, _)| !except.contains(&name.as_str()))
        .map(|(name, data)| (name.clone(), data.to_vec()))
        .collect();
    parts.sort();
    parts
}

mod system {
    use super::*;
    use oxoffice_pptx::{Error, fix_presentation_file, validate_presentation_file};

    #[test]
    fn validate_fix_rewrites_the_closed_list_and_leaves_the_rest() {
        let dir = std::env::temp_dir().join(format!("oxoffice-pptx-fix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for row in rows() {
            let (input, output, again) = (
                dir.join("input.pptx"),
                dir.join("output.pptx"),
                dir.join("again.pptx"),
            );
            std::fs::write(&input, &row.input).unwrap();
            // The fix acts on what validate reports on the input, a deck the
            // model refuses included.
            let reported = validate_presentation_file(&input).unwrap();
            let report = fix_presentation_file(&input, &output).unwrap();
            assert_eq!(
                reported.len(),
                report.fixed.len() + report.left.len(),
                "{}: {reported:?}",
                row.name
            );
            let fixed: Vec<(&str, &str, &str)> = report
                .fixed
                .iter()
                .map(|issue| (issue.kind.as_str(), issue.rewrite, issue.part.as_str()))
                .collect();
            assert_eq!(fixed, row.fixed, "{}: fixed", row.name);
            assert_eq!(report.left.len(), row.left.len(), "{}: {report}", row.name);
            for (issue, (kind, reason)) in report.left.iter().zip(row.left) {
                assert_eq!(issue.kind, *kind, "{}: {issue}", row.name);
                assert!(issue.reason.contains(reason), "{}: {issue}", row.name);
            }

            // What is left is what validate reports on the output.
            let fixed_bytes = std::fs::read(&output).unwrap();
            // A part oxoffice still refuses is its refusal.
            let reported: Vec<String> = match validate_presentation_file(&output) {
                Ok(issues) => issues.iter().map(ToString::to_string).collect(),
                Err(error) => vec![format!(
                    "{} /: oxoffice cannot open the deck: {error}",
                    NOTES
                )],
            };
            let left: Vec<String> = report
                .left
                .iter()
                .map(|issue| issue.message.clone())
                .collect();
            assert_eq!(reported, left, "{}", row.name);

            // Every part a rewrite does not own keeps its bytes, the deck its
            // text, and nothing to fix gives a byte copy.
            let owned: Vec<&str> = report
                .fixed
                .iter()
                .map(|issue| issue.part.as_str())
                .collect();
            // A part the fix adds is the notes master's copy of a theme.
            let before = parts_but(&row.input, &owned);
            let (kept, added): (Vec<_>, Vec<_>) = parts_but(&fixed_bytes, &owned)
                .into_iter()
                .partition(|(name, _)| before.iter().any(|(old, _)| old == name));
            assert_eq!(kept, before, "{}", row.name);
            // It sits in the folder of the theme it copies, and its
            // relationships resolve to the parts the theme's resolve to.
            let package = OpcPackage::from_reader(Cursor::new(&fixed_bytes)).unwrap();
            let resolved = |part: &str| -> Vec<String> {
                package
                    .get_part_rels(part)
                    .map(|relationships| {
                        relationships
                            .items
                            .iter()
                            .map(|item| OpcPackage::resolve_rel_target(part, &item.target))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            for (name, data) in added {
                let (source, _) = before
                    .iter()
                    .find(|(old, old_data)| *old_data == data && old.contains("theme"))
                    .unwrap_or_else(|| panic!("{}: {name} copies no theme", row.name));
                let folder = |part: &str| part[..part.rfind('/').unwrap()].to_owned();
                assert_eq!(folder(&name), folder(source), "{}: {name}", row.name);
                assert_eq!(resolved(&name), resolved(source), "{}: {name}", row.name);
                for target in resolved(&name) {
                    assert!(
                        package.get_part(&target).is_some(),
                        "{}: {target}",
                        row.name
                    );
                }
            }
            // A deck oxoffice refused (a repeated a:endParaRPr) opens once fixed.
            match texts(&row.input) {
                Some(before) => assert_eq!(texts(&fixed_bytes), Some(before), "{}", row.name),
                None if !row.fixed.is_empty() && row.left.is_empty() => {
                    assert!(texts(&fixed_bytes).is_some(), "{}: opens", row.name);
                }
                None => {}
            }
            if row.fixed.is_empty() {
                assert!(fixed_bytes == row.input, "{}: a byte copy", row.name);
            }

            // The fix of its own output changes nothing, or fails as validate
            // does on a deck oxoffice refuses with nothing else to report.
            let second = match fix_presentation_file(&output, &again) {
                Ok(second) => second,
                Err(error) => {
                    let refused = validate_presentation_file(&output).unwrap_err();
                    assert_eq!(error.to_string(), refused.to_string(), "{}", row.name);
                    continue;
                }
            };
            assert!(second.fixed.is_empty(), "{}: {second}", row.name);
            assert_eq!(second.left, report.left, "{}", row.name);
            assert!(
                std::fs::read(&again).unwrap() == fixed_bytes,
                "{}",
                row.name
            );
        }

        // An edit of the slide list through the model keeps the fixed order,
        // and the notes master its own theme.
        let fixed = dir.join("output.pptx");
        let mut prs = Presentation::open(&fixed).unwrap();
        prs.add_slide(6).unwrap();
        let edited = dir.join("edited.pptx");
        prs.save(&edited).unwrap();
        assert!(validate_presentation_file(&edited).unwrap().is_empty());

        // The output never names the input.
        let input = dir.join("input.pptx");
        let error = fix_presentation_file(&input, dir.join(".").join("input.pptx")).unwrap_err();
        assert!(matches!(error, Error::FixOverwritesInput { .. }), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
