//! The hyperlinks of a sheet's cells, read and written: an address outside
//! the workbook (a relationship of the sheet, `TargetMode="External"`), a
//! place in it (the `location` attribute), a tooltip and a display text.
//! What the file holds that the model does not (an `xr:uid`, an attribute
//! of a later Excel) stays on the links this library does not replace.

use std::collections::BTreeMap;
use std::sync::Arc;

use oxoffice_opc::Relationships;
use oxoffice_opc::relationship::rel_types as opc_rel_types;
use oxoffice_xlsx_oxml::namespaces::{
    RELATIONSHIPS, is_relationships_namespace, strict, transitional_relationship_type,
};
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element, Node, qualified, xstring};

use crate::cell::Reference;
use crate::{Error, Result, Worksheet, WorksheetMut};

/// The longest tooltip Excel's dialog takes.
const MAX_TOOLTIP: usize = 255;

/// A hyperlink of a sheet: the cells it covers, where it leads, and what it
/// shows.
///
/// A link leads outside the workbook (`target`: a web address, a `mailto:`,
/// a file), to a place in it (`location`: `Sheet2!A1`, `'My Sheet'!B2:C3`, a
/// defined name), or to a place in another file (both).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hyperlink {
    /// The cells the link covers (`B2`, `B2:C2`); ignored when a link is
    /// set, the range given to [`WorksheetMut::set_hyperlink`] is the one
    /// used.
    pub range: String,
    /// The address outside the workbook, as the file stores it (no scheme is
    /// added). A target that starts with `#` is a place of the workbook, and
    /// read and written as a `location`.
    pub target: Option<String>,
    /// The place the link leads to, without a leading `#`.
    pub location: Option<String>,
    /// The text Excel shows when the pointer rests on the cell, 255
    /// characters at most.
    pub tooltip: Option<String>,
    /// The text of the link as the file records it; the cell's own text is
    /// what the sheet shows.
    pub display: Option<String>,
}

impl Hyperlink {
    /// A link to an address outside the workbook.
    pub fn to_target(target: impl Into<String>) -> Self {
        Hyperlink {
            target: Some(target.into()),
            ..Hyperlink::default()
        }
    }

    /// A link to a place of the workbook (`Sheet2!A1`).
    pub fn to_location(location: impl Into<String>) -> Self {
        Hyperlink {
            location: Some(location.into()),
            ..Hyperlink::default()
        }
    }

    /// The link `element` writes, its target read from `relationships`.
    fn read(
        element: &Element,
        relationships: Option<&Relationships>,
    ) -> Option<(CellRange, Hyperlink)> {
        let range = CellRange::parse(&element.tag.get("ref")?)?;
        let target = element
            .tag
            .get_prefixed("id")
            .and_then(|id| relationships?.get_by_id(&id))
            .map(|relationship| relationship.target.clone());
        let location = element.tag.get("location");
        // A place of the workbook a relationship names, as a shape's link is
        // written (and some producers write a cell's).
        let (target, location) = match (target, location) {
            (Some(target), None) if target.starts_with('#') => (None, Some(target[1..].to_owned())),
            other => other,
        };
        let text = |name: &str| {
            element
                .tag
                .get(name)
                .map(|text| xstring::decode(&text).into_owned())
        };
        Some((
            range,
            Hyperlink {
                range: range.to_string(),
                target,
                location,
                tooltip: text("tooltip"),
                display: text("display"),
            },
        ))
    }

    /// What the link leads to as it will be written: a target and a place,
    /// the `#` of a place dropped, or the refusal of a link that leads
    /// nowhere.
    fn destination(&self) -> Result<(Option<String>, Option<String>)> {
        let text = |value: &Option<String>, what: &str| match value {
            Some(text) if text.is_empty() => {
                Err(Error::InvalidArgument(format!("the {what} is not empty")))
            }
            Some(text) if text.chars().any(char::is_control) => Err(Error::InvalidArgument(
                format!("the {what} holds a control character"),
            )),
            _ => Ok(()),
        };
        text(&self.target, "target")?;
        text(&self.location, "location")?;
        let (mut target, mut location) = (self.target.clone(), self.location.clone());
        if let Some(place) = target.as_deref().and_then(|text| text.strip_prefix('#')) {
            if location.is_some() {
                return Err(Error::InvalidArgument(
                    "a target that starts with # is a place of the workbook: give it as the location, not both"
                        .to_owned(),
                ));
            }
            location = Some(place.to_owned());
            target = None;
        }
        if let Some(place) = location.as_deref().and_then(|text| text.strip_prefix('#')) {
            location = Some(place.to_owned());
        }
        if location.as_deref() == Some("") {
            return Err(Error::InvalidArgument(
                "the location is not empty".to_owned(),
            ));
        }
        if target.is_none() && location.is_none() {
            return Err(Error::InvalidArgument(
                "a hyperlink leads somewhere: give a target, a location, or both".to_owned(),
            ));
        }
        if let Some(tooltip) = &self.tooltip
            && tooltip.chars().count() > MAX_TOOLTIP
        {
            return Err(Error::InvalidArgument(format!(
                "a tooltip is at most {MAX_TOOLTIP} characters, not {}",
                tooltip.chars().count()
            )));
        }
        Ok((target, location))
    }
}

