//! The anchors of a drawing part (`xl/drawings/drawingN.xml`): where each
//! shape, picture and chart sits on the grid, shifted when rows or columns
//! are inserted or deleted (piece 5 of #724).
//!
//! The rules (proposed from the spec, oracle Q35): a `twoCellAnchor` whose
//! `editAs` is `twoCell` (the default) stretches and shrinks with the
//! cells it covers; `oneCell` and `oneCellAnchor` move and keep their
//! size (Excel keeps them even when all their cells are deleted);
//! `absolute` and `absoluteAnchor` stay where they are. A shape that
//! stretches, all of whose cells are deleted, is removed, and so are the
//! relationships it names, which the caller drops.

use oxoffice_core::OxmlError;

use crate::xml::{Element, Node};

/// What happens to a row or a column of the grid: the questions the anchors
/// ask, answered by the caller (the geometry lives in the formula crate).
pub struct Geometry<'a> {
    /// The anchors' rows, `false` for their columns.
    pub rows: bool,
    /// Where the row or column `x` is after the change, `None` when deleted.
    pub point: &'a dyn Fn(u32) -> Option<u32>,
    /// Whether every row or column of `first..=last` is deleted.
    pub covered: &'a dyn Fn(u32, u32) -> bool,
    /// The row or column the first one after a deletion takes.
    pub after_deletion: u32,
    /// How many rows or columns the sheet has.
    pub limit: u32,
}

/// What a pass over a drawing found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Anchored {
    /// The drawing as it is now, `None` when nothing moved.
    pub xml: Option<Vec<u8>>,
    /// The relationship ids the removed shapes named (`r:embed`, `r:id`...).
    pub removed: Vec<String>,
}

const KINDS: [&str; 3] = ["twoCellAnchor", "oneCellAnchor", "absoluteAnchor"];
const RELATIONSHIP_ATTRIBUTES: [&str; 6] = ["embed", "id", "link", "pict", "dm", "lo"];

/// The drawing `xml` after the change `geometry` says.
pub fn shift_anchors(xml: &[u8], geometry: &Geometry<'_>) -> Result<Anchored, OxmlError> {
    let head_end = root_start(xml);
    let mut root = Element::parse(xml)?;
    let mut found = Anchored::default();
    let mut changed = false;
    shift_children(&mut root, geometry, &mut found, &mut changed);
    if changed {
        let mut out = xml[..head_end].to_vec();
        root.write(&mut out);
        found.xml = Some(out);
    }
    Ok(found)
}

/// Where the root element starts: after the declaration and white space.
fn root_start(xml: &[u8]) -> usize {
    let mut at = 0;
    loop {
        while xml.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        if xml[at..].starts_with(b"<?") || xml[at..].starts_with(b"<!--") {
            let close: &[u8] = if xml[at..].starts_with(b"<?") {
                b"?>"
            } else {
                b"-->"
            };
            match xml[at..].windows(close.len()).position(|w| w == close) {
                Some(end) => at += end + close.len(),
                None => return at,
            }
        } else {
            return at;
        }
    }
}

fn shift_children(
    parent: &mut Element,
    geometry: &Geometry<'_>,
    found: &mut Anchored,
    changed: &mut bool,
) {
    let mut kept = Vec::with_capacity(parent.children.len());
    for node in std::mem::take(&mut parent.children) {
        let Node::Element(mut element) = node else {
            kept.push(node);
            continue;
        };
        if KINDS.iter().any(|kind| element.tag.is(kind)) {
            match shift_anchor(&mut element, geometry) {
                Some(true) => *changed = true,
                Some(false) => {}
                None => {
                    collect_relationships(&element, &mut found.removed);
                    *changed = true;
                    continue;
                }
            }
        } else {
            // `mc:AlternateContent` and its `Choice` and `Fallback` hold anchors.
            shift_children(&mut element, geometry, found, changed);
        }
        kept.push(Node::Element(element));
    }
    parent.children = kept;
}

fn collect_relationships(element: &Element, ids: &mut Vec<String>) {
    for name in RELATIONSHIP_ATTRIBUTES {
        if let Some(id) = element.tag.get_prefixed(name)
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    for child in element.elements() {
        collect_relationships(child, ids);
    }
}

/// The row (or column) of an anchor's `from` or `to` and its offset.
fn position_of(corner: &Element, rows: bool) -> Option<(u32, u32)> {
    let (name, offset) = if rows {
        ("row", "rowOff")
    } else {
        ("col", "colOff")
    };
    let number = |local: &str| -> Option<u32> { corner.child(local)?.text().trim().parse().ok() };
    Some((number(name)?, number(offset).unwrap_or(0)))
}

fn set_position(corner: &mut Element, rows: bool, index: u32, offset: u32) {
    let (name, offset_name) = if rows {
        ("row", "rowOff")
    } else {
        ("col", "colOff")
    };
    for node in &mut corner.children {
        if let Node::Element(child) = node {
            if child.tag.is(name) {
                child.children = vec![Node::Text(index.to_string())];
            } else if child.tag.is(offset_name) {
                child.children = vec![Node::Text(offset.to_string())];
            }
        }
    }
}

fn corner<'a>(anchor: &'a mut Element, name: &str) -> Option<&'a mut Element> {
    anchor.children.iter_mut().find_map(|node| match node {
        Node::Element(child) if child.tag.is(name) => Some(child),
        _ => None,
    })
}

