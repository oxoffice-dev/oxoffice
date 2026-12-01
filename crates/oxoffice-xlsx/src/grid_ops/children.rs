//! The children of a sheet's root when rows or columns change: the
//! dimension, merges, filter, validations, conditional formats (split where
//! Excel splits them), links, breaks, panes, column spans and the extension
//! list.
//!
//! From the answers of Excel (Q28 to Q34): a merge cut to one cell goes, a
//! filter whose header row is deleted goes with its name, a conditional
//! format or validation grows when rows are inserted right after it (the
//! new rows copy its format) and is cut into several rules where its
//! relative formulas no longer read the same cells, a frozen pane grows
//! with rows inserted above its edge and keeps at least one row or column,
//! a break goes with the row it is above.

use std::cell::Cell;
use std::ops::Range;

use oxoffice_xlsx_formula::{AreaRule, Change, Order, ReadGroup, read_groups, rewrite};
use oxoffice_xlsx_oxml::reference::{CellRange, CellRef};
use oxoffice_xlsx_oxml::worksheet::{SheetIndex, delete_column_spans, insert_column_spans};
use oxoffice_xlsx_oxml::{Element, Node};

use super::Ctx;
use super::sheet::Extra;
use super::tables::{remap_filter_columns, sort_state};
use crate::sheet_ops::Stop;

/// `(part, element, attribute)` of the holders of `holders.toml` the
/// children of a sheet's root handle.
#[cfg(test)]
pub(super) const HOLDERS: [(&str, &str, Option<&str>); 26] = [
    ("worksheet", "formula", None),
    ("worksheet", "formula1", None),
    ("worksheet", "formula2", None),
    ("worksheet", "cfvo", Some("val")),
    ("worksheet", "hyperlink", Some("location")),
    ("worksheet", "hyperlink", Some("ref")),
    ("worksheet", "controlPr", Some("linkedCell")),
    ("worksheet", "controlPr", Some("listFillRange")),
    ("worksheet", "dataRef", Some("ref")),
    ("worksheet", "dimension", Some("ref")),
    ("worksheet", "mergeCell", Some("ref")),
    ("worksheet", "autoFilter", Some("ref")),
    ("worksheet", "sortState", Some("ref")),
    ("worksheet", "sortCondition", Some("ref")),
    ("worksheet", "conditionalFormatting", Some("sqref")),
    ("worksheet", "dataValidation", Some("sqref")),
    ("worksheet", "sqref", None),
    ("worksheet", "ignoredError", Some("sqref")),
    ("worksheet", "protectedRange", Some("sqref")),
    ("worksheet", "cellWatch", Some("r")),
    ("worksheet", "pane", Some("topLeftCell")),
    ("worksheet", "col", Some("min")),
    ("worksheet", "col", Some("max")),
    ("worksheet", "pane", Some("xSplit")),
    ("worksheet", "pane", Some("ySplit")),
    ("worksheet", "brk", Some("id")),
];

/// A rule after a change: its ranges and its formulas.
type Rule = (String, Vec<String>);

/// What a handler makes of a child.
enum Child {
    Keep,
    Remove,
    Replace(Vec<Element>),
}

pub(super) struct Kids<'a> {
    ctx: &'a Ctx<'a>,
    home: &'a str,
    target: bool,
    bytes: &'a [u8],
    index: &'a SheetIndex,
    extra: &'a Extra,
    column_styles: Vec<(u32, u32, u32)>,
    default_width: f64,
    /// The `cols` element after the change, when the change is of columns.
    new_cols: Option<Element>,
    filter_removed: bool,
    /// The rows a removed filter shows again (0-based, both ends included).
    unhide: Option<(u32, u32)>,
    /// The priority the next rule a split adds takes.
    next_priority: Cell<u32>,
}

fn child_bytes<'b>(bytes: &'b [u8], index: &SheetIndex, name: &str) -> Option<&'b [u8]> {
    index.child(name).map(|child| &bytes[child.range.clone()])
}

/// The spans of `cols` that have a style.
pub(super) fn styles_of(cols: &Element) -> Vec<(u32, u32, u32)> {
    cols.elements_named("col")
        .filter_map(|col| {
            let style = col.tag.u32("style").filter(|style| *style != 0)?;
            Some((col.tag.u32("min")? - 1, col.tag.u32("max")? - 1, style))
        })
        .collect()
}

/// The highest `priority` of the rules under `element`.
fn max_priority(element: &Element) -> u32 {
    let own = element.tag.u32("priority").unwrap_or(0);
    element
        .elements()
        .map(max_priority)
        .fold(own, |highest, next| highest.max(next))
}

