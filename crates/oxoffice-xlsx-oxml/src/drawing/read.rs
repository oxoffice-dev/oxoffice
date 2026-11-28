//! The drawing part of a sheet (`xl/drawings/drawingN.xml`, `xdr:wsDr`): the
//! anchors that place pictures, charts and shapes on the sheet, read as typed
//! values. Only what the render needs is modelled (the placement, the
//! relationship of a picture or chart, its crop, rotation and flips, and
//! whether it prints with the sheet); the part itself is never rewritten from
//! this model.

use oxoffice_core::OxmlError;

use crate::xml::{Element, Result};

/// English Metric Units in a point.
pub const EMU_PER_POINT: f64 = 12700.0;

/// A cell and an offset inside it, in EMU.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Marker {
    /// 0-based.
    pub column: u32,
    pub column_offset: f64,
    pub row: u32,
    pub row_offset: f64,
}

/// How an anchor places its object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// From a cell to a cell: the object stretches with them.
    TwoCell { from: Marker, to: Marker },
    /// From a cell, with its own size, in EMU.
    OneCell {
        from: Marker,
        width: f64,
        height: f64,
    },
    /// A position from the sheet's top-left and a size, in EMU.
    Absolute {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
}

/// What an anchor holds.
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectKind {
    /// `xdr:pic`: the relationship of its image.
    Picture { embed: String },
    /// `xdr:graphicFrame` over a chart: the relationship of the chart part.
    Chart { relationship: String },
    /// Anything else, by the element's local name (`sp`, `cxnSp`, `grpSp`,
    /// `graphicFrame` of a table or SmartArt, `contentPart`).
    Other(String),
}

/// One anchored object.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub placement: Placement,
    /// `editAs` of a two-cell anchor: `twoCell` (the default), `oneCell`,
    /// `absolute`.
    pub edit_as: String,
    pub kind: ObjectKind,
    /// The object's `cNvPr name`.
    pub name: String,
    /// `clientData fPrintsWithSheet`, true by default.
    pub prints: bool,
    /// `cNvPr hidden`: a hidden object is not printed.
    pub hidden: bool,
    /// The crop of a picture (`a:srcRect`), as fractions of the image, in
    /// the order left, top, right, bottom.
    pub crop: [f64; 4],
    /// The rotation of the object (`a:xfrm rot`), in degrees clockwise.
    pub rotation: f64,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
}

fn number(element: &Element, name: &str) -> f64 {
    element.tag.f64(name).unwrap_or(0.0)
}

fn marker(element: &Element) -> Marker {
    let value = |local: &str| {
        element
            .child(local)
            .and_then(|child| child.text().trim().parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    Marker {
        column: value("col").max(0.0) as u32,
        column_offset: value("colOff"),
        row: value("row").max(0.0) as u32,
        row_offset: value("rowOff"),
    }
}

/// The first descendant of `element` named `local`, depth first.
fn descendant<'a>(element: &'a Element, local: &str) -> Option<&'a Element> {
    for child in element.elements() {
        if child.tag.is(local) {
            return Some(child);
        }
        if let Some(found) = descendant(child, local) {
            return Some(found);
        }
    }
    None
}

fn object_of(anchor: &Element) -> Option<&Element> {
    anchor.elements().find(|child| {
        ["pic", "sp", "cxnSp", "grpSp", "graphicFrame", "contentPart"]
            .iter()
            .any(|local| child.tag.is(local))
    })
}

