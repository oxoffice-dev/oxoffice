//! `refresh_autofit_owner` writes the font scale the text of one frame needs,
//! and touches no other frame.

use std::io::Cursor;

use oxoffice_opc::OpcPackage;
use oxoffice_opc::relationship::rel_types;
use oxoffice_pptx::{AutofitMode, Emu, Presentation, ShapeOwner, TextFont};

use crate::support::new_deck;

const LONG: &str = "This sentence is long enough to run well past the edges of a small text box \
    when it is set at the default size, so that the text must shrink to fit inside it. ";

/// A deck whose one slide holds, in order: a box too small for its text, a
/// second such box, a box with room to spare, and a box no scale can fit.
fn deck() -> Presentation {
    let mut prs = new_deck();
    let blank = (0..prs.layout_count())
        .find(|&index| prs.layout_name(index) == Some("Blank"))
        .expect("the default template has a Blank layout");
    prs.add_slide(blank).unwrap();
    let boxes = [
        (LONG.repeat(2), 3_000_000, 900_000),
        (LONG.repeat(2), 3_000_000, 900_000),
        ("Short".to_owned(), 3_000_000, 900_000),
        (LONG.repeat(4), 1_000_000, 300_000),
    ];
    let mut slide = prs.slide_mut(0).unwrap();
    for (text, width, height) in boxes {
        let mut shape = slide
            .add_textbox(Emu(500_000), Emu(500_000), Emu(width), Emu(height))
            .unwrap();
        shape.set_text(&text).unwrap();
        shape
            .text_frame()
            .unwrap()
            .set_autofit_mode(Some(AutofitMode::Normal));
    }
    prs
}

/// The `a:normAutofit` of each text box of the saved slide, in order.
fn autofits(prs: &Presentation) -> Vec<String> {
    let package = OpcPackage::from_reader(Cursor::new(prs.to_bytes().unwrap())).unwrap();
    let xml =
        String::from_utf8(package.get_part("/ppt/slides/slide1.xml").unwrap().to_vec()).unwrap();
    xml.split("<a:normAutofit")
        .skip(1)
        .map(|rest| rest[..rest.find("/>").unwrap()].trim().to_owned())
        .collect()
}

fn refresh(prs: &mut Presentation, index: usize) {
    prs.refresh_autofit_owner(ShapeOwner::Slide(0), &[index], None, &[])
        .unwrap();
}