impl<'a> Kids<'a> {
    pub(super) fn new(
        ctx: &'a Ctx<'a>,
        home: &'a str,
        target: bool,
        bytes: &'a [u8],
        index: &'a SheetIndex,
        extra: &'a Extra,
    ) -> Result<Self, Stop> {
        let mut kids = Kids {
            ctx,
            home,
            target,
            bytes,
            index,
            extra,
            column_styles: Vec::new(),
            default_width: 9.140_625,
            new_cols: None,
            filter_removed: false,
            unhide: None,
            next_priority: Cell::new(1),
        };
        if !target {
            return Ok(kids);
        }
        if let Some(format) = child_bytes(bytes, index, "sheetFormatPr") {
            let format = Element::parse(format)?;
            if let Some(width) = format.tag.f64("defaultColWidth") {
                kids.default_width = width;
            }
        }
        if let Some(cols) = child_bytes(bytes, index, "cols") {
            let cols = Element::parse(cols)?;
            kids.column_styles = styles_of(&cols);
            if !ctx.rows() {
                let grid = &ctx.grid;
                kids.new_cols = Some(if grid.insert {
                    insert_column_spans(cols, grid.at, grid.count, kids.default_width)
                } else {
                    delete_column_spans(cols, grid.at, grid.count)
                });
            }
        }
        let mut highest = 0;
        for child in &index.children {
            if matches!(child.name.as_str(), "conditionalFormatting" | "extLst") {
                highest = highest.max(max_priority(&Element::parse(&bytes[child.range.clone()])?));
            }
        }
        kids.next_priority.set(highest + 1);
        if let Some(filter) = child_bytes(bytes, index, "autoFilter") {
            let mut filter = Element::parse(filter)?;
            kids.filter_removed = !kids.filter(&mut filter)?;
            if kids.filter_removed
                && ctx.rows()
                && let Some(range) = filter.tag.get("ref").as_deref().and_then(CellRange::parse)
            {
                kids.unhide = Some((range.first.row + 1, range.last.row));
            }
        }
        Ok(kids)
    }

    pub(super) fn column_styles(&self) -> Vec<(u32, u32, u32)> {
        self.column_styles.clone()
    }

    pub(super) fn unhide(&self) -> Option<(u32, u32)> {
        self.unhide
    }

    pub(super) fn filter_removed(&self) -> bool {
        self.filter_removed
    }

    fn fresh_priority(&self) -> u32 {
        let next = self.next_priority.get();
        self.next_priority.set(next + 1);
        next
    }

    // ---- the children, one by one

    /// Every child of the root but the rows, rewritten into `edits`.
    pub(super) fn apply(
        &self,
        edits: &mut Vec<(Range<usize>, Vec<u8>)>,
        added: Option<CellRange>,
        removed_level: u32,
    ) -> Result<(), Stop> {
        for child in &self.index.children {
            if child.name == "sheetData" {
                continue;
            }
            let source = &self.bytes[child.range.clone()];
            let name = child.name.as_str();
            let out = match name {
                "dimension" if self.target => self.dimension(source, added)?,
                "sheetPr" if self.target && self.filter_removed => {
                    let mut element = Element::parse(source)?;
                    element.tag.set("filterMode", None);
                    changed(source, vec![element])?
                }
                "sheetFormatPr" if self.target => self.format(source, removed_level)?,
                "cols" if self.target => match &self.new_cols {
                    Some(cols) => changed(source, vec![cols.clone()])?,
                    None => Child::Keep,
                },
                "controls" | "oleObjects" if self.target => {
                    return Err(self.ctx.refusal(format_args!(
                        "the sheet holds {} that this library does not move",
                        if name == "controls" {
                            "form controls"
                        } else {
                            "embedded objects"
                        }
                    )));
                }
                "legacyDrawing" if self.target && self.extra.legacy_removed => Child::Remove,
                "conditionalFormatting" => self.conditional_formatting(source)?,
                "dataValidations" => self.simple(source, Self::validations)?,
                "extLst" => self.simple(source, Self::extensions)?,
                "hyperlinks" => self.simple(source, Self::hyperlinks)?,
                "controls" => self.simple(source, Self::control_formulas)?,
                "dataConsolidate" => self.simple(source, Self::consolidate)?,
                _ if !self.target => Child::Keep,
                "sheetViews" => self.simple(source, Self::views)?,
                "autoFilter" => self.simple(source, Self::filter)?,
                "sortState" => self.simple(source, Self::sort)?,
                "mergeCells" => self.simple(source, Self::merges)?,
                "rowBreaks" | "colBreaks" => self.simple(source, Self::breaks)?,
                "ignoredErrors" => self.simple(source, Self::ignored)?,
                "protectedRanges" => self.simple(source, Self::protected)?,
                "cellWatches" => self.simple(source, Self::watches)?,
                "customSheetViews" => self.simple(source, Self::custom_views)?,
                "tableParts" => self.simple(source, Self::table_parts)?,
                _ => Child::Keep,
            };
            match out {
                Child::Keep => {}
                Child::Remove => edits.push((child.range.clone(), Vec::new())),
                Child::Replace(elements) => {
                    let mut written = Vec::new();
                    for element in &elements {
                        element.write(&mut written);
                    }
                    edits.push((child.range.clone(), written));
                }
            }
        }
        Ok(())
    }

