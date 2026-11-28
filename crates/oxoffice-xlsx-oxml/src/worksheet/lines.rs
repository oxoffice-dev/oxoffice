//! What a sheet says about the lines of its grid beyond a width and a
//! style: hidden columns, outline levels, the summary side of an outline
//! (`sheetPr/outlinePr`) and the sheet's defaults and outline depth
//! (`sheetFormatPr`).
//!
//! A column patch is [`set_width`](super::set_column_width)'s: the `col`
//! spans the range crosses are cut, the part inside is edited, neighbours
//! that came to say the same merge. A span left saying nothing goes, and so
//! does the `cols` element left with none.

use super::cols::edit_spans;
use crate::reference::MAX_COLUMNS;
use crate::xml::{Element, Node, Tag, prefix_of_name, qualified};

/// Whether a `col` writes nothing a column that is not written does not:
/// no width but the sheet's default one, no style, no `hidden`, no level.
fn says_nothing(tag: &Tag, default_width: f64) -> bool {
    let rest: Vec<String> = tag
        .attributes_except(&["min", "max", "customWidth", "bestFit"])
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    match rest.as_slice() {
        [] => true,
        // A width the sheet gives every column anyway: what hiding a column
        // that had none wrote, and showing it again takes back.
        [width] if width == "width" => {
            !tag.bool("bestFit").unwrap_or(false)
                && tag
                    .f64("width")
                    .is_some_and(|width| (width - default_width).abs() < 1e-6)
        }
        _ => false,
    }
}

/// `cols` with the columns `first..=last` (0-based) patched: `edit` changes
/// each part of a span inside the range, `gap` the tag (with `min` and `max`)
/// of a run of columns no span names, and says whether to write it. A span
/// of the range that then says nothing is removed (`default_width` is the
/// stored width of a column no span names); `None` when no `col` is left.
pub fn patch_columns(
    cols: Option<Element>,
    prefix: &str,
    first: u32,
    last: u32,
    default_width: f64,
    edit: &mut dyn FnMut(&mut Tag),
    gap: &mut dyn FnMut(&mut Tag) -> bool,
) -> Option<Element> {
    let had = cols.is_some();
    let mut cols = edit_spans(cols, prefix, first, last, edit, gap);
    cols.children.retain(|node| match node {
        Node::Element(col) if col.tag.is("col") => {
            let reaches = match (col.tag.u32("min"), col.tag.u32("max")) {
                (Some(min), Some(max)) => {
                    (1..=MAX_COLUMNS).contains(&min)
                        && min - 1 <= last
                        && max.saturating_sub(1) >= first
                }
                _ => false,
            };
            !(reaches && says_nothing(&col.tag, default_width))
        }
        _ => true,
    });
    (cols.elements().next().is_some() || (had && !cols.children.is_empty())).then_some(cols)
}

/// `sheetPr` with the side of the outline summaries written: `summaryBelow`
/// and `summaryRight` are true when absent, so a side that is true is
/// removed and `outlinePr` goes when it says nothing. `None` is a sheet
/// with no `sheetPr`; the result is `None` when nothing is left to write.
pub fn outline_summary(
    sheet_pr: Option<Element>,
    prefix: &str,
    below: bool,
    right: bool,
) -> Option<Element> {
    let mut pr = match sheet_pr {
        Some(pr) => pr,
        None if below && right => return None,
        None => Element::new(&qualified(prefix, "sheetPr")),
    };
    let prefix = prefix_of_name(&pr.tag.name()).to_owned();
    let position = pr
        .children
        .iter()
        .position(|node| matches!(node, Node::Element(element) if element.tag.is("outlinePr")));
    let at = match position {
        Some(at) => at,
        None if below && right => return Some(pr),
        None => {
            // After the tab colour, before the page setup flag.
            let at = pr
                .children
                .iter()
                .position(
                    |node| matches!(node, Node::Element(element) if element.tag.is("pageSetUpPr")),
                )
                .unwrap_or(pr.children.len());
            pr.children.insert(
                at,
                Node::Element(Element::new(&qualified(&prefix, "outlinePr"))),
            );
            at
        }
    };
    let Node::Element(outline) = &mut pr.children[at] else {
        return Some(pr);
    };
    outline.tag.set("summaryBelow", (!below).then_some("0"));
    outline.tag.set("summaryRight", (!right).then_some("0"));
    if outline.tag.attributes_except(&[]).is_empty() && outline.children.is_empty() {
        pr.children.remove(at);
    }
    let empty = pr.children.is_empty() && pr.tag.attributes_except(&[]).is_empty();
    (!empty).then_some(pr)
}