#[test]
fn overflowing_text_gets_the_font_scale_it_needs() {
    let mut prs = deck();
    assert_eq!(autofits(&prs), ["", "", "", ""]);
    refresh(&mut prs, 0);
    let written = autofits(&prs);
    let scale: u32 = written[0]
        .split("fontScale=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("a fontScale on the first frame: {written:?}"))
        .parse()
        .unwrap();
    assert!((25_000..100_000).contains(&scale), "{written:?}");
}

#[test]
fn only_the_frame_asked_for_changes() {
    let mut prs = deck();
    refresh(&mut prs, 0);
    let written = autofits(&prs);
    assert_eq!(&written[1..], ["", "", ""], "{written:?}");
}

#[test]
fn text_that_already_fits_gets_no_reduction() {
    let mut prs = deck();
    refresh(&mut prs, 2);
    let written = autofits(&prs);
    assert!(
        !written[2].contains("fontScale=\"") || written[2].contains("fontScale=\"100000\""),
        "{written:?}"
    );
    assert!(
        !written[2].contains("lnSpcReduction") || written[2].contains("lnSpcReduction=\"0\""),
        "{written:?}"
    );
}

#[test]
fn text_no_scale_can_fit_gets_the_smallest_scale() {
    let mut prs = deck();
    refresh(&mut prs, 3);
    let written = autofits(&prs);
    assert!(written[3].contains("fontScale=\"25000\""), "{written:?}");
    assert!(
        written[3].contains("lnSpcReduction=\"20000\""),
        "{written:?}"
    );
}

#[test]
fn the_deck_wide_refresh_writes_the_smallest_scale_for_text_that_fits_at_none() {
    let mut prs = deck();
    let result = prs
        .refresh_autofit(&[])
        .expect("an overflowing frame does not raise");
    let written = autofits(&prs);
    assert!(written[3].contains("fontScale=\"25000\""), "{written:?}");
    let update = result
        .updates
        .iter()
        .find(|update| {
            update.location.owner_part == "/ppt/slides/slide1.xml"
                && update.location.child_path == [3]
        })
        .expect("the frame is reported");
    assert!(
        update.diagnostics.iter().any(|d| d
            .message
            .contains("does not fit even at the smallest scale")),
        "{:?}",
        update.diagnostics
    );
}

/// The text frame the first shape of `owner` holds, flagged for shrinking.
fn flag_first_shape(prs: &mut Presentation, owner: ShapeOwner) {
    prs.shape_mut_at(owner, &[0])
        .expect("the owner has a first shape")
        .text_frame()
        .expect("a text frame")
        .set_autofit_mode(Some(AutofitMode::Normal));
}

#[test]
fn a_layout_frame_no_slide_shows_keeps_its_flag_and_raises_nothing() {
    let mut prs = deck();
    // The Blank layout is the only one the slide uses: layout 0 is shown by none.
    flag_first_shape(&mut prs, ShapeOwner::Layout(0));
    let result = prs
        .refresh_autofit_owner(ShapeOwner::Layout(0), &[0], None, &[])
        .expect("nothing to measure is not an error");
    assert!(result.updates.is_empty() && !result.changed, "{result:?}");
}

#[test]
fn layout_and_master_frames_shown_by_a_slide_are_measured_on_it() {
    let mut prs = new_deck();
    let layout = (0..prs.layout_count())
        .find(|&index| prs.layout_name(index) == Some("Title and Content"))
        .unwrap();
    prs.add_slide(layout).unwrap();
    for owner in [ShapeOwner::Layout(layout), ShapeOwner::Master(0)] {
        flag_first_shape(&mut prs, owner);
        let result = prs
            .refresh_autofit_owner(owner, &[0], None, &[])
            .unwrap_or_else(|e| panic!("{owner:?}: {e}"));
        assert_eq!(result.updates.len(), 1, "{owner:?}");
        assert_eq!(result.updates[0].status, "updated", "{owner:?}");
        assert_eq!(result.updates[0].font_scale, Some(100_000), "{owner:?}");
    }
}

/// `deck()` with a second slide of two text boxes, stored, then `defect`
/// written into the stored package.
fn deck_with_a_defect(defect: fn(&mut OpcPackage)) -> Presentation {
    let mut prs = deck();
    let blank = (0..prs.layout_count())
        .find(|&index| prs.layout_name(index) == Some("Blank"))
        .unwrap();
    prs.add_slide(blank).unwrap();
    let mut slide = prs.slide_mut(1).unwrap();
    for top in [500_000, 2_000_000] {
        slide
            .add_textbox(Emu(500_000), Emu(top), Emu(3_000_000), Emu(900_000))
            .unwrap()
            .set_text("Text")
            .unwrap();
    }
    let mut package = OpcPackage::from_reader(Cursor::new(prs.to_bytes().unwrap())).unwrap();
    defect(&mut package);
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    Presentation::from_bytes(bytes.get_ref()).unwrap()
}

/// Rewrites the stored second slide with `rewrite`.
fn rewrite_second_slide(package: &mut OpcPackage, rewrite: impl Fn(&str) -> String) {
    let part = "/ppt/slides/slide2.xml";
    let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
    let rewritten = rewrite(&xml);
    assert_ne!(rewritten, xml, "the defect is written");
    package.set_part(part, rewritten.into_bytes());
}

/// The stored relationships of `part`.
fn relationships_of<'a>(
    package: &'a mut OpcPackage,
    part: &str,
) -> &'a mut Vec<oxoffice_opc::Relationship> {
    &mut package
        .get_part_rels_mut(part)
        .expect("the part has relationships")
        .items
}