    /// A child read as an element, `handler` run on it: kept when it came
    /// out as it went in.
    fn simple(
        &self,
        source: &[u8],
        handler: fn(&Self, &mut Element) -> Result<bool, Stop>,
    ) -> Result<Child, Stop> {
        let original = Element::parse(source)?;
        let mut element = original.clone();
        if !handler(self, &mut element)? {
            return Ok(Child::Remove);
        }
        Ok(if element == original {
            Child::Keep
        } else {
            Child::Replace(vec![element])
        })
    }

    fn dimension(&self, source: &[u8], added: Option<CellRange>) -> Result<Child, Stop> {
        let mut element = Element::parse(source)?;
        let Some(reference) = element.tag.get("ref") else {
            return Ok(Child::Keep);
        };
        let new = self.ctx.area(self.home, &reference, AreaRule::Plain);
        let mut range = if new.text.is_empty() {
            None
        } else {
            CellRange::parse(&new.text)
        };
        if range.is_none() && !new.text.is_empty() {
            return Ok(Child::Keep);
        }
        if let Some(added) = added {
            range = Some(match range {
                Some(range) => crate::write::union(range, added),
                None => added,
            });
        }
        let text = range.map_or_else(
            || "A1".to_owned(),
            |range| {
                if range.first == range.last {
                    range.first.to_string()
                } else {
                    range.to_string()
                }
            },
        );
        if text == reference {
            return Ok(Child::Keep);
        }
        element.tag.set("ref", Some(&text));
        Ok(Child::Replace(vec![element]))
    }

    /// `outlineLevelRow` and `outlineLevelCol` follow what is left.
    fn format(&self, source: &[u8], removed_level: u32) -> Result<Child, Stop> {
        let mut element = Element::parse(source)?;
        let mut touched = false;
        if self.ctx.rows()
            && !self.ctx.grid.insert
            && let Some(level) = element.tag.u32("outlineLevelRow")
            && level > 0
            && removed_level >= level
        {
            let mut highest = 0;
            for span in &self.index.rows {
                if self.ctx.grid.point(span.row).is_some() {
                    highest =
                        highest.max(super::sheet::level_of_row(&self.bytes[span.range.clone()]));
                }
            }
            element.tag.set(
                "outlineLevelRow",
                (highest > 0).then(|| highest.to_string()).as_deref(),
            );
            touched = true;
        }
        if let Some(cols) = &self.new_cols
            && element.tag.u32("outlineLevelCol").is_some()
        {
            let highest = cols
                .elements_named("col")
                .filter_map(|col| col.tag.u32("outlineLevel"))
                .max()
                .unwrap_or(0);
            element.tag.set(
                "outlineLevelCol",
                (highest > 0).then(|| highest.to_string()).as_deref(),
            );
            touched = true;
        }
        if touched {
            changed(source, vec![element])
        } else {
            Ok(Child::Keep)
        }
    }

    // ---- areas and cells

    fn area_of(&self, element: &mut Element, attribute: &str, rule: AreaRule) -> bool {
        let Some(text) = element.tag.get(attribute) else {
            return true;
        };
        let new = self.ctx.area(self.home, &text, rule);
        if new.text.is_empty() {
            return false;
        }
        if new.changed {
            element.tag.set(attribute, Some(&new.text));
        }
        true
    }

    /// The elements named `name` among the children of `element`, each kept
    /// when `keep` says so; whether any is left.
    fn retain(
        element: &mut Element,
        name: &str,
        mut keep: impl FnMut(&mut Element) -> bool,
    ) -> bool {
        element.children.retain_mut(|node| match node {
            Node::Element(child) if child.tag.is(name) => keep(child),
            _ => true,
        });
        element.elements_named(name).next().is_some()
    }