/// `sheetPr` with `filterMode` (a filter is applied) on or off. `None` is a
/// sheet with no `sheetPr`; the result is `None` when nothing is left to
/// write.
pub fn filter_mode(sheet_pr: Option<Element>, prefix: &str, on: bool) -> Option<Element> {
    let mut pr = match sheet_pr {
        Some(pr) => pr,
        None if !on => return None,
        None => Element::new(&qualified(prefix, "sheetPr")),
    };
    pr.tag.set_bool("filterMode", on.then_some(true));
    let empty = pr.children.is_empty() && pr.tag.attributes_except(&[]).is_empty();
    (!empty).then_some(pr)
}

/// `sheetFormatPr` patched by `edit`; a sheet that has none gets one with
/// the `defaultRowHeight` the schema requires, and none when the edit
/// leaves it saying nothing more.
pub fn patch_sheet_format(
    format: Option<Element>,
    prefix: &str,
    edit: &dyn Fn(&mut Tag),
) -> Option<Element> {
    let made = format.is_none();
    let mut format = format.unwrap_or_else(|| {
        let mut format = Element::new(&qualified(prefix, "sheetFormatPr"));
        format.tag.set("defaultRowHeight", Some("15"));
        format
    });
    edit(&mut format.tag);
    let bare = format.tag.attributes_except(&[]).len() == 1
        && format.tag.get("defaultRowHeight").as_deref() == Some("15");
    (!(made && bare)).then_some(format)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(xml: &str) -> Option<Element> {
        (!xml.is_empty()).then(|| Element::parse(xml.as_bytes()).unwrap())
    }

    fn written(element: Option<Element>) -> String {
        element
            .map(|element| String::from_utf8(element.to_xml()).unwrap())
            .unwrap_or_default()
    }

    #[test]
    fn a_column_patch_cuts_spans_and_drops_what_says_nothing() {
        let hide = |tag: &mut Tag| tag.set_bool("hidden", Some(true));
        let show = |tag: &mut Tag| tag.set("hidden", None);
        let hidden_default =
            r#"<cols><col min="6" max="6" width="9.140625" hidden="1" customWidth="1"/></cols>"#;
        // (case, cols, range, show?, expected)
        let cases = [
            (
                "a default column is hidden with the default width",
                "",
                (5, 5),
                false,
                hidden_default,
            ),
            (
                "shown again, the run it made is gone and so is cols",
                hidden_default,
                (5, 5),
                true,
                "",
            ),
            (
                "a styled column keeps its style when shown",
                r#"<cols><col min="4" max="4" width="9.140625" style="2" hidden="1" customWidth="1"/></cols>"#,
                (3, 3),
                true,
                r#"<cols><col min="4" max="4" width="9.140625" style="2" customWidth="1"/></cols>"#,
            ),
            (
                "a wider column keeps its width when shown",
                r#"<cols><col min="2" max="2" width="20.7109375" hidden="1" customWidth="1"/></cols>"#,
                (1, 1),
                true,
                r#"<cols><col min="2" max="2" width="20.7109375" customWidth="1"/></cols>"#,
            ),
            (
                "a run is cut where the range ends",
                r#"<cols><col min="2" max="5" width="12" customWidth="1"/></cols>"#,
                (2, 3),
                false,
                concat!(
                    r#"<cols><col min="2" max="2" width="12" customWidth="1"/>"#,
                    r#"<col min="3" max="4" width="12" customWidth="1" hidden="1"/>"#,
                    r#"<col min="5" max="5" width="12" customWidth="1"/></cols>"#
                ),
            ),
        ];
        for (case, cols, (first, last), showing, expected) in cases {
            let mut gap = |tag: &mut Tag| {
                tag.set_f64("width", Some(9.140625));
                tag.set_bool("hidden", Some(true));
                tag.set_bool("customWidth", Some(true));
                true
            };
            let mut no_gap = |_: &mut Tag| false;
            let patched = if showing {
                patch_columns(
                    parse(cols),
                    "",
                    first,
                    last,
                    9.140625,
                    &mut |t| show(t),
                    &mut no_gap,
                )
            } else {
                patch_columns(
                    parse(cols),
                    "",
                    first,
                    last,
                    9.140625,
                    &mut |t| hide(t),
                    &mut gap,
                )
            };
            assert_eq!(written(patched), expected, "{case}");
        }
    }

    #[test]
    fn the_outline_summary_side_is_written_only_when_it_is_not_the_default() {
        let cases = [
            ("both default, no sheetPr", "", true, true, ""),
            (
                "summary above, no sheetPr",
                "",
                false,
                true,
                r#"<sheetPr><outlinePr summaryBelow="0"/></sheetPr>"#,
            ),
            (
                "placed after the tab colour and before the page setup flag",
                r#"<sheetPr codeName="S"><tabColor rgb="FF0000FF"/><pageSetUpPr fitToPage="1"/></sheetPr>"#,
                true,
                false,
                r#"<sheetPr codeName="S"><tabColor rgb="FF0000FF"/><outlinePr summaryRight="0"/><pageSetUpPr fitToPage="1"/></sheetPr>"#,
            ),
            (
                "back to the defaults, outlinePr goes and the rest stays",
                r#"<sheetPr codeName="S"><outlinePr summaryBelow="0"/></sheetPr>"#,
                true,
                true,
                r#"<sheetPr codeName="S"/>"#,
            ),
            (
                "back to the defaults, an emptied sheetPr goes",
                r#"<sheetPr><outlinePr summaryBelow="0"/></sheetPr>"#,
                true,
                true,
                "",
            ),
        ];
        for (case, before, below, right, expected) in cases {
            assert_eq!(
                written(outline_summary(parse(before), "", below, right)),
                expected,
                "{case}"
            );
        }
    }

    #[test]
    fn filter_mode_is_written_only_while_a_filter_is_applied() {
        let pr = |xml: &str| Element::parse(xml.as_bytes()).unwrap();
        // (case, before, on, after)
        let cases = [
            ("no sheetPr, off", None, false, None),
            (
                "no sheetPr, on",
                None,
                true,
                Some(r#"<sheetPr filterMode="1"/>"#),
            ),
            (
                "other attributes stay",
                Some(r#"<sheetPr codeName="S"/>"#),
                true,
                Some(r#"<sheetPr codeName="S" filterMode="1"/>"#),
            ),
            (
                "an empty sheetPr goes",
                Some(r#"<sheetPr filterMode="1"/>"#),
                false,
                None,
            ),
            (
                "children stay",
                Some(r#"<sheetPr filterMode="1"><tabColor rgb="FF0000FF"/></sheetPr>"#),
                false,
                Some(r#"<sheetPr><tabColor rgb="FF0000FF"/></sheetPr>"#),
            ),
        ];
        for (case, before, on, after) in cases {
            let written = filter_mode(before.map(pr), "", on).map(|element| element.to_xml());
            assert_eq!(
                written.map(|bytes| String::from_utf8(bytes).unwrap()),
                after.map(str::to_owned),
                "{case}"
            );
        }
    }

    #[test]
    fn a_sheet_format_is_made_only_when_it_has_something_to_say() {
        assert_eq!(patch_sheet_format(None, "", &|_| {}), None);
        let made = patch_sheet_format(None, "", &|tag| tag.set("outlineLevelRow", Some("2")));
        assert_eq!(
            written(made),
            r#"<sheetFormatPr defaultRowHeight="15" outlineLevelRow="2"/>"#
        );
        let kept = patch_sheet_format(
            parse(r#"<sheetFormatPr defaultRowHeight="15" outlineLevelRow="2"/>"#),
            "",
            &|tag| tag.set("outlineLevelRow", None),
        );
        assert_eq!(written(kept), r#"<sheetFormatPr defaultRowHeight="15"/>"#);
    }
}