/// The sheet a location names (`Sheet2!A1`, `'My Sheet'!A1`), when it names
/// one of this workbook.
fn sheet_of(location: &str) -> Option<String> {
    let Some(quoted) = location.strip_prefix('\'') else {
        let (sheet, _) = location.split_once('!')?;
        return (!sheet.starts_with('[')).then(|| sheet.to_owned());
    };
    let mut name = String::new();
    let mut chars = quoted.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c != '\'' {
            name.push(c);
        } else if matches!(chars.peek(), Some((_, '\''))) {
            name.push('\'');
            chars.next();
        } else {
            return (quoted[at + 1..].starts_with('!') && !name.starts_with('[')).then_some(name);
        }
    }
    None
}

/// The links of a sheet, found by the cell.
#[derive(Clone, Debug, Default)]
pub(crate) struct HyperlinkLookup {
    links: Vec<Arc<Hyperlink>>,
    /// The links over one cell, by that cell.
    cells: BTreeMap<CellRef, usize>,
    /// The links over more than one cell.
    spans: Vec<(CellRange, usize)>,
}

impl HyperlinkLookup {
    fn new(links: Vec<(CellRange, Hyperlink)>) -> Self {
        let mut lookup = HyperlinkLookup::default();
        for (index, (range, link)) in links.into_iter().enumerate() {
            lookup.links.push(Arc::new(link));
            if range.first == range.last {
                // Of two links over one cell, the first is the one Excel follows.
                lookup.cells.entry(range.first).or_insert(index);
            } else {
                lookup.spans.push((range, index));
            }
        }
        lookup
    }

    /// The link over `at`: of several, the first in the file.
    pub(crate) fn find(&self, at: CellRef) -> Option<&Arc<Hyperlink>> {
        if self.links.is_empty() {
            return None;
        }
        let one = self.cells.get(&at).copied();
        let span = self
            .spans
            .iter()
            .find(|(range, _)| range.contains(at))
            .map(|(_, index)| *index);
        let index = match (one, span) {
            (Some(one), Some(span)) => one.min(span),
            (one, span) => one.or(span)?,
        };
        self.links.get(index)
    }
}

impl<'a> Worksheet<'a> {
    /// The links of the sheet as it stands, found by the cell: read once,
    /// and again after an edit of the links. A part that does not read gives
    /// no link.
    pub(crate) fn hyperlink_lookup(&self) -> &'a HyperlinkLookup {
        let entry = self.entry();
        entry.hyperlinks.get_or_init(|| {
            let Ok(Some(container)) = self.root_child("hyperlinks") else {
                return HyperlinkLookup::default();
            };
            let relationships = self.workbook.package.get_part_rels(&entry.part);
            HyperlinkLookup::new(
                container
                    .elements_named("hyperlink")
                    .filter_map(|element| Hyperlink::read(element, relationships))
                    .collect(),
            )
        })
    }

    /// The hyperlinks of the sheet, in the order of the file. A link set on
    /// a cell shows in [`Cell::hyperlink`](crate::Cell::hyperlink).
    pub fn hyperlinks(&self) -> Result<Vec<Hyperlink>> {
        self.require_cells()?;
        Ok(self
            .hyperlink_lookup()
            .links
            .iter()
            .map(|link| Hyperlink::clone(link))
            .collect())
    }
}

/// The prefix `container`, a `hyperlinks` element under a root that declares
/// `root` namespaces, binds to the relationships namespace; one is bound on
/// the element, a prefix neither declares, when it has none.
fn relationships_prefix(
    root: &[(String, String)],
    container: &mut Element,
    strict_workbook: bool,
) -> String {
    let own = container.tag.namespace_declarations();
    let bound = own
        .iter()
        .chain(root)
        .find(|(prefix, uri)| !prefix.is_empty() && is_relationships_namespace(uri));
    if let Some((prefix, _)) = bound {
        return prefix.clone();
    }
    let prefix = std::iter::once("r".to_owned())
        .chain((1..).map(|number| format!("r{number}")))
        .find(|prefix| {
            !own.iter()
                .chain(root)
                .any(|(declared, _)| declared == prefix)
        })
        .expect("a prefix is free");
    let namespace = if strict_workbook {
        strict(RELATIONSHIPS)
    } else {
        RELATIONSHIPS
    };
    container
        .tag
        .set(&format!("xmlns:{prefix}"), Some(namespace));
    prefix
}

