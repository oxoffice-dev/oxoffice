//! The other parts of a package when rows or columns change: names, notes
//! and their shapes, drawings and what only they used, pivot tables, charts,
//! form controls, links.

use std::collections::{HashMap, HashSet};

use oxoffice_xlsx_formula::AreaRule;
use oxoffice_xlsx_oxml::drawing::{Geometry, shift_anchors};
use oxoffice_xlsx_oxml::namespaces::transitional_relationship_type;
use oxoffice_xlsx_oxml::texts::{Edit, Target, rewrite_values};
use oxoffice_xlsx_oxml::worksheet::splice_ranges;
use oxoffice_xlsx_oxml::{Element, Node, OxmlError, chart_refs, vml};

use super::Ctx;
use super::tables::Related;
use crate::holders;
use crate::sheet_ops::{Plan, Stop, bytes_mention, unknown_part_refers};
use crate::{Error, Result, Workbook};

/// `(part, element, attribute)` of the holders of `holders.toml` the other
/// parts handle.
#[cfg(test)]
pub(super) const HOLDERS: [(&str, &str, Option<&str>); 28] = [
    ("workbook", "definedName", None),
    ("workbook", "oleSize", Some("ref")),
    ("chart", "f", None),
    ("drawing", "sp", Some("textlink")),
    ("drawing", "graphicFrame", Some("textlink")),
    ("drawing", "col", None),
    ("drawing", "row", None),
    ("comments", "comment", Some("ref")),
    ("threadedComments", "threadedComment", Some("ref")),
    ("vmlDrawing", "FmlaLink", None),
    ("vmlDrawing", "FmlaRange", None),
    ("vmlDrawing", "FmlaTxbx", None),
    ("vmlDrawing", "FmlaGroup", None),
    ("vmlDrawing", "Row", None),
    ("vmlDrawing", "Column", None),
    ("vmlDrawing", "Anchor", None),
    ("ctrlProp", "formControlPr", Some("fmlaLink")),
    ("ctrlProp", "formControlPr", Some("fmlaRange")),
    ("ctrlProp", "formControlPr", Some("fmlaGroup")),
    ("ctrlProp", "formControlPr", Some("fmlaTxbx")),
    ("pivotCacheDefinition", "worksheetSource", Some("ref")),
    ("pivotTable", "location", Some("ref")),
    ("relationship", "Relationship", Some("Target")),
    ("workbook", "definedName", Some("localSheetId")),
    ("workbook", "workbookView", Some("activeTab")),
    ("workbook", "workbookView", Some("firstSheet")),
    ("workbook", "customWorkbookView", Some("activeSheetId")),
    ("slicerCache", "pivotTable", Some("tabId")),
];

/// The text of a defined name after the change. A name's relative
/// references are offsets from the cell that uses it: they stay.
pub(super) fn name_text(
    ctx: &Ctx<'_>,
    home: &str,
    _own: bool,
    text: &str,
) -> std::result::Result<Option<String>, Stop> {
    ctx.name_formula(home, text)
}

impl Workbook {
    /// The sheets that own the parts `owner` of kind `suffix`: part (any
    /// case) to the sheet's name.
    fn owners(&self, suffix: &str) -> HashMap<String, String> {
        let mut owners = HashMap::new();
        for sheet in &self.sheets {
            for (_, part) in self.related_by(&sheet.part, suffix) {
                owners.insert(part.to_lowercase(), sheet.name.clone());
            }
        }
        owners
    }

