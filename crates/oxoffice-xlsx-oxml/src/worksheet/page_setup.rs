//! The page setup of a sheet: `sheetPr` (its `pageSetUpPr`), `printOptions`,
//! `pageMargins`, `pageSetup`, `headerFooter`, `rowBreaks` and `colBreaks`,
//! each read as written. The facade resolves them with the schema defaults.

use super::SheetIndex;
use crate::xml::{Element, Node, Result, prefix_of_name, qualified};

/// The children of a sheet that hold its page setup.
pub const PAGE_SETUP_CHILDREN: [&str; 7] = [
    "sheetPr",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
];

/// The page setup elements of a sheet, each when the sheet has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageSetupElements {
    pub sheet_pr: Option<Element>,
    pub print_options: Option<Element>,
    pub page_margins: Option<Element>,
    pub page_setup: Option<Element>,
    pub header_footer: Option<Element>,
    pub row_breaks: Option<Element>,
    pub col_breaks: Option<Element>,
}

impl PageSetupElements {
    /// The page setup elements of `xml`, the sheet `index` was built from.
    pub fn read(xml: &[u8], index: &SheetIndex) -> Result<Self> {
        let read = |local: &str| -> Result<Option<Element>> {
            index
                .child(local)
                .map(|child| Element::parse(&xml[child.range.clone()]))
                .transpose()
        };
        Ok(PageSetupElements {
            sheet_pr: read("sheetPr")?,
            print_options: read("printOptions")?,
            page_margins: read("pageMargins")?,
            page_setup: read("pageSetup")?,
            header_footer: read("headerFooter")?,
            row_breaks: read("rowBreaks")?,
            col_breaks: read("colBreaks")?,
        })
    }