    fn merges(&self, element: &mut Element) -> Result<bool, Stop> {
        let kept = Self::retain(element, "mergeCell", |merge| {
            if !self.area_of(merge, "ref", AreaRule::Plain) {
                return false;
            }
            // A merge reduced to one cell is no merge.
            merge
                .tag
                .get("ref")
                .as_deref()
                .and_then(CellRange::parse)
                .is_none_or(|range| range.first != range.last)
        });
        if !kept {
            return Ok(false);
        }
        let count = element.elements_named("mergeCell").count();
        element.tag.set("count", Some(&count.to_string()));
        Ok(true)
    }

    /// The autoFilter: gone when its header row (or all its columns) is
    /// deleted, its columns' indexes followed.
    fn filter(&self, element: &mut Element) -> Result<bool, Stop> {
        let grid = &self.ctx.grid;
        let Some(reference) = element.tag.get("ref") else {
            return Ok(true);
        };
        let Some(range) = CellRange::parse(&reference) else {
            return Ok(true);
        };
        if self.ctx.rows()
            && !grid.insert
            && (grid.at..grid.at + grid.count).contains(&range.first.row)
        {
            return Ok(false);
        }
        if !self.area_of(element, "ref", AreaRule::Plain) {
            return Ok(false);
        }
        if !self.ctx.rows() {
            let new_first = element
                .tag
                .get("ref")
                .as_deref()
                .and_then(CellRange::parse)
                .map_or(range.first.column, |new| new.first.column);
            remap_filter_columns(element, grid, range.first.column, new_first);
        }
        element.children.retain_mut(|node| match node {
            Node::Element(state) if state.tag.is("sortState") => {
                sort_state(state, self.ctx, self.home)
            }
            _ => true,
        });
        Ok(true)
    }

    fn sort(&self, element: &mut Element) -> Result<bool, Stop> {
        Ok(sort_state(element, self.ctx, self.home))
    }

    fn breaks(&self, element: &mut Element) -> Result<bool, Stop> {
        let own = (element.tag.is("rowBreaks")) == self.ctx.rows();
        if !own {
            return Ok(true);
        }
        let grid = &self.ctx.grid;
        let kept = Self::retain(element, "brk", |brk| {
            let Some(id) = brk.tag.u32("id") else {
                return true;
            };
            match grid.point(id) {
                Some(new) => {
                    if new != id {
                        brk.tag.set("id", Some(&new.to_string()));
                    }
                    true
                }
                None => false,
            }
        });
        if !kept {
            return Ok(false);
        }
        let count = element.elements_named("brk").count();
        let manual = element
            .elements_named("brk")
            .filter(|brk| brk.tag.bool("man").unwrap_or(false))
            .count();
        element.tag.set("count", Some(&count.to_string()));
        if element.tag.get("manualBreakCount").is_some() {
            element
                .tag
                .set("manualBreakCount", Some(&manual.to_string()));
        }
        Ok(true)
    }

    fn ignored(&self, element: &mut Element) -> Result<bool, Stop> {
        Ok(Self::retain(element, "ignoredError", |error| {
            self.area_of(error, "sqref", AreaRule::Plain)
        }))
    }

    fn protected(&self, element: &mut Element) -> Result<bool, Stop> {
        Ok(Self::retain(element, "protectedRange", |range| {
            self.area_of(range, "sqref", AreaRule::Plain)
        }))
    }

    fn watches(&self, element: &mut Element) -> Result<bool, Stop> {
        Ok(Self::retain(element, "cellWatch", |watch| {
            self.area_of(watch, "r", AreaRule::Plain)
        }))
    }

    fn consolidate(&self, element: &mut Element) -> Result<bool, Stop> {
        let ctx = self.ctx;
        for node in &mut element.children {
            let Node::Element(references) = node else {
                continue;
            };
            for reference in &mut references.children {
                let Node::Element(reference) = reference else {
                    continue;
                };
                if !reference.tag.is("dataRef") {
                    continue;
                }
                let sheet = reference.tag.get("sheet");
                let names = match &sheet {
                    Some(sheet) => ctx.on_sheet(sheet),
                    None => ctx.on_sheet(self.home),
                };
                if names && reference.tag.get("name").is_none() {
                    let Some(text) = reference.tag.get("ref") else {
                        continue;
                    };
                    let new = ctx.area(ctx.sheet(), &text, AreaRule::Plain);
                    if new.text.is_empty() {
                        return Err(ctx.refusal(format_args!(
                            "a data consolidation reads {text}, which it deletes"
                        )));
                    }
                    if new.changed {
                        reference.tag.set("ref", Some(&new.text));
                    }
                }
            }
        }
        Ok(true)
    }

