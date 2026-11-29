//! The `sheetViews` element of a worksheet: the frozen panes and the grid
//! lines.
//!
//! A frozen view is a `pane` and the `selection` of each pane the split
//! makes, as Excel writes them: the split counts the rows and columns that
//! stay in view, `topLeftCell` is the first cell that scrolls, and the pane
//! the cursor is in is the active one.

use crate::reference::CellRef;
use crate::xml::{Element, Node, Tag, prefix_of_name, qualified};

/// `sheetViews` with the panes frozen above and left of `at`, or, for
/// `None`, with its frozen panes removed. A missing `sheetViews` is made
/// for a freeze and stays missing otherwise. `prefix` names the elements a
/// missing one is written with.
///
/// Every `sheetView` takes the change, each in its own element: a freeze
/// replaces any pane, drops the `selection` of every pane (the cursor goes
/// to `at`, as when Excel freezes the panes at the cursor) and the view's
/// `topLeftCell`, which a split would show twice; removing the panes drops
/// the `selection` of each pane that goes. What the view says otherwise
/// (zoom, grid lines, `pivotSelection`, an extension) stays.
pub fn set_frozen_panes(
    views: Option<Element>,
    prefix: &str,
    at: Option<CellRef>,
) -> Option<Element> {
    let mut views = match (views, at) {
        (Some(views), _) => views,
        (None, None) => return None,
        (None, Some(_)) => new_views(prefix),
    };
    for child in &mut views.children {
        if let Node::Element(view) = child
            && view.tag.is("sheetView")
        {
            match at {
                Some(cell) => freeze(view, cell),
                None => unfreeze(view),
            }
        }
    }
    Some(views)
}

/// A `sheetViews` with the one `sheetView` of the first window.
fn new_views(prefix: &str) -> Element {
    let mut views = Element::new(&qualified(prefix, "sheetViews"));
    let mut view = Element::new(&qualified(prefix, "sheetView"));
    view.tag.set("workbookViewId", Some("0"));
    views.children.push(Node::Element(view));
    views
}

/// `sheetViews` with the grid lines shown or hidden on every `sheetView`.
/// `showGridLines` is true when absent, so showing removes it and hiding
/// writes `0`; a view that already says so is left as written. A missing
/// `sheetViews` is made to hide them and stays missing to show them. What a
/// view says otherwise stays.
pub fn set_show_gridlines(views: Option<Element>, prefix: &str, show: bool) -> Option<Element> {
    let mut views = match (views, show) {
        (Some(views), _) => views,
        (None, true) => return None,
        (None, false) => new_views(prefix),
    };
    for child in &mut views.children {
        if let Node::Element(view) = child
            && view.tag.is("sheetView")
            && view.tag.bool("showGridLines").unwrap_or(true) != show
        {
            view.tag.set("showGridLines", (!show).then_some("0"));
        }
    }
    Some(views)
}

/// `sheetViews` with the tab selected or not on every `sheetView`.
/// `tabSelected` is false when absent, so deselecting removes it and
/// selecting writes `1`; a view that already says so keeps its writing. A
/// missing `sheetViews`, or one with no view, is made to select the tab and
/// stays as it is to deselect it.
pub fn set_tab_selected(views: Option<Element>, prefix: &str, selected: bool) -> Option<Element> {
    let mut views = match (views, selected) {
        (Some(views), _) => views,
        (None, false) => return None,
        (None, true) => new_views(prefix),
    };
    if selected && !views.children.iter().any(|node| named(node, "sheetView")) {
        let prefix = prefix_of_name(&views.tag.name()).to_owned();
        let mut view = Element::new(&qualified(&prefix, "sheetView"));
        view.tag.set("workbookViewId", Some("0"));
        views.children.push(Node::Element(view));
    }
    for child in &mut views.children {
        if let Node::Element(view) = child
            && view.tag.is("sheetView")
            && view.tag.bool("tabSelected").unwrap_or(false) != selected
        {
            view.tag.set("tabSelected", selected.then_some("1"));
        }
    }
    Some(views)
}

/// Whether the first `sheetView` shows the grid lines: true unless it says
/// otherwise.
pub fn read_show_gridlines(views: &Element) -> bool {
    views
        .child("sheetView")
        .and_then(|view| view.tag.bool("showGridLines"))
        .unwrap_or(true)
}

fn named(node: &Node, local: &str) -> bool {
    matches!(node, Node::Element(element) if element.tag.is(local))
}

fn leaf(prefix: &str, local: &str, attributes: &[(&str, &str)]) -> Node {
    let mut element = Element::new(&qualified(prefix, local));
    for (name, value) in attributes {
        element.tag.set(name, Some(value));
    }
    Node::Element(element)
}