    pub(super) fn plan_notes(
        &self,
        plan: &mut Plan,
        ctx: &Ctx<'_>,
        sheet_part: &str,
        related: &Related,
    ) -> Result<()> {
        let notes = &related.notes;
        let grid = &ctx.grid;
        let rows = ctx.rows();
        let malformed = |part: &str, error: OxmlError| Error::MalformedPart {
            part: part.to_owned(),
            message: error.to_string(),
        };
        let bytes_of = |part: &str| -> Result<&[u8]> {
            self.package
                .get_part(part)
                .ok_or_else(|| Error::MissingPart {
                    part: part.to_owned(),
                })
        };
        // The notes and the threads: moved, or removed with their cell.
        let mut lists: Vec<(&(String, String), &str, &str)> = Vec::new();
        if let Some(comments) = &notes.comments {
            lists.push((comments, "commentList", "comment"));
        }
        for thread in &notes.threaded {
            lists.push((thread, "", "threadedComment"));
        }
        for ((id, part), list, item) in lists {
            if notes.all_removed {
                plan.removed.insert(part.clone());
                plan.unrelated.push((sheet_part.to_owned(), id.clone()));
                continue;
            }
            let mut root =
                Element::parse(bytes_of(part)?).map_err(|error| malformed(part, error))?;
            let before = root.clone();
            let holder = if list.is_empty() {
                Some(&mut root)
            } else {
                root.children.iter_mut().find_map(|node| match node {
                    Node::Element(child) if child.tag.is(list) => Some(child),
                    _ => None,
                })
            };
            if let Some(holder) = holder {
                holder.children.retain_mut(|node| {
                    let Node::Element(entry) = node else {
                        return true;
                    };
                    if !entry.tag.is(item) {
                        return true;
                    }
                    let Some(reference) = entry.tag.get("ref") else {
                        return true;
                    };
                    let new = ctx.area(ctx.sheet(), &reference, AreaRule::Plain);
                    if new.text.is_empty() {
                        return false;
                    }
                    if new.changed {
                        entry.tag.set("ref", Some(&new.text));
                    }
                    true
                });
            }
            if root != before {
                let head = &bytes_of(part)?[..root_start(bytes_of(part)?)];
                let mut out = head.to_vec();
                root.write(&mut out);
                plan.parts.insert(part.clone(), out);
            }
        }
        // The legacy drawing: shapes follow their cell or go with it.
        let Some((_, part)) = &notes.vml else {
            return Ok(());
        };
        if notes.vml_removed {
            return Ok(());
        }
        let bytes = bytes_of(part)?;
        let mut edits: Vec<(std::ops::Range<usize>, Vec<u8>)> = Vec::new();
        for shape in vml::shapes(bytes) {
            if shape.is_note()
                && let (Some((row_range, row)), Some((column_range, column))) =
                    (&shape.row, &shape.column)
            {
                let axis = if rows { *row } else { *column };
                let Some(new) = grid.point(axis) else {
                    edits.push((shape.range.clone(), Vec::new()));
                    continue;
                };
                if new != axis {
                    let (range, _) = if rows {
                        (row_range, row)
                    } else {
                        (column_range, column)
                    };
                    edits.push((range.clone(), new.to_string().into_bytes()));
                    if let Some((anchor_range, anchor)) = &shape.anchor {
                        let delta = i64::from(new) - i64::from(axis);
                        let mut moved = *anchor;
                        let slots = if rows { [2, 6] } else { [0, 4] };
                        for slot in slots {
                            moved[slot] = (moved[slot] + delta).max(0);
                        }
                        edits.push((anchor_range.clone(), vml::write_anchor(&moved).into_bytes()));
                    }
                }
            }
            for (range, formula) in &shape.formulas {
                if let Some(new) = ctx
                    .formula(ctx.sheet(), formula)
                    .map_err(|stop| stop.into_error(part))?
                {
                    edits.push((range.clone(), vml::escape_formula(&new).into_bytes()));
                }
            }
        }
        if !edits.is_empty() {
            plan.parts.insert(part.clone(), splice_ranges(bytes, edits));
        }
        Ok(())
    }

    pub(super) fn plan_pivots(
        &self,
        plan: &mut Plan,
        ctx: &Ctx<'_>,
        related: &Related,
    ) -> Result<()> {
        for pivot in &related.pivots {
            let new = ctx.area(ctx.sheet(), &pivot.range.to_string(), AreaRule::Plain);
            if !new.changed {
                continue;
            }
            let bytes = self.current_bytes(plan, &pivot.part)?;
            let rewritten = rewrite_values::<OxmlError>(
                &bytes,
                &[Target {
                    element: "location",
                    attribute: Some("ref"),
                }],
                |_, _| Ok(Edit::Set(new.text.clone())),
            )
            .map_err(|error| Error::MalformedPart {
                part: pivot.part.clone(),
                message: error.to_string(),
            })?;
            if let Some(rewritten) = rewritten {
                plan.parts.insert(pivot.part.clone(), rewritten);
            }
        }
        Ok(())
    }

