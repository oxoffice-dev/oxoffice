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

/// The texts of `headerFooter`, in the order of the schema.
pub const HEADER_FOOTER_TEXTS: [&str; 6] = [
    "oddHeader",
    "oddFooter",
    "evenHeader",
    "evenFooter",
    "firstHeader",
    "firstFooter",
];

/// The flags of `headerFooter` with what each is when the attribute is
/// absent, in the order [`set_header_footer`] takes them.
pub const HEADER_FOOTER_FLAGS: [(&str, bool); 4] = [
    ("differentOddEven", false),
    ("differentFirst", false),
    ("scaleWithDoc", true),
    ("alignWithMargins", true),
];

/// `headerFooter` with the texts and flags an edit gives, the rest as it was.
///
/// `texts` follows [`HEADER_FOOTER_TEXTS`] and `flags` [`HEADER_FOOTER_FLAGS`];
/// `None` leaves one as it is. A text is stored as given (the `&L`, `&C` and
/// `&R` codes are the caller's) and an empty one removes the element, as Excel
/// writes no empty header. A flag is written as Excel writes it: `1` for one
/// that is off by default, `0` for one that is on by default, and no attribute
/// for the default; a flag already as asked keeps its writing. The texts keep
/// the schema order, and the result is `None` when the element says nothing
/// after a change (a sheet with no `headerFooter` has no header).
pub fn set_header_footer(
    element: Option<Element>,
    prefix: &str,
    texts: [Option<&str>; 6],
    flags: [Option<bool>; 4],
) -> Option<Element> {
    let before = element.clone();
    let mut element = element.unwrap_or_else(|| Element::new(&qualified(prefix, "headerFooter")));
    let prefix = prefix_of_name(&element.tag.name()).to_owned();
    for (local, text) in HEADER_FOOTER_TEXTS.iter().zip(texts) {
        let Some(text) = text else { continue };
        let at = element.children.iter().position(|node| named(node, local));
        let stored = crate::xstring::encode(text).into_owned();
        match (at, text.is_empty()) {
            (Some(at), true) => {
                element.children.remove(at);
            }
            (None, true) => {}
            (Some(at), false) => {
                if let Node::Element(child) = &mut element.children[at]
                    && child.text() != stored
                {
                    child.children = vec![Node::Text(stored)];
                }
            }
            (None, false) => {
                let mut child = Element::new(&qualified(&prefix, local));
                child.children = vec![Node::Text(stored)];
                let rank = |name: &str| HEADER_FOOTER_TEXTS.iter().position(|text| *text == name);
                let mine = rank(local);
                let after = element.children.iter().position(|node| match node {
                    Node::Element(other) => rank(&other.tag.local_name()) > mine,
                    _ => false,
                });
                match after {
                    Some(at) => element.children.insert(at, Node::Element(child)),
                    None => element.children.push(Node::Element(child)),
                }
            }
        }
    }
    for ((attribute, default), flag) in HEADER_FOOTER_FLAGS.iter().zip(flags) {
        let Some(flag) = flag else { continue };
        if element.tag.bool(attribute).unwrap_or(*default) == flag {
            continue;
        }
        let written = match (flag == *default, flag) {
            (true, _) => None,
            (false, true) => Some("1"),
            (false, false) => Some("0"),
        };
        element.tag.set(attribute, written);
    }
    if before.as_ref() == Some(&element) {
        return before;
    }
    let empty = element.children.is_empty() && element.tag.attributes_except(&[]).is_empty();
    (!empty).then_some(element)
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
    #[test]
    fn header_and_footer_texts_keep_the_schema_order_and_flags_are_written_as_excel_writes_them() {
        type Case<'a> = (
            &'a str,
            &'a str,
            [Option<&'a str>; 6],
            [Option<bool>; 4],
            Option<&'a str>,
        );
        let none = [None; 6];
        let no_flags = [None; 4];
        let cases: [Case; 12] = [
            (
                "a sheet with no headerFooter gets one with its text",
                "",
                [Some("&CReport"), None, None, None, None, None],
                no_flags,
                Some("<headerFooter><oddHeader>&amp;CReport</oddHeader></headerFooter>"),
            ),
            (
                "a footer after the header it did not have, a first header before the first footer",
                "<headerFooter><oddHeader>&amp;CA</oddHeader><firstFooter>&amp;CF</firstFooter></headerFooter>",
                [
                    None,
                    Some("&RPage &P of &N"),
                    None,
                    None,
                    Some("&CFirst"),
                    None,
                ],
                no_flags,
                Some(
                    "<headerFooter><oddHeader>&amp;CA</oddHeader><oddFooter>&amp;RPage &amp;P of &amp;N</oddFooter><firstHeader>&amp;CFirst</firstHeader><firstFooter>&amp;CF</firstFooter></headerFooter>",
                ),
            ),
            (
                "an even header goes between the footer and the first header",
                "<headerFooter><oddFooter>&amp;CA</oddFooter><firstHeader>&amp;CF</firstHeader></headerFooter>",
                [None, None, Some("&CE"), None, None, None],
                no_flags,
                Some(
                    "<headerFooter><oddFooter>&amp;CA</oddFooter><evenHeader>&amp;CE</evenHeader><firstHeader>&amp;CF</firstHeader></headerFooter>",
                ),
            ),
            (
                "a text replaced keeps the attributes",
                r#"<headerFooter differentFirst="1"><oddHeader>&amp;CA</oddHeader></headerFooter>"#,
                [Some("&LB"), None, None, None, None, None],
                no_flags,
                Some(
                    r#"<headerFooter differentFirst="1"><oddHeader>&amp;LB</oddHeader></headerFooter>"#,
                ),
            ),
            (
                "a text as it is changes nothing",
                "<headerFooter><oddHeader>&amp;CA</oddHeader></headerFooter>",
                [Some("&CA"), None, None, None, None, None],
                no_flags,
                Some("<headerFooter><oddHeader>&amp;CA</oddHeader></headerFooter>"),
            ),
            (
                "an empty text removes the element",
                "<headerFooter><oddHeader>&amp;CA</oddHeader><oddFooter>&amp;CB</oddFooter></headerFooter>",
                [Some(""), None, None, None, None, None],
                no_flags,
                Some("<headerFooter><oddFooter>&amp;CB</oddFooter></headerFooter>"),
            ),
            (
                "nothing left after a change: no headerFooter",
                "<headerFooter><oddHeader>&amp;CA</oddHeader></headerFooter>",
                [Some(""), None, None, None, None, None],
                no_flags,
                None,
            ),
            (
                "a text of control characters and a line break",
                "",
                [Some("&CTitle\nsub\u{1}"), None, None, None, None, None],
                no_flags,
                Some("<headerFooter><oddHeader>&amp;CTitle\nsub_x0001_</oddHeader></headerFooter>"),
            ),
            (
                "flags off by default are written 1, on by default 0",
                "",
                none,
                [Some(true), Some(true), Some(false), Some(false)],
                Some(
                    r#"<headerFooter differentOddEven="1" differentFirst="1" scaleWithDoc="0" alignWithMargins="0"/>"#,
                ),
            ),
            (
                "a flag back to its default loses the attribute, and the element when it says nothing",
                r#"<headerFooter differentOddEven="1" scaleWithDoc="0"/>"#,
                none,
                [Some(false), None, Some(true), None],
                None,
            ),
            (
                "a flag already as asked keeps its writing",
                r#"<headerFooter differentFirst="true" scaleWithDoc="false"/>"#,
                none,
                [None, Some(true), Some(false), None],
                Some(r#"<headerFooter differentFirst="true" scaleWithDoc="false"/>"#),
            ),
            (
                "an element that says nothing and is not changed stays",
                "<headerFooter/>",
                none,
                no_flags,
                Some("<headerFooter/>"),
            ),
        ];
        for (case, before, texts, flags, expected) in cases {
            let after = written(set_header_footer(parsed(before), "", texts, flags));
            assert_eq!(after.as_deref(), expected, "{case}");
        }
        let prefixed = set_header_footer(
            None,
            "x",
            [Some("&CA"), None, None, None, None, None],
            [None; 4],
        );
        assert_eq!(
            written(prefixed).as_deref(),
            Some("<x:headerFooter><x:oddHeader>&amp;CA</x:oddHeader></x:headerFooter>")
        );
    }
}