/// The panes frozen above and left of `cell`.
fn freeze(view: &mut Element, cell: CellRef) {
    arrange(
        view,
        cell,
        (cell.column > 0).then(|| cell.column.to_string()),
        (cell.row > 0).then(|| cell.row.to_string()),
        true,
    );
}

/// The view split in panes, `cell` the first cell of the bottom-right one:
/// the split as it is written (rows and columns when frozen, twentieths of
/// a point when not), the pane the cursor is in, and the selection of each
/// pane. A split that is not frozen writes no `state`.
fn arrange(
    view: &mut Element,
    cell: CellRef,
    x_split: Option<String>,
    y_split: Option<String>,
    frozen: bool,
) {
    let prefix = prefix_of_name(&view.tag.name()).to_owned();
    let (rows, columns) = (y_split.is_some(), x_split.is_some());
    let at = cell.to_string();
    let top_right = CellRef::new(0, cell.column).to_string();
    let bottom_left = CellRef::new(cell.row, 0).to_string();

    let mut pane = Tag::new(&qualified(&prefix, "pane"));
    if let Some(x) = &x_split {
        pane.set("xSplit", Some(x));
    }
    if let Some(y) = &y_split {
        pane.set("ySplit", Some(y));
    }
    pane.set("topLeftCell", Some(&at));
    let (active, selections): (&str, Vec<(&str, &str)>) = match (rows, columns) {
        (true, true) => (
            "bottomRight",
            vec![
                ("topRight", &top_right),
                ("bottomLeft", &bottom_left),
                ("bottomRight", &at),
            ],
        ),
        (false, true) => ("topRight", vec![("topRight", &at)]),
        _ => ("bottomLeft", vec![("bottomLeft", &at)]),
    };
    pane.set("activePane", Some(active));
    if frozen {
        pane.set("state", Some("frozen"));
    }

    view.tag.set("topLeftCell", None);
    let others: Vec<Node> = std::mem::take(&mut view.children)
        .into_iter()
        .filter(|node| !named(node, "pane") && !named(node, "selection"))
        .collect();
    let mut children = vec![Node::Element(Element {
        tag: pane,
        children: Vec::new(),
    })];
    for (pane, cell) in selections {
        children.push(leaf(
            &prefix,
            "selection",
            &[("pane", pane), ("activeCell", cell), ("sqref", cell)],
        ));
    }
    view.children = children.into_iter().chain(others).collect();
}

/// The view without its frozen panes, and the selections of the panes that
/// go; a view with no frozen pane (a split, or none) is left as it is.
fn unfreeze(view: &mut Element) {
    let frozen = view.child("pane").is_some_and(|pane| {
        matches!(
            pane.tag.get("state").as_deref(),
            Some("frozen" | "frozenSplit")
        )
    });
    if !frozen {
        return;
    }
    view.children.retain(|node| match node {
        Node::Element(element) if element.tag.is("pane") => false,
        Node::Element(element) if element.tag.is("selection") => !matches!(
            element.tag.get("pane").as_deref(),
            Some("topRight" | "bottomLeft" | "bottomRight")
        ),
        _ => true,
    });
}

/// `sheetViews` split, not frozen: `x` and `y` are twentieths of a point
/// from the top-left of the window (0 for no split on that axis), `at` the
/// first cell of the bottom-right pane. Every `sheetView` takes it, a frozen
/// pane or a split it had replaced; a missing `sheetViews` is made.
pub fn split_panes(views: Option<Element>, prefix: &str, x: u32, y: u32, at: CellRef) -> Element {
    let mut views = views.unwrap_or_else(|| new_views(prefix));
    for child in &mut views.children {
        if let Node::Element(view) = child
            && view.tag.is("sheetView")
        {
            arrange(
                view,
                at,
                (x > 0).then(|| x.to_string()),
                (y > 0).then(|| y.to_string()),
                false,
            );
        }
    }
    views
}

/// `sheetViews` with every pane removed, frozen or split, and the
/// selections of the panes that go.
pub fn remove_panes(views: Option<Element>) -> Option<Element> {
    let mut views = views?;
    for child in &mut views.children {
        if let Node::Element(view) = child
            && view.tag.is("sheetView")
        {
            view.children.retain(|node| match node {
                Node::Element(element) if element.tag.is("pane") => false,
                Node::Element(element) if element.tag.is("selection") => !matches!(
                    element.tag.get("pane").as_deref(),
                    Some("topRight" | "bottomLeft" | "bottomRight")
                ),
                _ => true,
            });
        }
    }
    Some(views)
}