    /// The drawing of the changed sheet: anchors follow the cells they
    /// cover, a shape whose cells all go is removed with what only it used.
    pub(super) fn plan_drawing(
        &self,
        plan: &mut Plan,
        ctx: &Ctx<'_>,
        _sheet_part: &str,
        related: &Related,
    ) -> Result<()> {
        let Some((_, part)) = &related.drawing else {
            return Ok(());
        };
        let grid = ctx.grid;
        let bytes = self.current_bytes(plan, part)?;
        let point = |x: u32| grid.point(x);
        let covered =
            |first: u32, last: u32| !grid.insert && grid.at <= first && last < grid.at + grid.count;
        let anchored = shift_anchors(
            &bytes,
            &Geometry {
                rows: ctx.rows(),
                point: &point,
                covered: &covered,
                after_deletion: grid.at.min(grid.limit() - 1),
                limit: grid.limit(),
            },
        )
        .map_err(|error| Error::MalformedPart {
            part: part.clone(),
            message: error.to_string(),
        })?;
        if let Some(xml) = anchored.xml {
            plan.parts.insert(part.clone(), xml);
        }
        let removed: Vec<(String, String)> = anchored
            .removed
            .iter()
            .map(|id| (part.clone(), id.clone()))
            .collect();
        if !removed.is_empty() {
            self.plan_orphans(plan, &removed);
        }
        Ok(())
    }

    /// Removes the relationships `removed` (owner, id) and the parts that
    /// nothing relates to without them, and those they alone related to.
    fn plan_orphans(&self, plan: &mut Plan, removed: &[(String, String)]) {
        let mut incoming: HashMap<String, HashSet<(String, String)>> = HashMap::new();
        let mut outgoing: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut relate = |owner: &str, relationships: &oxoffice_opc::Relationships| {
            for relationship in &relationships.items {
                if crate::open::is_external(relationship) || relationship.target.starts_with('#') {
                    continue;
                }
                let target =
                    oxoffice_opc::OpcPackage::resolve_rel_target(owner, &relationship.target)
                        .to_lowercase();
                incoming
                    .entry(target.clone())
                    .or_default()
                    .insert((owner.to_lowercase(), relationship.id.clone()));
                outgoing
                    .entry(owner.to_lowercase())
                    .or_default()
                    .push((relationship.id.clone(), target));
            }
        };
        relate("/", &self.package.package_rels);
        for (owner, relationships) in &self.package.part_rels {
            relate(owner, relationships);
        }
        let stored: HashMap<String, &String> = self
            .package
            .parts
            .keys()
            .map(|part| (part.to_lowercase(), part))
            .collect();
        let mut queue: Vec<(String, String)> = removed
            .iter()
            .map(|(owner, id)| (owner.clone(), id.clone()))
            .collect();
        let mut gone: HashSet<String> = HashSet::new();
        while let Some((owner, id)) = queue.pop() {
            plan.unrelated.push((owner.clone(), id.clone()));
            let Some(target) = outgoing
                .get(&owner.to_lowercase())
                .and_then(|rels| rels.iter().find(|(rel, _)| *rel == id))
                .map(|(_, target)| target.clone())
            else {
                continue;
            };
            if let Some(owners) = incoming.get_mut(&target) {
                owners.remove(&(owner.to_lowercase(), id.clone()));
                if owners.is_empty() && gone.insert(target.clone()) {
                    if let Some(part) = stored.get(&target) {
                        plan.removed.insert((*part).clone());
                    }
                    for (rel, _) in outgoing.get(&target).cloned().unwrap_or_default() {
                        queue.push((target.clone(), rel));
                    }
                }
            }
        }
    }

