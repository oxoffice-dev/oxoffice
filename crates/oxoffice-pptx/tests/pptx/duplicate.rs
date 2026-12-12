//! Duplicating one shape, on its slide and onto another: what the copy takes
//! with it, what it leaves, and that it looks like the original.

use std::collections::HashSet;
use std::io::Cursor;

use oxoffice_pptx::{
    ChartData, ChartKind, ConnectorEnd, ConnectorType, EmbeddedMediaInput, Emu, MediaKind,
    MediaPlaybackSettings, MediaPoster, MediaSourceInput, OpcPackage, Presentation, ShapeOwner,
};

use crate::support::{new_deck, reopen};

const IN: i64 = 914_400;
const STAY: (Emu, Emu) = (Emu(0), Emu(0));

fn blank_deck(slides: usize) -> Presentation {
    let mut prs = new_deck();
    for _ in 0..slides {
        prs.add_slide(6).unwrap();
    }
    prs
}

fn png() -> Vec<u8> {
    let mut pixmap = tiny_skia::Pixmap::new(2, 2).unwrap();
    pixmap.fill(tiny_skia::Color::from_rgba8(200, 20, 20, 255));
    pixmap.encode_png().unwrap()
}

fn package(prs: &Presentation) -> OpcPackage {
    OpcPackage::from_reader(Cursor::new(prs.to_bytes().expect("deck saves"))).unwrap()
}

fn slide_xml(prs: &Presentation, slide: usize) -> String {
    let package = package(prs);
    let part = format!("/ppt/slides/slide{}.xml", slide + 1);
    String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap()
}

/// The id, the name and the position of a shape.
type Placed = (u32, String, Option<(Emu, Emu)>);

/// Every direct shape of a slide.
fn shapes(prs: &Presentation, slide: usize) -> Vec<Placed> {
    let slide = prs.slide(slide).unwrap();
    slide
        .shapes()
        .map(|shape| {
            (
                shape.non_visual_id().unwrap(),
                shape.non_visual_name().unwrap_or_default().to_owned(),
                shape.position(),
            )
        })
        .collect()
}