    fn table_parts(&self, element: &mut Element) -> Result<bool, Stop> {
        let removed = &self.extra.removed_tables;
        if removed.is_empty() {
            return Ok(true);
        }
        let kept = Self::retain(element, "tablePart", |part| {
            part.tag
                .get_prefixed("id")
                .is_none_or(|id| !removed.contains(&id))
        });
        if !kept {
            return Ok(false);
        }
        let count = element.elements_named("tablePart").count();
        element.tag.set("count", Some(&count.to_string()));
        Ok(true)
    }

    fn hyperlinks(&self, element: &mut Element) -> Result<bool, Stop> {
        let mut stop = None;
        let kept = Self::retain(element, "hyperlink", |link| {
            if self.target && !self.area_of(link, "ref", AreaRule::Plain) {
                return false;
            }
            // A link to another file keeps its `location`: it is a place there.
            if !crate::hyperlinks::leads_outside(&link.tag)
                && let Some(location) = link.tag.get("location")
            {
                match self.ctx.formula(self.home, &location) {
                    Ok(Some(new)) => link.tag.set("location", Some(&new)),
                    Ok(None) => {}
                    Err(error) => stop = Some(error),
                }
            }
            true
        });
        match stop {
            Some(stop) => Err(stop),
            None => Ok(kept),
        }
    }

    fn control_formulas(&self, element: &mut Element) -> Result<bool, Stop> {
        fn walk(kids: &Kids<'_>, element: &mut Element) -> Result<(), Stop> {
            if element.tag.is("controlPr") {
                for attribute in ["linkedCell", "listFillRange"] {
                    if let Some(text) = element.tag.get(attribute)
                        && let Some(new) = kids.ctx.formula(kids.home, &text)?
                    {
                        element.tag.set(attribute, Some(&new));
                    }
                }
            }
            for node in &mut element.children {
                if let Node::Element(child) = node {
                    walk(kids, child)?;
                }
            }
            Ok(())
        }
        walk(self, element)?;
        Ok(true)
    }

    // ---- views

    fn pane(&self, pane: &mut Element) {
        let frozen = matches!(
            pane.tag.get("state").as_deref(),
            Some("frozen" | "frozenSplit")
        );
        if !frozen {
            return;
        }
        let grid = &self.ctx.grid;
        let key = if self.ctx.rows() { "ySplit" } else { "xSplit" };
        let Some(split) = pane.tag.u32(key).filter(|split| *split > 0) else {
            return;
        };
        let new_split = if grid.insert {
            if grid.at < split {
                split + grid.count
            } else {
                split
            }
        } else {
            let end = grid.at + grid.count;
            let overlap = end.min(split).saturating_sub(grid.at.min(split));
            (split - overlap).max(1)
        };
        if let Some(top_left) = pane.tag.get("topLeftCell")
            && let Some(cell) = CellRef::parse(&top_left)
        {
            let axis = if self.ctx.rows() {
                cell.row
            } else {
                cell.column
            };
            // A pane scrolled to its edge stays at it.
            let moved = if axis == split {
                new_split
            } else {
                grid.point(axis).unwrap_or(grid.at)
            };
            let new = if self.ctx.rows() {
                CellRef::new(moved, cell.column)
            } else {
                CellRef::new(cell.row, moved)
            };
            pane.tag.set("topLeftCell", Some(&new.to_string()));
        }
        if new_split != split {
            pane.tag.set(key, Some(&new_split.to_string()));
        }
    }

    fn views(&self, element: &mut Element) -> Result<bool, Stop> {
        for node in &mut element.children {
            let Node::Element(view) = node else { continue };
            for inner in &mut view.children {
                if let Node::Element(pane) = inner
                    && pane.tag.is("pane")
                {
                    self.pane(pane);
                }
            }
        }
        Ok(true)
    }

    fn custom_views(&self, element: &mut Element) -> Result<bool, Stop> {
        for node in &mut element.children {
            let Node::Element(view) = node else { continue };
            view.children.retain_mut(|inner| {
                let Node::Element(inner) = inner else {
                    return true;
                };
                match inner.tag.local_name().as_str() {
                    "pane" => {
                        self.pane(inner);
                        true
                    }
                    "autoFilter" => self.filter(inner).unwrap_or(true),
                    "rowBreaks" | "colBreaks" => self.breaks(inner).unwrap_or(true),
                    _ => true,
                }
            });
        }
        Ok(true)
    }

    // ---- formulas, validations, conditional formats