    /// Anywhere in the package: the formulas that read the changed sheet.
    pub(super) fn plan_formula_parts(
        &self,
        plan: &mut Plan,
        ctx: &Ctx<'_>,
        position: usize,
        related: &Related,
    ) -> Result<()> {
        let registry = holders::registry();
        let vml_owners = self.owners("/vmlDrawing");
        let control_owners = self.owners("/ctrlProp");
        let changed_tables: HashSet<&str> = related
            .tables
            .iter()
            .map(|table| table.part.as_str())
            .collect();
        let mut names: Vec<&String> = self.package.parts.keys().collect();
        names.sort();
        for part in names {
            let Some(content_type) = self.package.content_types.content_type_for(part) else {
                continue;
            };
            let Some(kind) = registry.kind_of(content_type) else {
                // A part of a kind nobody decided about that seems to read the
                // sheet is refused, not left stale.
                let xml = content_type.ends_with("+xml") || content_type.ends_with("/xml");
                if xml
                    && let Some(bytes) = self.package.get_part(part)
                    && unknown_part_refers(bytes, &ctx.needles)
                {
                    return Err(Error::Refused(format!(
                        "cannot {} in {:?}: {part} ({content_type}) is a kind of part this library does not know, and it seems to refer to the sheet",
                        ctx.what,
                        ctx.sheet()
                    )));
                }
                continue;
            };
            if plan.removed.contains(part) {
                continue;
            }
            let mentions = |bytes: &[u8]| {
                ctx.needles
                    .iter()
                    .any(|needle| bytes_mention(bytes, needle))
            };
            match kind {
                "chart" => {
                    let bytes = self.current_bytes(plan, part)?;
                    if !mentions(&bytes) {
                        continue;
                    }
                    let rewritten = chart_refs::rewrite_chart_refs::<Stop>(&bytes, |text| {
                        ctx.formula("", text)
                    })
                    .map_err(|stop| stop.into_error(part))?;
                    if let Some(rewritten) = rewritten {
                        plan.parts.insert(part.clone(), rewritten);
                    }
                }
                "drawing" => {
                    let bytes = self.current_bytes(plan, part)?;
                    if !mentions(&bytes) {
                        continue;
                    }
                    let targets = [
                        Target {
                            element: "sp",
                            attribute: Some("textlink"),
                        },
                        Target {
                            element: "graphicFrame",
                            attribute: Some("textlink"),
                        },
                    ];
                    let rewritten = rewrite_values::<Stop>(&bytes, &targets, |_, value| {
                        Ok(match value {
                            Some(text) => ctx.formula("", text)?.map_or(Edit::Keep, Edit::Set),
                            None => Edit::Keep,
                        })
                    })
                    .map_err(|stop| stop.into_error(part))?;
                    if let Some(rewritten) = rewritten {
                        plan.parts.insert(part.clone(), rewritten);
                    }
                }
                "table" if !changed_tables.contains(part.as_str()) => {
                    let bytes = self.current_bytes(plan, part)?;
                    if !mentions(&bytes) {
                        continue;
                    }
                    let targets =
                        ["calculatedColumnFormula", "totalsRowFormula"].map(|element| Target {
                            element,
                            attribute: None,
                        });
                    let rewritten = rewrite_values::<Stop>(&bytes, &targets, |_, value| {
                        Ok(match value {
                            Some(text) => ctx.formula("", text)?.map_or(Edit::Keep, Edit::Set),
                            None => Edit::Keep,
                        })
                    })
                    .map_err(|stop| stop.into_error(part))?;
                    if let Some(rewritten) = rewritten {
                        plan.parts.insert(part.clone(), rewritten);
                    }
                }
                "vmlDrawing" => {
                    // The changed sheet's own legacy drawing is in `plan_notes`.
                    if self
                        .related_by(&self.sheets[position].part, "/vmlDrawing")
                        .iter()
                        .any(|(_, own)| own.eq_ignore_ascii_case(part))
                    {
                        continue;
                    }
                    let bytes = self.current_bytes(plan, part)?;
                    if !mentions(&bytes) {
                        continue;
                    }
                    let home = vml_owners
                        .get(&part.to_lowercase())
                        .map_or("", String::as_str);
                    let mut edits = Vec::new();
                    for shape in vml::shapes(&bytes) {
                        for (range, formula) in &shape.formulas {
                            if let Some(new) = ctx
                                .formula(home, formula)
                                .map_err(|stop| stop.into_error(part))?
                            {
                                edits.push((range.clone(), vml::escape_formula(&new).into_bytes()));
                            }
                        }
                    }
                    if !edits.is_empty() {
                        plan.parts
                            .insert(part.clone(), splice_ranges(&bytes, edits));
                    }
                }
                "ctrlProp" => {
                    let bytes = self.current_bytes(plan, part)?;
                    let home = control_owners
                        .get(&part.to_lowercase())
                        .map_or("", String::as_str);
                    if !ctx.on_sheet(home) && !mentions(&bytes) {
                        continue;
                    }
                    let targets =
                        ["fmlaLink", "fmlaRange", "fmlaGroup", "fmlaTxbx"].map(|attribute| {
                            Target {
                                element: "formControlPr",
                                attribute: Some(attribute),
                            }
                        });
                    let rewritten = rewrite_values::<Stop>(&bytes, &targets, |_, value| {
                        Ok(match value {
                            Some(text) => ctx.formula(home, text)?.map_or(Edit::Keep, Edit::Set),
                            None => Edit::Keep,
                        })
                    })
                    .map_err(|stop| stop.into_error(part))?;
                    if let Some(rewritten) = rewritten {
                        plan.parts.insert(part.clone(), rewritten);
                    }
                }
                "pivotCacheDefinition" => {
                    let bytes = self.current_bytes(plan, part)?;
                    if !mentions(&bytes) {
                        continue;
                    }
                    let sheet = std::cell::RefCell::new(None::<String>);
                    let sheet_target = [Target {
                        element: "worksheetSource",
                        attribute: Some("sheet"),
                    }];
                    let _ = rewrite_values::<OxmlError>(&bytes, &sheet_target, |_, value| {
                        *sheet.borrow_mut() = value.map(str::to_owned);
                        Ok(Edit::Keep)
                    });
                    if !sheet
                        .borrow()
                        .as_deref()
                        .is_some_and(|sheet| ctx.on_sheet(sheet))
                    {
                        continue;
                    }
                    let ref_target = [Target {
                        element: "worksheetSource",
                        attribute: Some("ref"),
                    }];
                    let rewritten = rewrite_values::<Stop>(&bytes, &ref_target, |_, value| {
                        let Some(text) = value else {
                            return Ok(Edit::Keep);
                        };
                        let new = ctx.area(ctx.sheet(), text, AreaRule::Plain);
                        if new.text.is_empty() {
                            return Err(ctx.refusal(format_args!(
                                "a pivot table reads {text}, which it deletes"
                            )));
                        }
                        Ok(if new.changed {
                            Edit::Set(new.text)
                        } else {
                            Edit::Keep
                        })
                    })
                    .map_err(|stop| stop.into_error(part))?;
                    if let Some(rewritten) = rewritten {
                        plan.parts.insert(part.clone(), rewritten);
                    }
                }
                _ => {}
            }
        }
        self.plan_grid_links(plan, ctx)?;
        // An embedded workbook's visible range is the active sheet's.
        if self.workbook_mentions("oleSize") && self.active_sheet() == Some(position) {
            return Err(Error::Refused(format!(
                "cannot {} in {:?}: the workbook holds an `oleSize` range, which this library does not move",
                ctx.what,
                ctx.sheet()
            )));
        }
        Ok(())
    }

