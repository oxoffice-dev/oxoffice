//! What Google Slides drops or shows differently, as checked there (the
//! corpus README, "Opened in Google Slides"), reported per slide and shape.

use std::io::Cursor;

use oxoffice_opc::OpcPackage;
use oxoffice_pptx::{Comment, CommentAuthor, CompatibilityKind, CompatibilityTarget, Presentation};

use crate::support::{corpus_deck, reopen};

const A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

fn equation(id: u32) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Equation {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a14:m xmlns:a14="{A14}"><m:oMathPara xmlns:m="{M}"><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath></m:oMathPara></a14:m></a:p></p:txBody></p:sp>"#
    )
}

fn shape(id: u32, effects: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:effectLst>{effects}</a:effectLst></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"><a:effectLst><a:glow rad="1"><a:srgbClr val="FF0000"/></a:glow></a:effectLst></a:rPr><a:t>run glow is not checked</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

/// The corpus deck with, on slide 1, an equation with a fallback picture, one
/// without and a bare one; on slide 3, shapes with soft edges, a glow, and a
/// reflection and a shadow (Google Slides shows both); on slide 4, an
/// artistic effect on the picture; on a layout, a glow; and modern comments
/// on slide 2.
fn deck_with_every_item() -> Presentation {
    let prs = corpus_deck("powerpoint/deck.pptx");
    let mut package = OpcPackage::from_reader(Cursor::new(prs.to_bytes().unwrap())).unwrap();
    let edit = |package: &mut OpcPackage, part: &str, from: &str, to: &str| {
        let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
        assert!(xml.contains(from), "{part} holds {from}");
        package.set_part(part, xml.replacen(from, to, 1).into_bytes());
    };
    let alternate = |id: u32, fallback: bool| {
        format!(
            r#"<mc:AlternateContent xmlns:mc="{MC}"><mc:Choice xmlns:a14="{A14}" Requires="a14">{}</mc:Choice>{}</mc:AlternateContent>"#,
            equation(id),
            if fallback {
                format!(
                    r#"<mc:Fallback><p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Equation {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp></mc:Fallback>"#
                )
            } else {
                String::new()
            }
        )
    };
    edit(
        &mut package,
        "/ppt/slides/slide1.xml",
        "</p:spTree>",
        &format!(
            "{}{}{}</p:spTree>",
            alternate(40, true),
            alternate(41, false),
            equation(42)
        ),
    );
    edit(
        &mut package,
        "/ppt/slides/slide3.xml",
        "</p:spTree>",
        &format!(
            "{}{}{}</p:spTree>",
            shape(50, r#"<a:softEdge rad="508000"/>"#),
            shape(
                51,
                r#"<a:glow rad="406400"><a:srgbClr val="FF0000"/></a:glow>"#
            ),
            shape(
                52,
                r#"<a:outerShdw blurRad="1" dist="1" dir="0"><a:srgbClr val="0000FF"/></a:outerShdw><a:reflection blurRad="6350" stA="50000" endA="300" endPos="55000" dir="5400000" sy="-100000" algn="bl"/>"#
            ),
        ),
    );
    edit(
        &mut package,
        "/ppt/slides/slide4.xml",
        r#"<a:blip r:embed="rId2"/>"#,
        &format!(
            r#"<a:blip r:embed="rId2"><a:extLst><a:ext uri="{{BEBA8EAE-BF5A-486C-A8C5-ECC9F3942E4B}}"><a14:imgProps xmlns:a14="{A14}"><a14:imgLayer r:embed="rId2"><a14:imgEffect><a14:artisticPencilSketch/></a14:imgEffect></a14:imgLayer></a14:imgProps></a:ext></a:extLst></a:blip>"#
        ),
    );
    edit(
        &mut package,
        "/ppt/slideLayouts/slideLayout7.xml",
        "</p:spTree>",
        &format!(
            "{}</p:spTree>",
            shape(
                60,
                r#"<a:glow rad="406400"><a:srgbClr val="FF0000"/></a:glow>"#
            )
        ),
    );
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut prs = Presentation::from_bytes(&out.into_inner()).unwrap();
    const ADA: &str = "{11111111-1111-1111-1111-111111111111}";
    prs.add_comment_author(
        CommentAuthor::new(ADA, "Ada Lovelace", Some("AL"), "ada", "None").unwrap(),
    )
    .unwrap();
    for n in 1..=2 {
        let id = format!("{{00000000-0000-4000-8000-{n:012}}}");
        prs.add_comment(
            1,
            Comment::new(id, ADA, "2026-11-16T09:30:00Z", "Remark").unwrap(),
        )
        .unwrap();
    }
    prs
}

#[test]
fn the_google_slides_report_lists_what_it_drops_where_it_is() {
    let prs = reopen(&deck_with_every_item());
    let items = prs
        .compatibility_report(CompatibilityTarget::GoogleSlides)
        .unwrap();
    let found = items
        .iter()
        .map(|item| {
            (
                item.slide,
                item.part.as_str(),
                item.shape_id,
                item.kind,
                item.count,
            )
        })
        .collect::<Vec<_>>();
    use CompatibilityKind::*;
    assert_eq!(
        found,
        [
            (
                Some(0),
                "/ppt/slides/slide1.xml",
                Some(40),
                EquationAsPicture,
                1
            ),
            (
                Some(0),
                "/ppt/slides/slide1.xml",
                Some(41),
                EquationDropped,
                1
            ),
            (
                Some(0),
                "/ppt/slides/slide1.xml",
                Some(42),
                EquationDropped,
                1
            ),
            (Some(1), "/ppt/slides/slide2.xml", None, ModernComments, 2),
            (Some(2), "/ppt/slides/slide3.xml", Some(50), SoftEdges, 1),
            (Some(2), "/ppt/slides/slide3.xml", Some(51), Glow, 1),
            (
                Some(3),
                "/ppt/slides/slide4.xml",
                Some(3),
                ArtisticEffect,
                1
            ),
            (
                None,
                "/ppt/slideLayouts/slideLayout7.xml",
                Some(60),
                Glow,
                1
            ),
        ]
    );
    assert_eq!(items[0].shape_name.as_deref(), Some("Equation 40"));
    assert_eq!(
        items[4].to_string(),
        "slide 3, shape 50 \"Shape 50\": soft edges are dropped \
         (hint: use a picture with the effect drawn in, or remove the effect)"
    );
    assert_eq!(
        items[3].message(),
        "2 modern comments and replies are not shown"
    );

    // Once converted, the comments are no longer reported.
    let mut converted = prs.clone();
    converted.convert_comments_to_classic().unwrap();
    assert!(
        converted
            .compatibility_report(CompatibilityTarget::GoogleSlides)
            .unwrap()
            .iter()
            .all(|item| item.kind != ModernComments)
    );
}

#[test]
fn a_deck_google_slides_shows_as_is_has_an_empty_report() {
    let prs = corpus_deck("powerpoint/deck.pptx");
    assert!(
        prs.compatibility_report(CompatibilityTarget::GoogleSlides)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        CompatibilityTarget::from_name("google-slides"),
        Some(CompatibilityTarget::GoogleSlides)
    );
    assert_eq!(CompatibilityTarget::from_name("keynote"), None);
}

#[test]
fn the_report_reads_edits_not_yet_saved() {
    let mut prs = reopen(&deck_with_every_item());
    let glow = prs
        .slide(2)
        .unwrap()
        .shapes()
        .position(|shape| shape.non_visual_id() == Some(51))
        .expect("the glowing shape is on slide 3");

    prs.remove_shape(2, glow).unwrap();

    let items = prs
        .compatibility_report(CompatibilityTarget::GoogleSlides)
        .unwrap();
    assert!(
        items.iter().all(|item| item.shape_id != Some(51)),
        "{items:?}"
    );
}

#[test]
fn an_empty_fallback_and_picture_corrections_are_told_apart() {
    let prs = corpus_deck("powerpoint/deck.pptx");
    let mut package = OpcPackage::from_reader(Cursor::new(prs.to_bytes().unwrap())).unwrap();
    let slide =
        String::from_utf8(package.get_part("/ppt/slides/slide1.xml").unwrap().to_vec()).unwrap();
    let empty_fallback = format!(
        r#"<mc:AlternateContent xmlns:mc="{MC}"><mc:Choice xmlns:a14="{A14}" Requires="a14">{}</mc:Choice><mc:Fallback/></mc:AlternateContent>"#,
        equation(70)
    );
    package.set_part(
        "/ppt/slides/slide1.xml",
        slide
            .replacen("</p:spTree>", &format!("{empty_fallback}</p:spTree>"), 1)
            .into_bytes(),
    );
    let picture =
        String::from_utf8(package.get_part("/ppt/slides/slide4.xml").unwrap().to_vec()).unwrap();
    // Corrections > Sharpen, which PowerPoint writes as an imgEffect too.
    package.set_part(
        "/ppt/slides/slide4.xml",
        picture
            .replacen(
                r#"<a:blip r:embed="rId2"/>"#,
                &format!(
                    r#"<a:blip r:embed="rId2"><a:extLst><a:ext uri="{{BEBA8EAE-BF5A-486C-A8C5-ECC9F3942E4B}}"><a14:imgProps xmlns:a14="{A14}"><a14:imgLayer r:embed="rId2"><a14:imgEffect><a14:sharpenSoften amount="25000"/></a14:imgEffect></a14:imgLayer></a14:imgProps></a:ext></a:extLst></a:blip>"#
                ),
                1,
            )
            .into_bytes(),
    );
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let prs = Presentation::from_bytes(&out.into_inner()).unwrap();

    let items = prs
        .compatibility_report(CompatibilityTarget::GoogleSlides)
        .unwrap();

    let found = items
        .iter()
        .map(|item| (item.shape_id, item.kind))
        .collect::<Vec<_>>();
    assert_eq!(found, [(Some(70), CompatibilityKind::EquationDropped)]);
}