/// What a deck-wide refresh says, and the defect that makes it say so.
type Defect = (&'static str, fn(&mut OpcPackage));

#[test]
fn one_frame_is_measured_without_reading_the_other_parts() {
    // Defects the deck-wide refresh refuses when it reads the rest of the
    // deck: two shapes of the second slide that share an ID, an autofit
    // choice in a foreign namespace there, a second slide that names no
    // layout, a notes master without its theme, and a part no slide uses
    // that is not well-formed XML.
    let defects: [Defect; 5] = [
        ("duplicate shape ID", |package| {
            rewrite_second_slide(package, |xml| {
                xml.replacen(r#"<p:cNvPr id="3""#, r#"<p:cNvPr id="2""#, 1)
            })
        }),
        ("foreign or unbound", |package| {
            rewrite_second_slide(package, |xml| {
                let foreign = r#"<x:spAutoFit xmlns:x="urn:example:foreign"/>"#;
                if xml.contains("<a:spAutoFit/>") {
                    return xml.replace("<a:spAutoFit/>", foreign);
                }
                let start = xml.find("<a:bodyPr").unwrap();
                let end = start + xml[start..].find('>').unwrap();
                if xml.as_bytes()[end - 1] == b'/' {
                    format!(
                        "{}>{foreign}</a:bodyPr>{}",
                        &xml[..end - 1],
                        &xml[end + 1..]
                    )
                } else {
                    format!("{}{foreign}{}", &xml[..=end], &xml[end + 1..])
                }
            })
        }),
        ("missing relationship", |package| {
            relationships_of(package, "/ppt/slides/slide2.xml")
                .retain(|relationship| relationship.rel_type != rel_types::SLIDE_LAYOUT);
        }),
        ("missing relationship", |package| {
            relationships_of(package, "/ppt/notesMasters/notesMaster1.xml")
                .retain(|relationship| relationship.rel_type != rel_types::THEME);
        }),
        ("autofit owner XML", |package| {
            let part = "/ppt/extra/broken.xml";
            package
                .content_types
                .add_override(part, "application/vnd.example.broken+xml");
            package.set_part(part, b"<a><b></a>".to_vec());
        }),
    ];
    for (refusal, defect) in defects {
        let mut prs = deck_with_a_defect(defect);
        let error = prs.clone().refresh_autofit(&[]).unwrap_err().to_string();
        assert!(error.contains(refusal), "{refusal}: {error}");
        // Read in memory: a debug build refuses to save a deck with some of
        // these defects once a slide changed.
        let result = prs
            .refresh_autofit_owner(ShapeOwner::Slide(0), &[0], None, &[])
            .unwrap_or_else(|error| panic!("{refusal}: {error}"));
        assert!(
            result.changed
                && result.updates[0]
                    .font_scale
                    .is_some_and(|scale| scale < 100_000),
            "{refusal}: {result:?}"
        );
    }
}

/// Sets the font of the first run of the first frame of `deck()`.
fn set_first_font(prs: &mut Presentation, font: &str) {
    let mut shape = prs.shape_mut_at(ShapeOwner::Slide(0), &[0]).unwrap();
    let mut frame = shape.text_frame().unwrap();
    let mut paragraph = frame.paragraph_mut(0).unwrap();
    paragraph
        .run_mut(0)
        .unwrap()
        .set_font(Some(TextFont::new(font).unwrap()));
}

#[test]
fn a_metric_clone_is_not_named_and_an_approximate_stand_in_is() {
    // The theme's Calibri, and fonts set on the run.
    for (font, named) in [
        (None, false),
        (Some("Arial"), false),
        (Some("Times New Roman"), false),
        (Some("Courier New"), false),
        (Some("Cambria"), false),
        (Some("Calibri Light"), true),
    ] {
        let mut prs = deck();
        if let Some(font) = font {
            set_first_font(&mut prs, font);
        }
        let result = prs
            .refresh_autofit_owner(ShapeOwner::Slide(0), &[0], None, &[])
            .unwrap();
        let stand_ins = result
            .diagnostics
            .iter()
            .filter(|d| d.message.contains("requested font"))
            .collect::<Vec<_>>();
        assert_eq!(!stand_ins.is_empty(), named, "{font:?}: {stand_ins:?}");
        if named {
            assert!(
                stand_ins[0]
                    .message
                    .contains("requested font \"Calibri Light\" measured with \"Carlito\""),
                "{stand_ins:?}"
            );
        }
    }
}

/// Adds a text box of `text`, flagged for shrinking, at the top left of the
/// first slide.
fn add_flagged_box(prs: &mut Presentation, text: &str, width: Emu, height: Emu) {
    let mut slide = prs.slide_mut(0).unwrap();
    let mut shape = slide.add_textbox(Emu(0), Emu(0), width, height).unwrap();
    shape.set_text(text).unwrap();
    shape
        .text_frame()
        .unwrap()
        .set_autofit_mode(Some(AutofitMode::Normal));
}

/// A slide whose one shape is a group of one flagged text box, stored with
/// a child extent of zero: the group maps its children nowhere.
fn deck_with_a_flat_group() -> Presentation {
    let mut prs = new_deck();
    let blank = (0..prs.layout_count())
        .find(|&index| prs.layout_name(index) == Some("Blank"))
        .unwrap();
    prs.add_slide(blank).unwrap();
    add_flagged_box(&mut prs, &LONG.repeat(2), Emu(3_000_000), Emu(900_000));
    prs.shapes_mut_at(ShapeOwner::Slide(0), &[])
        .unwrap()
        .group(&[0])
        .unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(prs.to_bytes().unwrap())).unwrap();
    let part = "/ppt/slides/slide1.xml";
    let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
    let start = xml.find("<a:chExt ").expect("the group has a child extent");
    let end = start + xml[start..].find("/>").unwrap() + 2;
    let flat = format!(
        "{}<a:chExt cx=\"0\" cy=\"0\"/>{}",
        &xml[..start],
        &xml[end..]
    );
    package.set_part(part, flat.into_bytes());
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    Presentation::from_bytes(bytes.get_ref()).unwrap()
}

#[test]
fn a_frame_the_engine_cannot_place_keeps_its_flag_alone_and_raises_nothing() {
    let mut prs = deck_with_a_flat_group();
    let result = prs
        .refresh_autofit_owner(ShapeOwner::Slide(0), &[0, 0], None, &[])
        .expect("a frame that cannot be measured is not an error");
    assert!(!result.changed, "{result:?}");
    assert_eq!(result.updates.len(), 1, "{result:?}");
    let update = &result.updates[0];
    assert_eq!(update.status, "unsupported", "{update:?}");
    assert_eq!(update.font_scale, None, "{update:?}");
    assert!(
        update.diagnostics.iter().any(|d| d.message
            == "noninvertible or sheared group transform: \
                the text was not measured, so only the flag is written"),
        "{:?}",
        update.diagnostics
    );
    let package = OpcPackage::from_reader(Cursor::new(prs.to_bytes().unwrap())).unwrap();
    let xml =
        String::from_utf8(package.get_part("/ppt/slides/slide1.xml").unwrap().to_vec()).unwrap();
    assert!(
        xml.contains("<a:normAutofit/>") && !xml.contains("fontScale"),
        "{xml}"
    );
}

#[test]
fn a_text_too_long_for_its_fonts_to_be_checked_is_measured_on_every_path() {
    let mut prs = new_deck();
    let blank = (0..prs.layout_count())
        .find(|&index| prs.layout_name(index) == Some("Blank"))
        .unwrap();
    prs.add_slide(blank).unwrap();
    // A hundred sentences, in a box tall enough for them at full size: the
    // first scale fits, so the test measures little.
    add_flagged_box(
        &mut prs,
        &LONG.repeat(100),
        Emu(9_144_000),
        Emu(200_000_000),
    );
    let too_long = |diagnostics: &[oxoffice_layout::Diagnostic]| {
        assert!(
            diagnostics
                .iter()
                .any(|d| d.message.contains("too long for its fonts to be checked")),
            "{diagnostics:?}"
        );
        assert!(
            diagnostics.iter().all(|d| !d.message.contains("bound")),
            "{diagnostics:?}"
        );
    };
    let report = prs.fit_report(&[]).expect("fit_report measures it");
    too_long(&report.diagnostics);
    let result = prs
        .clone()
        .refresh_autofit(&[])
        .expect("refresh_autofit measures it");
    too_long(&result.diagnostics);
    let result = prs
        .refresh_autofit_owner(ShapeOwner::Slide(0), &[0], None, &[])
        .expect("the one frame is measured");
    too_long(&result.diagnostics);
    assert_eq!(result.updates[0].status, "updated", "{result:?}");
    assert_eq!(result.updates[0].font_scale, Some(100_000), "{result:?}");
    assert!(
        autofits(&prs)[0].contains("fontScale=\""),
        "{:?}",
        autofits(&prs)
    );
}

#[test]
fn a_font_measured_with_a_stand_in_is_named_in_the_result() {
    let mut prs = deck();
    set_first_font(&mut prs, "NoSuchFace Pro 123");
    let result = prs
        .refresh_autofit_owner(ShapeOwner::Slide(0), &[0], None, &[])
        .unwrap();
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("requested font \"NoSuchFace Pro 123\"")),
        "{:?}",
        result.diagnostics
    );
}