    fn workbook_mentions(&self, text: &str) -> bool {
        self.package
            .get_part(&self.workbook_part)
            .is_some_and(|bytes| {
                bytes
                    .windows(text.len())
                    .any(|window| window == text.as_bytes())
            })
    }

    fn active_sheet(&self) -> Option<usize> {
        let (active, _) = self.view_tabs();
        (active < self.sheets.len()).then_some(active)
    }

    /// The internal links of shapes (`#Sheet!A1` as a relationship target).
    fn plan_grid_links(&self, plan: &mut Plan, ctx: &Ctx<'_>) -> Result<()> {
        let mut owners: Vec<&String> = self.package.part_rels.keys().collect();
        owners.sort();
        for owner in owners {
            for relationship in &self.package.part_rels[owner].items {
                if transitional_relationship_type(&relationship.rel_type)
                    != oxoffice_opc::relationship::rel_types::HYPERLINK
                {
                    continue;
                }
                let Some(location) = relationship.target.strip_prefix('#') else {
                    continue;
                };
                if let Some(new) = ctx
                    .formula("", location)
                    .map_err(|stop| stop.into_error(owner))?
                {
                    plan.targets
                        .push((owner.clone(), relationship.id.clone(), format!("#{new}")));
                }
            }
        }
        Ok(())
    }
}

/// Where the root element of a part starts: after the declaration.
fn root_start(xml: &[u8]) -> usize {
    let mut at = 0;
    loop {
        while xml.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        if xml[at..].starts_with(b"<?") {
            match xml[at..].windows(2).position(|window| window == b"?>") {
                Some(end) => at += end + 2,
                None => return at,
            }
        } else {
            return at;
        }
    }
}
