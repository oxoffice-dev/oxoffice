//! `refresh_autofit_owner` writes the font scale the text of one frame needs,
//! and touches no other frame.

use std::io::Cursor;

use oxoffice_opc::OpcPackage;
use oxoffice_pptx::{AutofitMode, Emu, Presentation, ShapeOwner};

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
        (LONG.repeat(60), 1_000_000, 300_000),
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