/// What the pane of the first `sheetView` says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneRead {
    /// `xSplit`, 0 when absent.
    pub x: f64,
    /// `ySplit`, 0 when absent.
    pub y: f64,
    pub top_left: Option<CellRef>,
    /// `state` is `frozen` or `frozenSplit`.
    pub frozen: bool,
}

/// The pane of the first `sheetView`, none when it has none.
pub fn read_pane(views: &Element) -> Option<PaneRead> {
    let pane = views.child("sheetView")?.child("pane")?;
    Some(PaneRead {
        x: pane.tag.f64("xSplit").unwrap_or(0.0),
        y: pane.tag.f64("ySplit").unwrap_or(0.0),
        top_left: pane
            .tag
            .get("topLeftCell")
            .as_deref()
            .and_then(CellRef::parse),
        frozen: matches!(
            pane.tag.get("state").as_deref(),
            Some("frozen" | "frozenSplit")
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: &str =
        r#"<sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews>"#;

    fn frozen(views: &str, at: Option<&str>) -> Option<String> {
        let views = (!views.is_empty()).then(|| Element::parse(views.as_bytes()).unwrap());
        let at = at.map(|at| CellRef::parse(at).unwrap());
        set_frozen_panes(views, "", at).map(|views| String::from_utf8(views.to_xml()).unwrap())
    }

    #[test]
    fn a_freeze_writes_the_panes_as_excel_does_and_replaces_what_it_found() {
        let cases: [(&str, &str, &str, &str); 8] = [
            (
                "rows and columns, in a missing sheetViews",
                "",
                "B2",
                concat!(
                    r#"<sheetViews><sheetView workbookViewId="0">"#,
                    r#"<pane xSplit="1" ySplit="1" topLeftCell="B2" activePane="bottomRight" state="frozen"/>"#,
                    r#"<selection pane="topRight" activeCell="B1" sqref="B1"/>"#,
                    r#"<selection pane="bottomLeft" activeCell="A2" sqref="A2"/>"#,
                    r#"<selection pane="bottomRight" activeCell="B2" sqref="B2"/>"#,
                    r#"</sheetView></sheetViews>"#
                ),
            ),
            (
                "rows only, the view's attributes kept",
                VIEW,
                "A4",
                concat!(
                    r#"<sheetViews><sheetView tabSelected="1" workbookViewId="0">"#,
                    r#"<pane ySplit="3" topLeftCell="A4" activePane="bottomLeft" state="frozen"/>"#,
                    r#"<selection pane="bottomLeft" activeCell="A4" sqref="A4"/>"#,
                    r#"</sheetView></sheetViews>"#
                ),
            ),
            (
                "columns only",
                VIEW,
                "C1",
                concat!(
                    r#"<sheetViews><sheetView tabSelected="1" workbookViewId="0">"#,
                    r#"<pane xSplit="2" topLeftCell="C1" activePane="topRight" state="frozen"/>"#,
                    r#"<selection pane="topRight" activeCell="C1" sqref="C1"/>"#,
                    r#"</sheetView></sheetViews>"#
                ),
            ),
            (
                "LibreOffice's selection of the one pane goes, its other attributes stay",
                r#"<sheetViews><sheetView showGridLines="false" zoomScale="90" workbookViewId="0"><selection pane="topLeft" activeCell="D9" sqref="D9:E10"/></sheetView></sheetViews>"#,
                "B2",
                concat!(
                    r#"<sheetViews><sheetView showGridLines="false" zoomScale="90" workbookViewId="0">"#,
                    r#"<pane xSplit="1" ySplit="1" topLeftCell="B2" activePane="bottomRight" state="frozen"/>"#,
                    r#"<selection pane="topRight" activeCell="B1" sqref="B1"/>"#,
                    r#"<selection pane="bottomLeft" activeCell="A2" sqref="A2"/>"#,
                    r#"<selection pane="bottomRight" activeCell="B2" sqref="B2"/>"#,
                    r#"</sheetView></sheetViews>"#
                ),
            ),
            (
                "a scrolled view starts at its first cell again; a pivot selection and an extension stay after the panes",
                r#"<sheetViews><sheetView topLeftCell="A40" workbookViewId="0"><selection activeCell="A41" sqref="A41"/><pivotSelection pane="topLeft"/><extLst/></sheetView></sheetViews>"#,
                "A2",
                concat!(
                    r#"<sheetViews><sheetView workbookViewId="0">"#,
                    r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#,
                    r#"<selection pane="bottomLeft" activeCell="A2" sqref="A2"/>"#,
                    r#"<pivotSelection pane="topLeft"/><extLst/></sheetView></sheetViews>"#
                ),
            ),
            (
                "another freeze replaces the pane and its selections",
                concat!(
                    r#"<sheetViews><sheetView workbookViewId="0">"#,
                    r#"<pane xSplit="3" ySplit="5" topLeftCell="D6" activePane="bottomRight" state="frozen"/>"#,
                    r#"<selection pane="topRight"/><selection pane="bottomLeft"/><selection pane="bottomRight" activeCell="D9" sqref="D9"/>"#,
                    r#"</sheetView></sheetViews>"#
                ),
                "A2",
                concat!(
                    r#"<sheetViews><sheetView workbookViewId="0">"#,
                    r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#,
                    r#"<selection pane="bottomLeft" activeCell="A2" sqref="A2"/>"#,
                    r#"</sheetView></sheetViews>"#
                ),
            ),
            (
                "a split pane is replaced as well",
                r#"<sheetViews><sheetView workbookViewId="0"><pane xSplit="2400" ySplit="1800" topLeftCell="C5" activePane="bottomRight" state="split"/></sheetView></sheetViews>"#,
                "C1",
                concat!(
                    r#"<sheetViews><sheetView workbookViewId="0">"#,
                    r#"<pane xSplit="2" topLeftCell="C1" activePane="topRight" state="frozen"/>"#,
                    r#"<selection pane="topRight" activeCell="C1" sqref="C1"/>"#,
                    r#"</sheetView></sheetViews>"#
                ),
            ),
            (
                "every view of the sheet is frozen",
                r#"<sheetViews><sheetView workbookViewId="0"/><sheetView workbookViewId="1"/></sheetViews>"#,
                "A2",
                concat!(
                    r#"<sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/><selection pane="bottomLeft" activeCell="A2" sqref="A2"/></sheetView>"#,
                    r#"<sheetView workbookViewId="1"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/><selection pane="bottomLeft" activeCell="A2" sqref="A2"/></sheetView></sheetViews>"#
                ),
            ),
        ];
        for (case, before, at, expected) in cases {
            assert_eq!(
                frozen(before, Some(at)).as_deref(),
                Some(expected),
                "{case}"
            );
        }
    }

    #[test]
    fn removing_the_panes_drops_their_selections_and_nothing_else() {
        let frozen_view = concat!(
            r#"<sheetViews><sheetView workbookViewId="0">"#,
            r#"<pane xSplit="1" ySplit="1" topLeftCell="B2" activePane="bottomRight" state="frozen"/>"#,
            r#"<selection pane="topRight" activeCell="B1" sqref="B1"/><selection pane="bottomLeft" activeCell="A2" sqref="A2"/>"#,
            r#"<selection pane="bottomRight" activeCell="B2" sqref="B2"/><selection activeCell="A1" sqref="A1"/>"#,
            r#"</sheetView></sheetViews>"#
        );
        let split = r#"<sheetViews><sheetView workbookViewId="0"><pane xSplit="2400" topLeftCell="C1" activePane="topRight" state="split"/></sheetView></sheetViews>"#;
        for (case, before, expected) in [
            (
                "a frozen view",
                frozen_view,
                Some(
                    r#"<sheetViews><sheetView workbookViewId="0"><selection activeCell="A1" sqref="A1"/></sheetView></sheetViews>"#,
                ),
            ),
            ("a view with no pane", VIEW, Some(VIEW)),
            ("a split is not frozen", split, Some(split)),
            ("no sheetViews stays none", "", None),
        ] {
            assert_eq!(frozen(before, None).as_deref(), expected, "{case}");
        }
    }

    #[test]
    fn grid_lines_are_written_as_excel_writes_them_on_every_view() {
        let two = r#"<sheetViews><sheetView workbookViewId="0"/><sheetView showGridLines="0" workbookViewId="1"/></sheetViews>"#;
        let cases: [(&str, &str, bool, Option<&str>); 8] = [
            (
                "hidden in a missing sheetViews",
                "",
                false,
                Some(
                    r#"<sheetViews><sheetView workbookViewId="0" showGridLines="0"/></sheetViews>"#,
                ),
            ),
            ("shown in a missing sheetViews", "", true, None),
            (
                "hidden, the view's attributes kept",
                VIEW,
                false,
                Some(
                    r#"<sheetViews><sheetView tabSelected="1" workbookViewId="0" showGridLines="0"/></sheetViews>"#,
                ),
            ),
            (
                "shown again, the attribute goes",
                r#"<sheetViews><sheetView showGridLines="0" workbookViewId="0"><selection activeCell="B2" sqref="B2"/></sheetView></sheetViews>"#,
                true,
                Some(
                    r#"<sheetViews><sheetView workbookViewId="0"><selection activeCell="B2" sqref="B2"/></sheetView></sheetViews>"#,
                ),
            ),
            (
                "LibreOffice's spelling is left as written when it already says so",
                r#"<sheetViews><sheetView showGridLines="false" workbookViewId="0"/></sheetViews>"#,
                false,
                Some(
                    r#"<sheetViews><sheetView showGridLines="false" workbookViewId="0"/></sheetViews>"#,
                ),
            ),
            (
                "LibreOffice's false goes when shown",
                r#"<sheetViews><sheetView showGridLines="false" workbookViewId="0"/></sheetViews>"#,
                true,
                Some(r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews>"#),
            ),
            (
                "every view takes it",
                two,
                false,
                Some(
                    r#"<sheetViews><sheetView workbookViewId="0" showGridLines="0"/><sheetView showGridLines="0" workbookViewId="1"/></sheetViews>"#,
                ),
            ),
            (
                "a view that shows them stays as it is",
                VIEW,
                true,
                Some(VIEW),
            ),
        ];
        for (case, before, show, expected) in cases {
            let views = (!before.is_empty()).then(|| Element::parse(before.as_bytes()).unwrap());
            let after = set_show_gridlines(views, "", show)
                .map(|views| String::from_utf8(views.to_xml()).unwrap());
            assert_eq!(after.as_deref(), expected, "{case}");
        }
        let read = |xml: &str| read_show_gridlines(&Element::parse(xml.as_bytes()).unwrap());
        assert!(read(VIEW));
        assert!(!read(
            two.replace(
                r#"<sheetView workbookViewId="0"/>"#,
                r#"<sheetView showGridLines="false" workbookViewId="0"/>"#
            )
            .as_str()
        ));
        assert!(read(r#"<sheetViews/>"#));
    }

    #[test]
    fn a_tab_is_selected_on_every_view_and_deselected_by_removing_the_attribute() {
        let cases: [(&str, &str, bool, Option<&str>); 8] = [
            (
                "no sheetViews: made to select",
                "",
                true,
                Some(r#"<sheetViews><sheetView workbookViewId="0" tabSelected="1"/></sheetViews>"#),
            ),
            ("no sheetViews: left out to deselect", "", false, None),
            (
                "a view with none: one is made to select",
                "<sheetViews/>",
                true,
                Some(r#"<sheetViews><sheetView workbookViewId="0" tabSelected="1"/></sheetViews>"#),
            ),
            (
                "selected, the rest of the view stays",
                r#"<sheetViews><sheetView showGridLines="0" workbookViewId="0"><selection activeCell="B2"/></sheetView></sheetViews>"#,
                true,
                Some(
                    r#"<sheetViews><sheetView showGridLines="0" workbookViewId="0" tabSelected="1"><selection activeCell="B2"/></sheetView></sheetViews>"#,
                ),
            ),
            (
                "deselected: the attribute goes",
                r#"<sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews>"#,
                false,
                Some(r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews>"#),
            ),
            (
                "every view of a sheet",
                r#"<sheetViews><sheetView tabSelected="true" workbookViewId="0"/><sheetView tabSelected="1" workbookViewId="1"/></sheetViews>"#,
                false,
                Some(
                    r#"<sheetViews><sheetView workbookViewId="0"/><sheetView workbookViewId="1"/></sheetViews>"#,
                ),
            ),
            (
                "already as asked keeps its writing",
                r#"<sheetViews><sheetView tabSelected="true" workbookViewId="0"/></sheetViews>"#,
                true,
                Some(
                    r#"<sheetViews><sheetView tabSelected="true" workbookViewId="0"/></sheetViews>"#,
                ),
            ),
            (
                "a false written out is as unselected as none",
                r#"<sheetViews><sheetView tabSelected="false" workbookViewId="0"/></sheetViews>"#,
                false,
                Some(
                    r#"<sheetViews><sheetView tabSelected="false" workbookViewId="0"/></sheetViews>"#,
                ),
            ),
        ];
        for (case, before, selected, expected) in cases {
            let views = (!before.is_empty()).then(|| Element::parse(before.as_bytes()).unwrap());
            let after = set_tab_selected(views, "", selected)
                .map(|views| String::from_utf8(views.to_xml()).unwrap());
            assert_eq!(after.as_deref(), expected, "{case}");
        }
    }
}