    /// Calls `edit` with the text of each formula under `element`, and sets
    /// what it gives back: the text of `formula`, `formula1`, `formula2`
    /// and the `f` of an extension, and the `val` of a `cfvo` of a formula.
    /// An extension writes the formula of `x14:formula1` (and the value of
    /// an `x14:cfvo`) in an `xm:f` inside it: the element that has children
    /// is searched, its own text is not the formula.
    pub(super) fn visit_formulas(
        element: &mut Element,
        edit: &mut dyn FnMut(&str) -> Result<Option<String>, Stop>,
    ) -> Result<(), Stop> {
        let local = element.tag.local_name();
        if matches!(local.as_str(), "formula" | "formula1" | "formula2" | "f")
            && element.elements().next().is_none()
        {
            let text = element.text();
            if let Some(new) = edit(&text)? {
                element.children = vec![Node::Text(new)];
            }
            return Ok(());
        }
        if local == "cfvo"
            && element.tag.get("type").as_deref() == Some("formula")
            && let Some(text) = element.tag.get("val")
        {
            if let Some(new) = edit(&text)? {
                element.tag.set("val", Some(&new));
            }
            return Ok(());
        }
        for node in &mut element.children {
            if let Node::Element(child) = node {
                Self::visit_formulas(child, edit)?;
            }
        }
        Ok(())
    }

    fn formulas_of(element: &mut Element) -> Vec<String> {
        let mut found = Vec::new();
        let _ = Self::visit_formulas(element, &mut |text| {
            found.push(text.to_owned());
            Ok(None)
        });
        found
    }

    fn set_formulas(element: &mut Element, texts: &[String]) {
        let mut next = 0;
        let _ = Self::visit_formulas(element, &mut |_| {
            let new = texts.get(next).cloned();
            next += 1;
            Ok(new)
        });
    }

    /// The rule `element`, with its range at `sqref_of` (an attribute or a
    /// child) as `sqref` text, cut into one or several rules by how its
    /// formulas read.
    fn rules(
        &self,
        element: &Element,
        sqref: &str,
        splittable: bool,
    ) -> Result<Option<Vec<Rule>>, Stop> {
        let ctx = self.ctx;
        let grid = &ctx.grid;
        let mut probe = element.clone();
        let formulas = Self::formulas_of(&mut probe);
        let ranges: Option<Vec<CellRange>> = sqref
            .split_whitespace()
            .map(CellRange::parse)
            .collect::<Option<Vec<_>>>();
        let plain = |this: &Self| -> Result<Option<Vec<Rule>>, Stop> {
            let new = ctx.area(this.home, sqref, AreaRule::Formats);
            if new.text.is_empty() {
                return Ok(None);
            }
            let mut texts = Vec::new();
            for formula in &formulas {
                texts.push(
                    ctx.formula(this.home, formula)?
                        .unwrap_or_else(|| formula.clone()),
                );
            }
            Ok(Some(vec![(new.text, texts)]))
        };
        let Some(ranges) = ranges.filter(|ranges| !ranges.is_empty()) else {
            return plain(self);
        };
        if formulas.is_empty() {
            return plain(self);
        }
        let rows = ctx.rows();
        let axis = |cell: CellRef| if rows { cell.row } else { cell.column };
        let base = (
            ranges
                .iter()
                .map(|range| range.first.row)
                .min()
                .unwrap_or(0),
            ranges
                .iter()
                .map(|range| range.first.column)
                .min()
                .unwrap_or(0),
        );
        let low = ranges
            .iter()
            .map(|range| axis(range.first))
            .min()
            .unwrap_or(0);
        let high = ranges
            .iter()
            .map(|range| axis(range.last))
            .max()
            .unwrap_or(0);
        let refs: Vec<&str> = formulas.iter().map(String::as_str).collect();
        let Some(groups) = read_groups(
            &refs,
            base,
            self.home,
            &ctx.changes[0],
            low,
            high,
            self.target,
        ) else {
            return Err(ctx.refusal("a conditional format or validation formula cannot be read"));
        };
        if groups.len() > 1 && !splittable {
            return Err(ctx.refusal(
                "a rule of the extension list would need to be cut in two, which this library does not do",
            ));
        }
        let mut out: Vec<(u32, String, Vec<String>)> = Vec::new();
        for group in &groups {
            let Some((text, texts, position)) = self.group_rule(group, &ranges, base, &formulas)?
            else {
                continue;
            };
            out.push((position, text, texts));
        }
        // The cells that moved keep the rule in place, the others follow.
        out.sort_by_key(|(position, _, _)| std::cmp::Reverse(*position));
        let _ = grid;
        Ok((!out.is_empty()).then(|| {
            out.into_iter()
                .map(|(_, text, texts)| (text, texts))
                .collect()
        }))
    }