fn read_anchor(anchor: &Element) -> Option<Anchor> {
    let placement = if anchor.tag.is("twoCellAnchor") {
        Placement::TwoCell {
            from: marker(anchor.child("from")?),
            to: marker(anchor.child("to")?),
        }
    } else if anchor.tag.is("oneCellAnchor") {
        let extent = anchor.child("ext")?;
        Placement::OneCell {
            from: marker(anchor.child("from")?),
            width: number(extent, "cx"),
            height: number(extent, "cy"),
        }
    } else if anchor.tag.is("absoluteAnchor") {
        let (position, extent) = (anchor.child("pos")?, anchor.child("ext")?);
        Placement::Absolute {
            x: number(position, "x"),
            y: number(position, "y"),
            width: number(extent, "cx"),
            height: number(extent, "cy"),
        }
    } else {
        return None;
    };
    let object = object_of(anchor)?;
    let properties = descendant(object, "cNvPr");
    let name = properties
        .and_then(|properties| properties.tag.get("name"))
        .unwrap_or_default();
    let hidden = properties
        .and_then(|properties| properties.tag.bool("hidden"))
        .unwrap_or(false);
    let kind = if object.tag.is("pic") {
        let embed = descendant(object, "blip")
            .and_then(|blip| blip.tag.get_prefixed("embed"))
            .unwrap_or_default();
        ObjectKind::Picture { embed }
    } else if object.tag.is("graphicFrame") {
        match descendant(object, "chart").and_then(|chart| chart.tag.get_prefixed("id")) {
            Some(relationship) => ObjectKind::Chart { relationship },
            None => ObjectKind::Other("graphicFrame".to_owned()),
        }
    } else {
        ObjectKind::Other(object.tag.local_name())
    };
    let transform = descendant(object, "xfrm");
    let crop = descendant(object, "srcRect").map_or([0.0; 4], |rect| {
        ["l", "t", "r", "b"].map(|side| rect.tag.f64(side).unwrap_or(0.0) / 100_000.0)
    });
    let prints = anchor
        .child("clientData")
        .and_then(|data| data.tag.bool("fPrintsWithSheet"))
        .unwrap_or(true);
    Some(Anchor {
        placement,
        edit_as: anchor
            .tag
            .get("editAs")
            .unwrap_or_else(|| "twoCell".to_owned()),
        kind,
        name,
        prints,
        hidden,
        crop,
        rotation: transform
            .and_then(|xfrm| xfrm.tag.f64("rot"))
            .map_or(0.0, |rot| rot / 60_000.0),
        flip_horizontal: transform
            .and_then(|xfrm| xfrm.tag.bool("flipH"))
            .unwrap_or(false),
        flip_vertical: transform
            .and_then(|xfrm| xfrm.tag.bool("flipV"))
            .unwrap_or(false),
    })
}

/// The anchors of a drawing part, in the order of the part (the order they
/// are drawn in).
pub fn parse_drawing(xml: &[u8]) -> Result<Vec<Anchor>> {
    let root = Element::parse(xml)?;
    if !root.tag.is("wsDr") {
        return Err(OxmlError::UnexpectedElement(format!(
            "{} where wsDr was expected",
            root.tag.name()
        )));
    }
    Ok(root.elements().filter_map(read_anchor).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAWING: &str = r#"<?xml version="1.0"?>
<xdr:wsDr xmlns:xdr="urn:xdr" xmlns:a="urn:a" xmlns:r="urn:r" xmlns:c="urn:c">
<xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>1</xdr:col><xdr:colOff>12700</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
<xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>25400</xdr:rowOff></xdr:to>
<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Picture 1" hidden="1"/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/><a:srcRect l="10000" t="5000"/></xdr:blipFill>
<xdr:spPr><a:xfrm rot="1800000" flipH="1"><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></a:xfrm></xdr:spPr></xdr:pic><xdr:clientData fPrintsWithSheet="0"/></xdr:twoCellAnchor>
<xdr:oneCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="254000" cy="127000"/>
<xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="3" name="Chart 2"/></xdr:nvGraphicFramePr><a:graphic><a:graphicData><c:chart r:id="rId2"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:oneCellAnchor>
<xdr:absoluteAnchor><xdr:pos x="0" y="12700"/><xdr:ext cx="100" cy="200"/><xdr:sp><xdr:nvSpPr><xdr:cNvPr id="4" name="TextBox 3"/></xdr:nvSpPr></xdr:sp><xdr:clientData/></xdr:absoluteAnchor>
</xdr:wsDr>"#;

    #[test]
    fn anchors_read_as_placement_object_crop_rotation_and_printing() {
        let anchors = parse_drawing(DRAWING.as_bytes()).unwrap();
        assert_eq!(anchors.len(), 3);
        let picture = &anchors[0];
        assert_eq!(
            picture.placement,
            Placement::TwoCell {
                from: Marker {
                    column: 1,
                    column_offset: 12700.0,
                    row: 2,
                    row_offset: 0.0
                },
                to: Marker {
                    column: 3,
                    column_offset: 0.0,
                    row: 6,
                    row_offset: 25400.0
                }
            }
        );
        assert_eq!(picture.edit_as, "oneCell");
        assert_eq!(
            picture.kind,
            ObjectKind::Picture {
                embed: "rId1".into()
            }
        );
        assert_eq!(picture.crop, [0.1, 0.05, 0.0, 0.0]);
        assert_eq!(picture.rotation, 30.0);
        assert!(picture.flip_horizontal && !picture.flip_vertical && !picture.prints);
        assert!(picture.hidden && !anchors[1].hidden);
        assert_eq!(
            anchors[1].kind,
            ObjectKind::Chart {
                relationship: "rId2".into()
            }
        );
        assert!(anchors[1].prints);
        assert_eq!(anchors[2].kind, ObjectKind::Other("sp".into()));
        assert_eq!(
            anchors[2].placement,
            Placement::Absolute {
                x: 0.0,
                y: 12700.0,
                width: 100.0,
                height: 200.0
            }
        );
    }

    #[test]
    fn a_part_that_is_not_a_drawing_is_refused() {
        assert!(parse_drawing(b"<other/>").is_err());
    }
}