/// Whether a `hyperlink` element leads outside the workbook through a
/// relationship: its `location` is then a place of the other file, and no
/// change of this workbook's sheets or grid is a reason to rewrite it.
pub(crate) fn leads_outside(link: &oxoffice_xlsx_oxml::Tag) -> bool {
    link.get_prefixed("id").is_some()
}

/// The cells a hyperlink is set on: one cell or a rectangle.
fn link_range(text: &str) -> Result<CellRange> {
    match Reference::parse(text)? {
        Reference::Cell(cell) => Ok(CellRange::new(cell, cell)),
        Reference::Range(range) => Ok(range),
        _ => Err(Error::InvalidArgument(format!(
            "a hyperlink is set on a cell or a rectangle of cells, not on {text}"
        ))),
    }
}

/// The range a `hyperlink` element covers, when it names one.
fn covered(node: &Node) -> Option<(&Element, CellRange)> {
    let Node::Element(element) = node else {
        return None;
    };
    if !element.tag.is("hyperlink") {
        return None;
    }
    let range = CellRange::parse(&element.tag.get("ref")?)?;
    Some((element, range))
}

impl WorksheetMut<'_> {
    /// Makes `link` the hyperlink of the cells of `range` (a cell, or a
    /// rectangle such as a merged area): a link on exactly those cells is
    /// replaced; one that shares only some of them is refused (remove it
    /// first, with the range [`Worksheet::hyperlinks`] gives).
    ///
    /// An address outside the workbook is written as a relationship of the
    /// sheet, one a replaced or removed link leaves is removed; a place of
    /// the workbook as the `location` of the link. The cells' values and
    /// styles stay as they are: give them the text and the look of a link
    /// with [`WorksheetMut::set_value`] and [`WorksheetMut::set_style`].
    ///
    /// Refused, with nothing changed: a link that leads nowhere, an empty
    /// target or location, a control character, a place of this workbook that names a
    /// sheet it lacks, a tooltip over 255 characters.
    pub fn set_hyperlink(&mut self, range: &str, link: Hyperlink) -> Result<()> {
        self.require_worksheet("hyperlinks")?;
        let at = link_range(range)?;
        let (target, location) = link.destination()?;
        // A place in another file names that file's sheets, not this one's.
        if target.is_none()
            && let Some(location) = &location
            && let Some(sheet) = sheet_of(location)
            && self.workbook.sheet(&sheet).is_none()
        {
            return Err(Error::Refused(format!(
                "the location {location} names {sheet:?}, which is not a sheet of the workbook"
            )));
        }
        let before = self.child("hyperlinks")?;
        let (prefix, root_namespaces) = {
            let (_, index) = self.read().index()?;
            (
                index.prefix.clone().unwrap_or_default(),
                index.root_tag.namespace_declarations(),
            )
        };
        let mut container = before
            .clone()
            .unwrap_or_else(|| Element::new(&qualified(&prefix, "hyperlinks")));
        let part = self.read().entry().part.clone();

        let mut kept: Vec<Node> = Vec::new();
        let (mut slot, mut released) = (None, Vec::new());
        for node in std::mem::take(&mut container.children) {
            if let Some((existing, other)) = covered(&node) {
                if other == at {
                    released.extend(existing.tag.get_prefixed("id"));
                    slot.get_or_insert(kept.len());
                    continue;
                }
                if other.intersects(&at) {
                    return Err(Error::Refused(format!(
                        "{range} shares cells with the hyperlink of {other}: remove it first, or set a link on exactly that range"
                    )));
                }
            }
            kept.push(node);
        }

        // The relationship of an address outside the workbook: the replaced
        // link's own when it holds the same address, else a new one.
        let id = match &target {
            None => None,
            Some(address) => {
                let package = &mut self.workbook.package;
                let same = package.get_part_rels(&part).and_then(|relationships| {
                    released.iter().find(|id| {
                        relationships.get_by_id(id).is_some_and(|relationship| {
                            relationship.target == *address
                                && transitional_relationship_type(&relationship.rel_type)
                                    == opc_rel_types::HYPERLINK
                        })
                    })
                });
                match same.cloned() {
                    Some(id) => {
                        released.retain(|released| *released != id);
                        Some(id)
                    }
                    None => Some(add_external_relationship(
                        package,
                        &part,
                        self.workbook.workbook.is_strict(),
                        address,
                    )),
                }
            }
        };

        let mut element = Element::new(&qualified(&prefix, "hyperlink"));
        element.tag.set("ref", Some(&at.to_string()));
        if let Some(id) = &id {
            let r = relationships_prefix(
                &root_namespaces,
                &mut container,
                self.workbook.workbook.is_strict(),
            );
            element.tag.set(&format!("{r}:id"), Some(id));
        }
        if let Some(location) = &location {
            element.tag.set("location", Some(location));
        }
        for (name, text) in [("tooltip", &link.tooltip), ("display", &link.display)] {
            if let Some(text) = text {
                element.tag.set(name, Some(&xstring::encode(text)));
            }
        }
        kept.insert(slot.unwrap_or(kept.len()), Node::Element(element));
        container.children = kept;

        self.stage_links(&part, before, Some(container), &released);
        Ok(())
    }

    /// Removes the hyperlinks that lie within the cells of `range`, each with
    /// the relationship only it used. A link that reaches beyond `range` is
    /// refused, with nothing changed: name its whole range.
    pub fn remove_hyperlink(&mut self, range: &str) -> Result<()> {
        self.require_worksheet("hyperlinks")?;
        let at = link_range(range)?;
        let before = self.child("hyperlinks")?;
        let part = self.read().entry().part.clone();
        let Some(mut container) = before.clone() else {
            return Err(Error::InvalidArgument(format!(
                "no hyperlink is set on {range}"
            )));
        };
        let (mut kept, mut released, mut removed) = (Vec::new(), Vec::new(), 0);
        for node in std::mem::take(&mut container.children) {
            if let Some((existing, other)) = covered(&node) {
                if at.contains(other.first) && at.contains(other.last) {
                    released.extend(existing.tag.get_prefixed("id"));
                    removed += 1;
                    continue;
                }
                if other.intersects(&at) {
                    return Err(Error::Refused(format!(
                        "{range} is part of the hyperlink of {other}: remove the link with its whole range"
                    )));
                }
            }
            kept.push(node);
        }
        if removed == 0 {
            return Err(Error::InvalidArgument(format!(
                "no hyperlink is set on {range}"
            )));
        }
        container.children = kept;
        let empty = container.elements().next().is_none();
        let after = (!empty).then_some(container);
        self.stage_links(&part, before, after, &released);
        Ok(())
    }

    /// Stages the `hyperlinks` element as `after`, forgets the links read,
    /// and removes the relationships `released` that no link of `after` names
    /// any more.
    fn stage_links(
        &mut self,
        part: &str,
        before: Option<Element>,
        after: Option<Element>,
        released: &[String],
    ) {
        let used: Vec<String> = after
            .iter()
            .flat_map(|container| container.elements_named("hyperlink"))
            .filter_map(|link| link.tag.get_prefixed("id"))
            .collect();
        self.stage_child("hyperlinks", &before, after);
        self.workbook.sheets[self.position].hyperlinks = Default::default();
        self.drop_relationships(part, released, &used);
    }

    /// The ids of the relationships the sheet's links name.
    pub(crate) fn linked_relationships(&self) -> Vec<String> {
        let links = self.child("hyperlinks").ok().flatten();
        links
            .iter()
            .flat_map(|container| container.elements_named("hyperlink"))
            .filter_map(|link| link.tag.get_prefixed("id"))
            .collect()
    }

    /// Removes the relationships among `before`, the ids the links named
    /// before an edit (deleted rows), that no link names now.
    pub(crate) fn release_relationships(&mut self, before: Vec<String>) {
        if before.is_empty() {
            return;
        }
        let used = self.linked_relationships();
        let part = self.read().entry().part.clone();
        self.drop_relationships(&part, &before, &used);
    }

    /// Removes the hyperlink relationships `released` of `part` that `used`
    /// does not name, and the relationships part when none is left.
    fn drop_relationships(&mut self, part: &str, released: &[String], used: &[String]) {
        let package = &mut self.workbook.package;
        for id in released.iter().filter(|id| !used.contains(id)) {
            package.remove_relationships_where(part, |relationship| {
                relationship.id == *id
                    && transitional_relationship_type(&relationship.rel_type)
                        == opc_rel_types::HYPERLINK
            });
        }
        if package
            .get_part_rels(part)
            .is_some_and(|relationships| relationships.items.is_empty())
        {
            package.remove_part_rels(part);
        }
    }
}

/// A relationship of `owner` to an address outside the package, its id.
fn add_external_relationship(
    package: &mut oxoffice_opc::OpcPackage,
    owner: &str,
    strict_types: bool,
    target: &str,
) -> String {
    let rel_type = if strict_types {
        strict(opc_rel_types::HYPERLINK)
    } else {
        opc_rel_types::HYPERLINK
    };
    let relationships = package.get_or_create_part_rels(owner);
    // A relationships part made now starts its ids at `rId0`.
    if relationships.items.is_empty() {
        relationships.add_with_id("rId1", rel_type, target);
        if let Some(made) = relationships.items.last_mut() {
            made.target_mode = Some("External".to_owned());
        }
        "rId1".to_owned()
    } else {
        relationships.add_external(rel_type, target)
    }
}