/// Adds `markup` to the first slide of a blank deck, with `parts` the slide
/// relates to: `(relationship id, type, part, content type, content)`.
fn deck_with(markup: &str, parts: &[(&str, &str, &str, &str, &str)]) -> Presentation {
    let mut package = package(&blank_deck(2));
    let slide = "/ppt/slides/slide1.xml";
    let xml = String::from_utf8(package.get_part(slide).unwrap().to_vec()).unwrap();
    let xml = xml.replacen("</p:spTree>", &format!("{markup}</p:spTree>"), 1);
    package.set_part(slide, xml.into_bytes());
    for (id, kind, part, content_type, content) in parts {
        package.set_part(part, content.as_bytes().to_vec());
        package.content_types.add_override(part, content_type);
        package.get_part_rels_mut(slide).unwrap().add_with_id(
            id,
            kind,
            &part.replace("/ppt/", "../"),
        );
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Presentation::from_bytes(out.get_ref()).unwrap()
}

#[test]
fn a_copy_keeps_the_name_takes_its_own_id_and_sits_just_above_the_original() {
    let mut prs = blank_deck(2);
    for (k, name) in ["card", "above"].into_iter().enumerate() {
        let mut slide = prs.slide_mut(0).unwrap();
        let mut shape = slide
            .add_textbox(Emu(IN), Emu(IN), Emu(2 * IN), Emu(IN))
            .unwrap();
        shape.set_text(&format!("text {k}")).unwrap();
        shape.set_name(name).unwrap();
    }
    let place = Some((Emu(IN), Emu(IN)));
    let before = shapes(&prs, 0);

    assert_eq!(
        prs.duplicate_shape(0, 0, 0, (Emu(100), Emu(-200)), None)
            .unwrap(),
        1
    );
    assert_eq!(prs.duplicate_shape(0, 0, 0, STAY, Some(0)).unwrap(), 0);
    assert_eq!(prs.duplicate_shape(0, 1, 1, STAY, None).unwrap(), 0);

    let prs = reopen(&prs);
    let after = shapes(&prs, 0);
    let names: Vec<_> = after.iter().map(|(_, name, _)| name.as_str()).collect();
    assert_eq!(names, ["card", "card", "card", "above"]);
    let places: Vec<_> = after.iter().map(|shape| shape.2).collect();
    let moved = Some((Emu(IN + 100), Emu(IN - 200)));
    assert_eq!(places, [place, place, moved, place]);
    assert_eq!((&after[1], &after[3]), (&before[0], &before[1]));
    let ids: HashSet<_> = after.iter().map(|shape| shape.0).collect();
    assert_eq!(ids.len(), 4, "{after:?}");
    assert_eq!(shapes(&prs, 1)[0].1, "card");
    assert_eq!(prs.slide(1).unwrap().text(), "text 0");
    assert!(prs.validate().is_empty());
}

#[test]
fn connectors_follow_the_shapes_copied_with_them_and_leave_the_others() {
    let mut prs = blank_deck(2);
    let glue = |prs: &mut Presentation, path: &[usize], ids: [u32; 2]| {
        prs.connect_connector(0, path, ConnectorEnd::Begin, ids[0], 3)
            .unwrap();
        prs.connect_connector(0, path, ConnectorEnd::End, ids[1], 1)
            .unwrap();
    };
    {
        let mut slide = prs.slide_mut(0).unwrap();
        for left in [1, 4] {
            slide
                .add_shape("rect", Emu(left * IN), Emu(IN), Emu(IN), Emu(IN))
                .unwrap();
        }
        slide
            .add_connector(ConnectorType::Straight, Emu(0), Emu(0), Emu(IN), Emu(IN))
            .unwrap();
    }
    let ids = [shapes(&prs, 0)[0].0, shapes(&prs, 0)[1].0];
    glue(&mut prs, &[2], ids);

    prs.duplicate_shape(0, 2, 0, STAY, None).unwrap();
    prs.duplicate_shape(0, 2, 1, STAY, None).unwrap();
    assert_eq!(slide_xml(&prs, 0).matches("<a:stCxn").count(), 1);
    assert_eq!(slide_xml(&prs, 1).matches("Cxn id=").count(), 0);

    // The three shapes as one group: the copy is glued to its own members.
    prs.remove_shape(0, 3).unwrap();
    prs.shapes_mut(0, &[]).unwrap().group(&[0, 1, 2]).unwrap();
    prs.duplicate_shape(0, 0, 0, (Emu(IN), Emu(0)), None)
        .unwrap();
    let prs = reopen(&prs);
    let groups = [0, 1].map(|k| {
        let slide = prs.slide(0).unwrap();
        let group = slide.shape(k).unwrap();
        let members: Vec<_> = (0..3)
            .map(|m| group.child(m).unwrap())
            .map(|member| (member.non_visual_id().unwrap(), member.position()))
            .collect();
        (group.position().unwrap(), members)
    });
    assert_eq!(groups[1].0.0.0 - groups[0].0.0.0, IN);
    let member_places = |k: usize| groups[k].1.iter().map(|m| m.1).collect::<Vec<_>>();
    assert_eq!(
        member_places(0),
        member_places(1),
        "the group moves, not its members"
    );
    let xml = slide_xml(&prs, 0);
    for (_, members) in &groups {
        for (tag, id) in [("stCxn", members[0].0), ("endCxn", members[1].0)] {
            assert_eq!(
                xml.matches(&format!("<a:{tag} id=\"{id}\"")).count(),
                1,
                "{xml}"
            );
        }
    }
    assert!(prs.validate().is_empty());
}

#[test]
fn a_copied_chart_has_its_own_data_and_a_copied_picture_shares_its_image() {
    let data = |values: &[f64]| ChartData {
        categories: vec!["a".to_owned(), "b".to_owned()],
        series: vec![("s".to_owned(), values.to_vec())],
        ..ChartData::default()
    };
    let mut prs = blank_deck(2);
    let side = Emu(2 * IN);
    prs.add_chart(
        0,
        ChartKind::Bar,
        Emu(0),
        Emu(0),
        side,
        side,
        &data(&[1.0, 2.0]),
    )
    .unwrap();
    prs.add_picture(0, &png(), "a.png", Emu(0), Emu(0), None, None)
        .unwrap();
    for (shape, target) in [(1, 0), (1, 1), (0, 0), (0, 1)] {
        prs.duplicate_shape(0, shape, target, STAY, None).unwrap();
    }
    let mut prs = reopen(&prs);
    let charts = |prs: &Presentation| {
        let (own, other) = (shapes(prs, 0), shapes(prs, 1));
        [(0, own[0].0), (0, own[1].0), (1, other[1].0)]
            .map(|(slide, id)| prs.chart_data(slide, id).unwrap().1)
    };
    assert!(charts(&prs).iter().all(|chart| *chart == charts(&prs)[0]));
    let copy = shapes(&prs, 0)[1].0;
    prs.replace_chart_data(0, copy, &data(&[7.0, 8.0])).unwrap();
    let [original, edited, elsewhere] = charts(&prs);
    assert!(original == elsewhere && original != edited);

    let package = package(&prs);
    let count = |prefix: &str| {
        let parts = package.parts.keys();
        parts.filter(|part| part.starts_with(prefix)).count()
    };
    assert_eq!((count("/ppt/charts/chart"), count("/ppt/media/")), (3, 1));
    let slide = slide_xml(&prs, 0);
    let embeds: HashSet<_> = slide.split("r:embed=").skip(1).map(|s| &s[..6]).collect();
    assert_eq!(
        embeds.len(),
        1,
        "one relationship for both pictures: {slide}"
    );
    assert!(prs.validate().is_empty());
}

#[test]
fn a_copied_video_plays_like_the_original() {
    let settings = MediaPlaybackSettings {
        volume: 40_000,
        looped: true,
        ..MediaPlaybackSettings::default()
    };
    let mut prs = blank_deck(2);
    prs.add_media(
        0,
        MediaKind::Video,
        MediaSourceInput::Embedded(EmbeddedMediaInput {
            bytes: b"\0\0\0\x18ftypisom\0\0\0\0isomiso2 a short clip",
            filename: "clip.mp4",
            content_type: "video/mp4",
        }),
        MediaPoster {
            bytes: &png(),
            filename: "poster.png",
        },
        Emu(0),
        Emu(0),
        Emu(IN),
        Emu(IN),
        settings,
    )
    .unwrap();
    prs.duplicate_shape(0, 0, 0, STAY, None).unwrap();
    prs.duplicate_shape(0, 0, 1, STAY, None).unwrap();
    let mut prs = reopen(&prs);
    let (own, other) = (prs.media(0).unwrap(), prs.media(1).unwrap());
    assert_eq!((own.len(), other.len()), (2, 1));
    for media in own.iter().chain(&other) {
        assert_eq!(media.settings, settings, "{media:?}");
        assert!(media.diagnostics.is_empty(), "{media:?}");
    }
    // The file is shared: the copy keeps it when the original goes.
    prs.remove_shape(0, 0).unwrap();
    assert!(prs.extract_media(0, own[1].shape_id).unwrap().is_some());
    assert!(reopen(&prs).validate().is_empty());
}

#[test]
fn effects_stay_with_the_original() {
    let timing = r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"/></p:par></p:tnLst><p:bldLst><p:bldP spid="7" grpId="0"/></p:bldLst></p:timing>"#;
    let markup = r#"<p:sp><p:nvSpPr><p:cNvPr id="7" name="a"><a:extLst><a:ext uri="{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}"><a16:creationId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" id="{5F8906FB-610E-1408-8F4B-464C3A17D517}"/></a:ext></a:extLst></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="9" cy="9"/></a:xfrm></p:spPr></p:sp>"#;
    let deck = deck_with(markup, &[]);
    let xml = deck.slide_xml(0).unwrap();
    let mut prs = deck.clone();
    let xml = String::from_utf8(xml).unwrap();
    prs.replace_slide_xml(
        0,
        &xml.replacen("</p:sld>", &format!("{timing}</p:sld>"), 1),
    )
    .unwrap();
    prs.duplicate_shape(0, 0, 0, STAY, None).unwrap();
    prs.duplicate_shape(0, 0, 0, STAY, None).unwrap();
    let xml = slide_xml(&prs, 0);
    assert_eq!(xml.matches("spid=").count(), 1, "{xml}");
    // Every shape has a creation id of its own.
    let ids: HashSet<_> = xml
        .split("a16:creationId")
        .skip(1)
        .map(|s| s.split("id=\"").nth(1).unwrap()[..38].to_owned())
        .collect();
    assert_eq!(ids.len(), 3, "{xml}");
    assert!(
        ids.iter()
            .all(|id| id.starts_with('{') && id.ends_with('}'))
    );
}

#[test]
fn a_copied_diagram_and_object_have_parts_of_their_own() {
    const DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const CONTENT: &str = "application/vnd.openxmlformats-officedocument.drawingml";
    let data = format!(
        r#"<dgm:dataModel xmlns:dgm="{DGM}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst/><dgm:cxnLst/><dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" relId="rId24" minVer="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:ext></dgm:extLst></dgm:dataModel>"#
    );
    let simple = |name: &str| format!(r#"<dgm:{name} xmlns:dgm="{DGM}"/>"#);
    let (layout, style, colors) = (simple("layoutDef"), simple("styleDef"), simple("colorsDef"));
    let drawing =
        r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram"/>"#;
    let frame = |id: u32, uri: &str, inner: &str| {
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="f"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="9" cy="9"/></p:xfrm><a:graphic><a:graphicData uri="{uri}">{inner}</a:graphicData></a:graphic></p:graphicFrame>"#
        )
    };
    let markup = frame(
        20,
        DGM,
        &format!(
            r#"<dgm:relIds xmlns:dgm="{DGM}" r:dm="rId20" r:lo="rId21" r:qs="rId22" r:cs="rId23"/>"#
        ),
    ) + &frame(
        21,
        "http://schemas.openxmlformats.org/presentationml/2006/ole",
        r#"<p:oleObj spid="_x0000_s1026" name="o" r:id="rId30" imgW="9" imgH="9" progId="Package"><p:embed/></p:oleObj>"#,
    );
    let kind = |name: &str| format!("{OFFICE}/{name}");
    let content = |name: &str| format!("{CONTENT}.{name}+xml");
    let mut prs = deck_with(
        &markup,
        &[
            (
                "rId20",
                &kind("diagramData"),
                "/ppt/diagrams/data1.xml",
                &content("diagramData"),
                &data,
            ),
            (
                "rId21",
                &kind("diagramLayout"),
                "/ppt/diagrams/layout1.xml",
                &content("diagramLayout"),
                &layout,
            ),
            (
                "rId22",
                &kind("diagramQuickStyle"),
                "/ppt/diagrams/quickStyle1.xml",
                &content("diagramStyle"),
                &style,
            ),
            (
                "rId23",
                &kind("diagramColors"),
                "/ppt/diagrams/colors1.xml",
                &content("diagramColors"),
                &colors,
            ),
            (
                "rId24",
                "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing",
                "/ppt/diagrams/drawing1.xml",
                "application/vnd.ms-office.drawingml.diagramDrawing+xml",
                drawing,
            ),
            (
                "rId30",
                &kind("oleObject"),
                "/ppt/embeddings/oleObject1.bin",
                "application/vnd.openxmlformats-officedocument.oleObject",
                "payload",
            ),
        ],
    );
    for target in [0, 1] {
        for shape in [0, 1] {
            let top = shapes(&prs, 0).len();
            let shape = if shape == 0 { 0 } else { top - 1 };
            prs.duplicate_shape(0, shape, target, STAY, None).unwrap();
        }
    }
    let package = package(&prs);
    for prefix in [
        "/ppt/diagrams/data",
        "/ppt/diagrams/drawing",
        "/ppt/embeddings/",
    ] {
        let parts = package.parts.keys();
        assert_eq!(
            parts.filter(|part| part.starts_with(prefix)).count(),
            3,
            "{prefix}"
        );
    }
    // Each copied diagram names its own drawing, of its own slide.
    let mut drawings = HashSet::new();
    for slide in ["/ppt/slides/slide1.xml", "/ppt/slides/slide2.xml"] {
        let relationships = package.get_part_rels(slide).unwrap();
        for data in relationships
            .items
            .iter()
            .filter(|r| r.rel_type.ends_with("diagramData"))
        {
            let part = OpcPackage::resolve_rel_target(slide, &data.target);
            let xml = String::from_utf8_lossy(package.get_part(&part).unwrap()).into_owned();
            let id = xml
                .split("relId=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap();
            let drawing = relationships
                .get_by_id(id)
                .expect("the drawing relationship");
            assert!(drawing.rel_type.ends_with("diagramDrawing"), "{drawing:?}");
            drawings.insert(drawing.target.clone());
        }
    }
    assert_eq!(drawings.len(), 3);
    assert_eq!(slide_xml(&prs, 0).matches("spid=").count(), 1);
    assert_eq!(slide_xml(&prs, 1).matches("spid=").count(), 0);
}

#[test]
fn both_branches_of_alternate_content_and_nested_groups_are_copied_whole() {
    let sp = |p: &str, id: u32| {
        format!(
            r#"<{p}:sp><{p}:nvSpPr><{p}:cNvPr id="{id}" name="s"/><{p}:cNvSpPr/><{p}:nvPr/></{p}:nvSpPr><{p}:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="9" cy="9"/></a:xfrm></{p}:spPr></{p}:sp>"#
        )
    };
    let group = |id: u32, members: &str| {
        format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{id}" name="g"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="9" cy="9"/><a:chOff x="10" y="20"/><a:chExt cx="9" cy="9"/></a:xfrm></p:grpSpPr>{members}</p:grpSp>"#
        )
    };
    let alternate = format!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" xmlns:q="http://schemas.openxmlformats.org/presentationml/2006/main" Requires="p14">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#,
        sp("q", 40),
        sp("p", 40)
    );
    let nested = group(50, &group(51, &sp("p", 52)));
    for (markup, copies, moved) in [(alternate, 2, 2), (nested, 3, 1)] {
        let mut prs = deck_with(&markup, &[]);
        prs.duplicate_shape(0, 0, 1, (Emu(1), Emu(2)), None)
            .unwrap();
        let xml = slide_xml(&prs, 1);
        assert_eq!(xml.matches(r#"<a:off x="11" y="22"/>"#).count(), moved);
        assert_eq!(
            xml.matches(r#"<a:off x="10" y="20"/>"#).count(),
            copies - moved
        );
        assert!(
            !["40", "50", "51", "52"]
                .iter()
                .any(|id| xml.contains(&format!(r#"id="{id}""#)))
        );
        assert!(reopen(&prs).validate().is_empty());
    }
}

#[test]
fn what_cannot_be_duplicated_is_refused_and_changes_nothing() {
    let mut prs = blank_deck(1);
    prs.slide_mut(0)
        .unwrap()
        .add_shape("rect", Emu(i64::from(i32::MAX)), Emu(0), Emu(1), Emu(1))
        .unwrap();
    let before = prs.to_bytes().unwrap();
    let layout = ShapeOwner::Layout(0);
    let slide = ShapeOwner::Slide(0);
    assert!(
        prs.duplicate_shape(0, 1, 0, STAY, None).is_err(),
        "no such shape"
    );
    assert!(
        prs.duplicate_shape(0, 0, 1, STAY, None).is_err(),
        "no such slide"
    );
    assert!(
        prs.duplicate_shape(0, 0, 0, STAY, Some(2)).is_err(),
        "no such place"
    );
    assert!(
        prs.duplicate_shape(0, 0, 0, (Emu(i64::MAX), Emu(0)), None)
            .is_err()
    );
    let refused = prs.duplicate_shape_at(layout, 0, slide, STAY, None);
    assert!(refused.unwrap_err().to_string().contains("placeholder"));
    assert_eq!(prs.to_bytes().unwrap(), before);

    // A placeholder its layout does not know, with no position of its own.
    let orphan = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="o"/><p:cNvSpPr/><p:nvPr><p:ph type="pic" idx="77"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>"#;
    let refused = deck_with(orphan, &[]).duplicate_shape(0, 0, 1, STAY, None);
    assert!(refused.unwrap_err().to_string().contains("no position"));

    // An ordinary shape goes to a layout as to a slide.
    let count = prs.part_shapes(layout).unwrap().len();
    let index = prs
        .duplicate_shape_at(slide, 0, layout, STAY, None)
        .unwrap();
    assert_eq!(index, count);
    assert_eq!(reopen(&prs).part_shapes(layout).unwrap().len(), count + 1);
}

/// The slides of two decks, one from PowerPoint and one from LibreOffice, with
/// every shape replaced by its copy: placeholders, pictures, charts and
/// alternate content must look the same.
#[cfg(feature = "render")]
#[test]
fn a_copy_that_takes_the_place_of_its_original_looks_the_same() {
    use crate::support::corpus_deck;

    let mut placeholders = 0;
    for name in ["powerpoint/deck.pptx", "libreoffice/deck.pptx"] {
        let deck = corpus_deck(name);
        for slide in 0..deck.len() {
            let mut copy = deck.clone();
            for shape in 0..deck.slide(slide).unwrap().shapes().len() {
                let placeholder = |prs: &Presentation| {
                    let slide = prs.slide(slide).unwrap();
                    slide.shape(shape).unwrap().placeholder_type().is_some()
                };
                placeholders += usize::from(placeholder(&copy));
                copy.duplicate_shape(slide, shape, slide, STAY, None)
                    .unwrap();
                copy.remove_shape(slide, shape).unwrap();
                assert!(!placeholder(&copy));
            }
            let before = deck.slide_png_deterministic(slide, 72.0).unwrap().unwrap();
            let after = reopen(&copy).slide_png_deterministic(slide, 72.0).unwrap();
            assert!(after == Some(before), "{name}: slide {slide}");
        }
    }
    assert!(placeholders > 5, "{placeholders} placeholders compared");
}

#[test]
fn the_slides_an_edit_left_alone_are_found_where_they_went() {
    let mut prs = blank_deck(3);
    let earlier = prs.clone();
    prs.slide_mut(1).unwrap().set_hidden(true);
    assert_eq!(
        prs.unchanged_slides_since(&earlier),
        [Some(0), None, Some(2)]
    );
    // A move writes the presentation part, and with it the slide an edit
    // left unwritten: that one is read again.
    let earlier = prs.clone();
    prs.move_slide(2, 0).unwrap();
    assert_eq!(
        prs.unchanged_slides_since(&earlier),
        [Some(2), Some(0), None]
    );
    let earlier = prs.clone();
    prs.move_slide(0, 2).unwrap();
    assert_eq!(
        prs.unchanged_slides_since(&earlier),
        [Some(1), Some(2), Some(0)]
    );
}