/// Shifts one anchor: `Some(changed)`, or `None` when the shape goes (only
/// a shape that stretches with its cells, all of whose cells are deleted).
fn shift_anchor(anchor: &mut Element, geometry: &Geometry<'_>) -> Option<bool> {
    let rows = geometry.rows;
    let edit_as = anchor.tag.get("editAs").unwrap_or_else(|| "twoCell".into());
    let two = anchor.tag.is("twoCellAnchor");
    if anchor.tag.is("absoluteAnchor") || (two && edit_as == "absolute") {
        return Some(false);
    }
    let (from, from_offset) = position_of(anchor.child("from")?, rows)?;
    let (to, to_offset) = if two {
        position_of(anchor.child("to")?, rows)?
    } else {
        (from, from_offset)
    };
    let stretches = two && edit_as == "twoCell";
    if stretches && (geometry.covered)(from.min(to), from.max(to)) {
        return None;
    }
    // A start in deleted rows moves to where they were, at their top.
    let (new_from, new_from_offset) = match (geometry.point)(from) {
        Some(row) => (row, from_offset),
        None => (geometry.after_deletion, 0),
    };
    let (new_to, new_to_offset) = if stretches {
        match (geometry.point)(to) {
            // An end at the very top of a row is the bottom of the row
            // before: an insertion at that row does not stretch the shape.
            Some(row)
                if to_offset == 0
                    && to > from
                    && row != to
                    && (geometry.point)(to - 1) == Some(to - 1) =>
            {
                (to, 0)
            }
            Some(row) => (row, to_offset),
            None => (geometry.after_deletion, 0),
        }
    } else if two {
        // `oneCell`: the size stays, the end moves as the start does.
        let delta = i64::from(new_from) - i64::from(from);
        let row = (i64::from(to) + delta).clamp(0, i64::from(geometry.limit) - 1) as u32;
        let offset = if new_from_offset != from_offset && to_offset >= from_offset {
            to_offset - from_offset + new_from_offset
        } else {
            to_offset
        };
        (row, offset)
    } else {
        (new_from, new_from_offset)
    };
    if (new_from, new_from_offset, new_to, new_to_offset) == (from, from_offset, to, to_offset) {
        return Some(false);
    }
    if let Some(corner) = corner(anchor, "from") {
        set_position(corner, rows, new_from, new_from_offset);
    }
    if two && let Some(corner) = corner(anchor, "to") {
        set_position(corner, rows, new_to, new_to_offset);
    }
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAWING: &str = concat!(
        r#"<?xml version="1.0"?><xdr:wsDr xmlns:xdr="urn:xdr" xmlns:r="urn:r">"#,
        r#"<xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>5</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>7</xdr:rowOff></xdr:from>"#,
        r#"<xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>35</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame><c r:id="rId2"/></xdr:graphicFrame></xdr:twoCellAnchor>"#,
        r#"<xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>6</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>"#,
        r#"<xdr:to><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>27</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:pic><a r:embed="rId1"/></xdr:pic></xdr:twoCellAnchor>"#,
        r#"<xdr:oneCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="1" cy="1"/></xdr:oneCellAnchor>"#,
        r#"<xdr:twoCellAnchor editAs="absolute"><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>22</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>"#,
        r#"<xdr:to><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>23</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to></xdr:twoCellAnchor></xdr:wsDr>"#
    );

    fn rows(insert: Option<(u32, u32)>, delete: Option<(u32, u32)>) -> Anchored {
        let (at, count) = insert.or(delete).unwrap();
        let point = move |x: u32| match (insert, delete) {
            (Some(_), _) => Some(if x >= at { x + count } else { x }),
            _ if x < at => Some(x),
            _ if x < at + count => None,
            _ => Some(x - count),
        };
        let covered = move |a: u32, b: u32| delete.is_some() && a >= at && b < at + count;
        shift_anchors(
            DRAWING.as_bytes(),
            &Geometry {
                rows: true,
                point: &point,
                covered: &covered,
                after_deletion: at,
                limit: 1_048_576,
            },
        )
        .unwrap()
    }

    fn rows_of(xml: &Anchored) -> Vec<u32> {
        let text = String::from_utf8(xml.xml.clone().unwrap()).unwrap();
        text.split("<xdr:row>")
            .skip(1)
            .map(|rest| rest[..rest.find('<').unwrap()].parse().unwrap())
            .collect()
    }

    #[test]
    fn anchors_stretch_move_or_stay_by_how_they_are_anchored() {
        // Two rows inserted inside the chart: it stretches; the picture moves
        // and keeps its size; the shape that does not move stays.
        let inserted = rows(Some((22, 2)), None);
        assert_eq!(rows_of(&inserted), [20, 37, 20, 27, 2, 22, 23]);
        // Rows 22..=31 deleted: the chart shrinks, the picture keeps its size,
        // the absolute one stays.
        let deleted = rows(None, Some((21, 10)));
        assert_eq!(rows_of(&deleted), [20, 25, 20, 27, 2, 22, 23]);
        // Rows 20..=37 deleted: the chart goes, with its id; the picture that
        // moves is kept, at the top of the deleted rows.
        let covered = rows(None, Some((19, 18)));
        assert_eq!(covered.removed, ["rId2"]);
        assert_eq!(rows_of(&covered), [19, 26, 2, 22, 23]);
        // The chart ends at the top of row 36 (`to` 35, offset 0 in a shape
        // that starts higher): rows inserted there do not stretch it.
        assert_eq!(rows(Some((35, 1)), None).xml, None);
        assert_eq!(rows_of(&rows(Some((34, 1)), None))[..2], [20, 36]);
        // Nothing below the anchors: nothing written.
        assert_eq!(rows(Some((100, 1)), None).xml, None);
    }
}