    /// One group of cells: its ranges after the change, its formulas
    /// written for its first cell, and where it is.
    fn group_rule(
        &self,
        group: &ReadGroup,
        ranges: &[CellRange],
        base: (u32, u32),
        formulas: &[String],
    ) -> Result<Option<(String, Vec<String>, u32)>, Stop> {
        let ctx = self.ctx;
        let grid = &ctx.grid;
        let rows = ctx.rows();
        let mut pieces: Vec<CellRange> = Vec::new();
        for range in ranges {
            let (first, last) = if rows {
                (range.first.row, range.last.row)
            } else {
                (range.first.column, range.last.column)
            };
            for &(from, to) in &group.spans {
                let (low, high) = (first.max(from), last.min(to));
                if low > high {
                    continue;
                }
                pieces.push(if rows {
                    CellRange::new(
                        CellRef::new(low, range.first.column),
                        CellRef::new(high, range.last.column),
                    )
                } else {
                    CellRange::new(
                        CellRef::new(range.first.row, low),
                        CellRef::new(range.last.row, high),
                    )
                });
            }
        }
        if pieces.is_empty() {
            return Ok(None);
        }
        let first_cell = (
            pieces
                .iter()
                .map(|piece| piece.first.row)
                .min()
                .unwrap_or(0),
            pieces
                .iter()
                .map(|piece| piece.first.column)
                .min()
                .unwrap_or(0),
        );
        let position = pieces
            .iter()
            .map(|piece| {
                if rows {
                    piece.last.row
                } else {
                    piece.last.column
                }
            })
            .max()
            .unwrap_or(0);
        // The pieces after the change.
        let mut moved: Vec<CellRange> = Vec::new();
        for piece in &pieces {
            let (first, last) = if rows {
                (piece.first.row, piece.last.row)
            } else {
                (piece.first.column, piece.last.column)
            };
            // The cells of another sheet stay where they are.
            let Some((new_first, new_last)) = (if self.target {
                grid.span_by(first, last, AreaRule::Formats)
            } else {
                Some((first, last))
            }) else {
                continue;
            };
            moved.push(if rows {
                CellRange::new(
                    CellRef::new(new_first, piece.first.column),
                    CellRef::new(new_last, piece.last.column),
                )
            } else {
                CellRange::new(
                    CellRef::new(piece.first.row, new_first),
                    CellRef::new(piece.last.row, new_last),
                )
            });
        }
        let moved = merge_adjacent(moved, rows);
        if moved.is_empty() {
            return Ok(None);
        }
        // The formulas are written for the first cell of the group.
        let (rows_by, columns_by) = (
            i64::from(first_cell.0) - i64::from(base.0),
            i64::from(first_cell.1) - i64::from(base.1),
        );
        let mut texts = Vec::new();
        for formula in formulas {
            let mut text = formula.clone();
            if rows_by != 0 || columns_by != 0 {
                text = rewrite(
                    &text,
                    self.home,
                    &Order(&[]),
                    &Change::MoveRelative {
                        rows: rows_by,
                        columns: columns_by,
                    },
                )
                .map_err(|error| ctx.refusal(format_args!("`{formula}` cannot be read ({error})")))?
                .text;
            }
            texts.push(ctx.formula(self.home, &text)?.unwrap_or(text));
        }
        let sqref = moved
            .iter()
            .map(CellRange::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        Ok(Some((sqref, texts, position)))
    }

    fn conditional_formatting(&self, source: &[u8]) -> Result<Child, Stop> {
        let original = Element::parse(source)?;
        let Some(sqref) = original.tag.get("sqref") else {
            return Ok(Child::Keep);
        };
        let rules = self.rules(&original, &sqref, true)?;
        let Some(rules) = rules else {
            return Ok(Child::Remove);
        };
        let mut elements = Vec::new();
        for (n, (sqref, texts)) in rules.into_iter().enumerate() {
            let mut element = original.clone();
            element.tag.set("sqref", Some(&sqref));
            Self::set_formulas(&mut element, &texts);
            if n > 0 {
                self.fresh_priorities(&mut element);
            }
            elements.push(element);
        }
        if elements.len() == 1 && elements[0] == original {
            return Ok(Child::Keep);
        }
        Ok(Child::Replace(elements))
    }

    fn fresh_priorities(&self, element: &mut Element) {
        for node in &mut element.children {
            if let Node::Element(rule) = node
                && rule.tag.is("cfRule")
            {
                rule.tag
                    .set("priority", Some(&self.fresh_priority().to_string()));
            }
        }
    }

    fn rewrite_formulas_only(&self, element: &mut Element) -> Result<(), Stop> {
        Self::visit_formulas(element, &mut |text| self.ctx.formula(self.home, text))
    }

    fn validations(&self, element: &mut Element) -> Result<bool, Stop> {
        let mut out: Vec<Node> = Vec::new();
        for node in std::mem::take(&mut element.children) {
            let Node::Element(validation) = node else {
                out.push(node);
                continue;
            };
            if !validation.tag.is("dataValidation") {
                out.push(Node::Element(validation));
                continue;
            }
            let Some(sqref) = validation.tag.get("sqref") else {
                out.push(Node::Element(validation));
                continue;
            };
            let Some(rules) = self.rules(&validation, &sqref, true)? else {
                continue;
            };
            for (n, (sqref, texts)) in rules.into_iter().enumerate() {
                let mut copy = validation.clone();
                copy.tag.set("sqref", Some(&sqref));
                Self::set_formulas(&mut copy, &texts);
                if n > 0 {
                    // A copy is a new validation: it has no revision id.
                    copy.tag.set("xr:uid", None);
                }
                out.push(Node::Element(copy));
            }
        }
        element.children = out;
        let count = element.elements_named("dataValidation").count();
        if count == 0 {
            return Ok(false);
        }
        element.tag.set("count", Some(&count.to_string()));
        Ok(true)
    }

    /// The extension list: the formats of the 2009 extensions, sparklines.
    fn extensions(&self, element: &mut Element) -> Result<bool, Stop> {
        self.walk_extensions(element)?;
        Ok(true)
    }

    fn walk_extensions(&self, element: &mut Element) -> Result<(), Stop> {
        let mut out: Vec<Node> = Vec::new();
        for node in std::mem::take(&mut element.children) {
            let Node::Element(mut child) = node else {
                out.push(node);
                continue;
            };
            let name = child.tag.local_name();
            let sqref_child = child.child("sqref").map(Element::text);
            match (name.as_str(), sqref_child) {
                ("conditionalFormatting" | "dataValidation", Some(sqref)) => {
                    if !self.target {
                        self.rewrite_formulas_only(&mut child)?;
                        out.push(Node::Element(child));
                        continue;
                    }
                    let Some(rules) = self.rules(&child, &sqref, false)? else {
                        continue;
                    };
                    let (new, texts) = rules.into_iter().next().expect("one rule");
                    Self::set_formulas(&mut child, &texts);
                    for node in &mut child.children {
                        if let Node::Element(sqref) = node
                            && sqref.tag.is("sqref")
                        {
                            sqref.children = vec![Node::Text(new.clone())];
                        }
                    }
                    out.push(Node::Element(child));
                }
                ("sparkline", _) => {
                    let location = child.child("sqref").map(Element::text);
                    let mut keep = true;
                    if self.target
                        && let Some(location) = location
                    {
                        let new = self.ctx.area(self.home, &location, AreaRule::Plain);
                        if new.text.is_empty() {
                            keep = false;
                        } else if new.changed {
                            for node in &mut child.children {
                                if let Node::Element(sqref) = node
                                    && sqref.tag.is("sqref")
                                {
                                    sqref.children = vec![Node::Text(new.text.clone())];
                                }
                            }
                        }
                    }
                    if keep {
                        self.rewrite_formulas_only(&mut child)?;
                        out.push(Node::Element(child));
                    }
                }
                _ => {
                    self.walk_extensions(&mut child)?;
                    // A group of sparklines left without any goes.
                    let emptied = name == "sparklines" && child.elements().next().is_none();
                    if !emptied {
                        out.push(Node::Element(child));
                    }
                }
            }
        }
        element.children = out;
        Ok(())
    }
}

/// The ranges, the ones that touch along the changed axis and share the
/// other axis merged.
fn merge_adjacent(mut ranges: Vec<CellRange>, rows: bool) -> Vec<CellRange> {
    ranges.sort_by_key(|range| {
        if rows {
            (range.first.column, range.last.column, range.first.row)
        } else {
            (range.first.row, range.last.row, range.first.column)
        }
    });
    let mut merged: Vec<CellRange> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut() {
            let same_other = if rows {
                last.first.column == range.first.column && last.last.column == range.last.column
            } else {
                last.first.row == range.first.row && last.last.row == range.last.row
            };
            let touches = if rows {
                last.last.row + 1 >= range.first.row
            } else {
                last.last.column + 1 >= range.first.column
            };
            if same_other && touches {
                *last = CellRange::new(
                    last.first,
                    CellRef::new(
                        last.last.row.max(range.last.row),
                        last.last.column.max(range.last.column),
                    ),
                );
                continue;
            }
        }
        merged.push(range);
    }
    merged
}

fn changed(source: &[u8], elements: Vec<Element>) -> Result<Child, Stop> {
    let original = Element::parse(source)?;
    if elements.len() == 1 && elements[0] == original {
        return Ok(Child::Keep);
    }
    Ok(Child::Replace(elements))
}