    /// The elements, by the local name of each.
    pub fn by_name(&self) -> [(&'static str, Option<&Element>); 7] {
        [
            ("sheetPr", self.sheet_pr.as_ref()),
            ("printOptions", self.print_options.as_ref()),
            ("pageMargins", self.page_margins.as_ref()),
            ("pageSetup", self.page_setup.as_ref()),
            ("headerFooter", self.header_footer.as_ref()),
            ("rowBreaks", self.row_breaks.as_ref()),
            ("colBreaks", self.col_breaks.as_ref()),
        ]
    }
}

fn named(node: &Node, local: &str) -> bool {
    matches!(node, Node::Element(element) if element.tag.is(local))
}

/// `sheetPr` for a sheet that has none yet.
fn new_sheet_pr(prefix: &str) -> Element {
    Element::new(&qualified(prefix, "sheetPr"))
}

/// `Some(pr)` unless it says nothing at all, which Excel does not write.
fn unless_empty(pr: Element) -> Option<Element> {
    let empty = pr.children.is_empty() && pr.tag.attributes_except(&[]).is_empty();
    (!empty).then_some(pr)
}

/// `sheetPr` with its tab colour set to `argb` (`FFRRGGBB`, written as
/// `tabColor rgb`), or without one (`None`). The `tabColor` is the first
/// child of `sheetPr`; one the sheet has is replaced whole, so that a theme,
/// an index or a tint it said does not outlive the colour. `None` is a sheet
/// with no `sheetPr`; the result is `None` when nothing is left to write.
pub fn set_tab_color(
    sheet_pr: Option<Element>,
    prefix: &str,
    argb: Option<&str>,
) -> Option<Element> {
    let mut pr = match (sheet_pr, argb) {
        (Some(pr), _) => pr,
        (None, None) => return None,
        (None, Some(_)) => new_sheet_pr(prefix),
    };
    let prefix = prefix_of_name(&pr.tag.name()).to_owned();
    let at = pr.children.iter().position(|node| named(node, "tabColor"));
    match (at, argb) {
        (Some(at), Some(argb)) => pr.children[at] = tab_color(&prefix, argb),
        (None, Some(argb)) => pr.children.insert(0, tab_color(&prefix, argb)),
        (Some(at), None) => {
            pr.children.remove(at);
            return unless_empty(pr);
        }
        (None, None) => {}
    }
    Some(pr)
}

fn tab_color(prefix: &str, argb: &str) -> Node {
    let mut color = Element::new(&qualified(prefix, "tabColor"));
    color.tag.set("rgb", Some(argb));
    Node::Element(color)
}

/// `sheetPr` with the sheet fitted to pages (`pageSetUpPr fitToPage`) or
/// scaled. `fitToPage` is false when absent, so scaling removes it and
/// `pageSetUpPr` goes when it says nothing; fitting writes `1`. The
/// `pageSetUpPr` is the last child of `sheetPr`. `None` is a sheet with no
/// `sheetPr`; the result is `None` when nothing is left to write.
pub fn set_fit_to_page(sheet_pr: Option<Element>, prefix: &str, fit: bool) -> Option<Element> {
    let mut pr = match (sheet_pr, fit) {
        (Some(pr), _) => pr,
        (None, false) => return None,
        (None, true) => new_sheet_pr(prefix),
    };
    let prefix = prefix_of_name(&pr.tag.name()).to_owned();
    let at = match pr
        .children
        .iter()
        .position(|node| named(node, "pageSetUpPr"))
    {
        Some(at) => at,
        None if !fit => return Some(pr),
        None => {
            pr.children.push(Node::Element(Element::new(&qualified(
                &prefix,
                "pageSetUpPr",
            ))));
            pr.children.len() - 1
        }
    };
    let Node::Element(setup) = &mut pr.children[at] else {
        return Some(pr);
    };
    if setup.tag.bool("fitToPage").unwrap_or(false) == fit {
        return Some(pr);
    }
    setup.tag.set("fitToPage", fit.then_some("1"));
    if setup.tag.attributes_except(&[]).is_empty() && setup.children.is_empty() {
        pr.children.remove(at);
        return unless_empty(pr);
    }
    Some(pr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(pr: Option<Element>) -> Option<String> {
        pr.map(|pr| String::from_utf8(pr.to_xml()).unwrap())
    }

    fn parsed(xml: &str) -> Option<Element> {
        (!xml.is_empty()).then(|| Element::parse(xml.as_bytes()).unwrap())
    }

    #[test]
    fn the_tab_colour_is_the_first_child_of_sheet_pr_and_replaced_whole() {
        let cases: [(&str, &str, Option<&str>, Option<&str>); 8] = [
            (
                "a sheet with no sheetPr",
                "",
                Some("FF0000FF"),
                Some(r#"<sheetPr><tabColor rgb="FF0000FF"/></sheetPr>"#),
            ),
            (
                "before the outline and the page setup flag",
                r#"<sheetPr codeName="S"><outlinePr summaryBelow="0"/><pageSetUpPr fitToPage="1"/></sheetPr>"#,
                Some("FF00FF00"),
                Some(
                    r#"<sheetPr codeName="S"><tabColor rgb="FF00FF00"/><outlinePr summaryBelow="0"/><pageSetUpPr fitToPage="1"/></sheetPr>"#,
                ),
            ),
            (
                "a theme colour with a tint goes whole",
                r#"<sheetPr><tabColor theme="4" tint="0.4"/><pageSetUpPr fitToPage="1"/></sheetPr>"#,
                Some("FFFF0000"),
                Some(
                    r#"<sheetPr><tabColor rgb="FFFF0000"/><pageSetUpPr fitToPage="1"/></sheetPr>"#,
                ),
            ),
            (
                "an empty sheetPr written with its end tag",
                "<sheetPr></sheetPr>",
                Some("FF0000FF"),
                Some(r#"<sheetPr><tabColor rgb="FF0000FF"/></sheetPr>"#),
            ),
            (
                "cleared, the rest stays",
                r#"<sheetPr codeName="S"><tabColor rgb="FF0000FF"/><outlinePr summaryRight="0"/></sheetPr>"#,
                None,
                Some(r#"<sheetPr codeName="S"><outlinePr summaryRight="0"/></sheetPr>"#),
            ),
            (
                "cleared, nothing left: no sheetPr",
                r#"<sheetPr><tabColor rgb="FF0000FF"/></sheetPr>"#,
                None,
                None,
            ),
            ("cleared, none to clear", "", None, None),
            (
                "cleared, a sheetPr with none is as it was",
                r#"<sheetPr codeName="S"/>"#,
                None,
                Some(r#"<sheetPr codeName="S"/>"#),
            ),
        ];
        for (case, before, color, expected) in cases {
            let after = written(set_tab_color(parsed(before), "", color));
            assert_eq!(after.as_deref(), expected, "{case}");
        }
        let prefixed = set_tab_color(None, "x", Some("FF0000FF"));
        assert_eq!(
            written(prefixed).as_deref(),
            Some(r#"<x:sheetPr><x:tabColor rgb="FF0000FF"/></x:sheetPr>"#)
        );
    }

    #[test]
    fn fitting_to_pages_is_the_last_child_of_sheet_pr_and_goes_when_it_says_nothing() {
        let cases: [(&str, &str, bool, Option<&str>); 8] = [
            (
                "a sheet with no sheetPr",
                "",
                true,
                Some(r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>"#),
            ),
            (
                "after the tab colour and the outline",
                r#"<sheetPr><tabColor rgb="FF0000FF"/><outlinePr summaryBelow="0"/></sheetPr>"#,
                true,
                Some(
                    r#"<sheetPr><tabColor rgb="FF0000FF"/><outlinePr summaryBelow="0"/><pageSetUpPr fitToPage="1"/></sheetPr>"#,
                ),
            ),
            (
                "already fitted, as written",
                r#"<sheetPr><pageSetUpPr fitToPage="true"/></sheetPr>"#,
                true,
                Some(r#"<sheetPr><pageSetUpPr fitToPage="true"/></sheetPr>"#),
            ),
            (
                "fitted by a page setup flag that says no",
                r#"<sheetPr><pageSetUpPr autoPageBreaks="0" fitToPage="0"/></sheetPr>"#,
                true,
                Some(r#"<sheetPr><pageSetUpPr autoPageBreaks="0" fitToPage="1"/></sheetPr>"#),
            ),
            (
                "scaled: the flag goes, the other attribute stays",
                r#"<sheetPr><pageSetUpPr autoPageBreaks="0" fitToPage="1"/></sheetPr>"#,
                false,
                Some(r#"<sheetPr><pageSetUpPr autoPageBreaks="0"/></sheetPr>"#),
            ),
            (
                "scaled: the flag was the only thing sheetPr said",
                r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>"#,
                false,
                None,
            ),
            (
                "scaled: the rest of sheetPr stays",
                r#"<sheetPr codeName="S"><tabColor rgb="FF0000FF"/><pageSetUpPr fitToPage="1"/></sheetPr>"#,
                false,
                Some(r#"<sheetPr codeName="S"><tabColor rgb="FF0000FF"/></sheetPr>"#),
            ),
            ("scaled: nothing to remove", "", false, None),
        ];
        for (case, before, fit, expected) in cases {
            let after = written(set_fit_to_page(parsed(before), "", fit));
            assert_eq!(after.as_deref(), expected, "{case}");
        }
    }
}
