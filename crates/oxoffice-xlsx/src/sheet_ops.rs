//! Renaming, removing, reordering, inserting, hiding and showing sheets
//! (piece 4 of #724), with everything that follows a sheet: the references
//! to it, the names scoped to it, the parts that belong to it.
//!
//! A change is planned before it is made: every part it touches is read
//! and rewritten into a [`Plan`], the refusals come out of that pass, and
//! only a plan that passed is written, so a refused change changes
//! nothing. What is rewritten, removed, kept or refused for each place a
//! reference lives is the registry of holders (`holders.toml`); what a
//! reference becomes is the reference-rewrite module of the formula crate.
//! A part nobody changed stays bytes, a part whose bytes do not mention
//! the sheet is never read (a name outside ASCII, or with a quote, an
//! ampersand or an angle bracket, which XML writes in more than one way,
//! makes every part be read), and a sheet with staged edits is written
//! with them first. A part of a kind the registry does not know that seems
//! to refer to the sheet refuses the change.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use oxoffice_opc::OpcPackage;
use oxoffice_opc::relationship::rel_types as opc_rel_types;
use oxoffice_xlsx_formula::{Change, Order, rewrite, sheet_spans};
use oxoffice_xlsx_oxml::namespaces::{
    content_types, rel_types, strict, transitional_relationship_type,
};
use oxoffice_xlsx_oxml::table::Table;
use oxoffice_xlsx_oxml::texts::{Edit, Target, rewrite_values, rewrite_values_unless};
use oxoffice_xlsx_oxml::worksheet::{set_tab_selected, splice};
use oxoffice_xlsx_oxml::{Element, Node, OxmlError, qualified, xstring};

use crate::holders::{self, Action, Holder, Holds};
use crate::new_workbook::{SHEET, check_sheet_name, sheet_template};
use crate::open::is_external;
use crate::sheet::{SheetEntry, SheetKind, SheetState, Worksheet};
use crate::{Error, Result, Workbook, WorksheetMut};

mod objects;
pub(crate) use objects::TableChange;

/// What kind of change a plan rewrites for: which column of the registry
/// applies. Inserting rewrites no text; the indexes a change moves
/// (`localSheetId`, the tabs) are written by the plan itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Rename,
    Remove,
    Move,
}

fn action(holder: &Holder, class: Class) -> Action {
    match class {
        Class::Rename => holder.rename,
        Class::Remove => holder.remove,
        Class::Move => holder.moves,
    }
}

/// A reason to stop a pass over a part.
pub(crate) enum Stop {
    Refused(String),
    Xml(OxmlError),
}

impl From<OxmlError> for Stop {
    fn from(error: OxmlError) -> Self {
        Stop::Xml(error)
    }
}

impl Stop {
    pub(crate) fn into_error(self, part: &str) -> Error {
        match self {
            Stop::Refused(message) => Error::Refused(message),
            Stop::Xml(error) => Error::MalformedPart {
                part: part.to_owned(),
                message: error.to_string(),
            },
        }
    }
}

/// What a change makes of a reference: the changes in order, the sheets in
/// tab order as they were, the sheet they are about.
struct Context<'a> {
    class: Class,
    verb: &'a str,
    changes: Vec<Change<'a>>,
    order: Order<'a>,
    /// The sheet renamed, removed or hidden.
    sheet: &'a str,
    /// Its new name, for a rename.
    to: Option<&'a str>,
    sheet_id: Option<u32>,
    /// The ids of the tables that go with a removed sheet.
    table_ids: Vec<u32>,
    /// Texts that must appear in a part for it to be read.
    needles: Vec<String>,
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Whether `hay` may mention `needle`, in any case. A name with a character
/// the XML writes in several ways, or outside ASCII, is always read.
pub(crate) fn bytes_mention(hay: &[u8], needle: &str) -> bool {
    if !needle.is_ascii() || needle.contains(['\'', '&', '<', '>', '"']) || needle.is_empty() {
        return true;
    }
    let needle = needle.as_bytes();
    hay.windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

/// Whether the bytes of a part of an unknown kind seem to refer to a sheet or
/// a table of `ctx`: its name followed by what follows a name in a
/// reference (`!`, `'!`, `:` or `[`), written as XML writes it or not.
pub(crate) fn unknown_part_refers(bytes: &[u8], needles: &[String]) -> bool {
    let contains = |needle: &str, ascii_case: bool| {
        let needle = needle.as_bytes();
        bytes.windows(needle.len()).any(|window| {
            if ascii_case {
                window.eq_ignore_ascii_case(needle)
            } else {
                window == needle
            }
        })
    };
    needles.iter().any(|name| {
        let escaped = name
            .replace('&', "&amp;")
            .replace('\'', "&apos;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        [name.as_str(), escaped.as_str()].iter().any(|name| {
            ["!", "'!", "&apos;!", ":", "["]
                .iter()
                .any(|after| contains(&format!("{name}{after}"), name.is_ascii()))
        })
    })
}

pub(crate) fn text_mentions(text: &str, needles: &[String]) -> bool {
    let lower = text.to_lowercase();
    needles
        .iter()
        .any(|needle| lower.contains(&needle.to_lowercase()))
}

impl Context<'_> {
    /// What the change is about, for a message: `rename sheet "Data"`, or
    /// the whole `verb` when no sheet is named (a table or a name).
    fn subject(&self) -> String {
        if self.sheet.is_empty() {
            self.verb.to_owned()
        } else {
            format!("{} sheet {:?}", self.verb, self.sheet)
        }
    }

    /// `text` after every change, `None` when it is as it was.
    fn rewrite_text(&self, home: &str, text: &str) -> std::result::Result<Option<String>, Stop> {
        let mut current: Cow<'_, str> = Cow::Borrowed(text);
        let mut changed = false;
        for change in &self.changes {
            match rewrite(&current, home, &self.order, change) {
                Ok(rewritten) => {
                    if rewritten.changed {
                        current = Cow::Owned(rewritten.text);
                        changed = true;
                    }
                }
                Err(error) => {
                    return if text_mentions(text, &self.needles) {
                        Err(Stop::Refused(format!(
                            "cannot {}: `{text}` cannot be read ({error})",
                            self.subject()
                        )))
                    } else {
                        Ok(None)
                    };
                }
            }
        }
        Ok(changed.then(|| current.into_owned()))
    }

    fn refusal(&self, part: &str, holder: &Holder, value: &str) -> Stop {
        Stop::Refused(format!(
            "cannot {}: {part} holds `{value}` in {}, a reference this library does not rewrite",
            self.subject(),
            holder.element
        ))
    }

    /// What a holder does to `value`.
    fn edit(
        &self,
        part: &str,
        home: &str,
        holder: &Holder,
        value: Option<&str>,
    ) -> std::result::Result<Edit, Stop> {
        let Some(value) = value else {
            return Ok(Edit::Keep);
        };
        let action = action(holder, self.class);
        match (holder.holds, action) {
            (Holds::Formula | Holds::Location, Action::Rewritten) => Ok(self
                .rewrite_text(home, value)?
                .map_or(Edit::Keep, Edit::Set)),
            (Holds::Formula | Holds::Location, Action::Refuses) => {
                if self.rewrite_text(home, value)?.is_some() {
                    return Err(self.refusal(part, holder, value));
                }
                Ok(Edit::Keep)
            }
            (Holds::SheetName, Action::Rewritten) => Ok(match (self.class, self.to) {
                (Class::Rename, Some(to)) if same(value, self.sheet) => Edit::Set(to.to_owned()),
                _ => Edit::Keep,
            }),
            (Holds::SheetName, Action::Refuses) => {
                if same(value, self.sheet) {
                    return Err(self.refusal(part, holder, value));
                }
                Ok(Edit::Keep)
            }
            (Holds::PivotSource, Action::Rewritten) => {
                // `[Book.xlsx]Sheet1!PivotTable1`: the book is this one.
                let (book, rest) = value.split_at(value.find(']').map_or(0, |at| at + 1));
                Ok(self
                    .rewrite_text(home, rest)?
                    .map_or(Edit::Keep, |new| Edit::Set(format!("{book}{new}"))))
            }
            (Holds::TableId, Action::Refuses) => {
                if value
                    .trim()
                    .parse::<u32>()
                    .is_ok_and(|id| self.table_ids.contains(&id))
                {
                    return Err(self.refusal(part, holder, value));
                }
                Ok(Edit::Keep)
            }
            (Holds::SheetId, Action::Refuses) => {
                if self.sheet_id.is_some() && value.trim().parse::<u32>().ok() == self.sheet_id {
                    return Err(self.refusal(part, holder, value));
                }
                Ok(Edit::Keep)
            }
            _ => Ok(Edit::Keep),
        }
    }
}

/// What a change writes, once it has passed.
#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) parts: BTreeMap<String, Vec<u8>>,
    pub(crate) removed: BTreeSet<String>,
    pub(crate) targets: Vec<(String, String, String)>,
    /// Relationships that go: the owner part and the id.
    pub(crate) unrelated: Vec<(String, String)>,
    pub(crate) sheets: Option<Vec<Element>>,
    pub(crate) names: Option<Vec<Element>>,
    pub(crate) book_views: Option<Element>,
}

impl SheetEntry {
    /// The caches of a sheet whose bytes changed: read again from them.
    fn reset(&mut self) {
        self.index = Default::default();
        self.edits = Default::default();
        self.ranges = Default::default();
        self.hyperlinks = Default::default();
        self.array_edits.clear();
        self.used = Default::default();
        self.guards = Default::default();
    }
}

impl Workbook {
    pub(crate) fn require_sheet(&self, name: &str) -> Result<usize> {
        self.sheet(name)
            .map(|sheet| sheet.position())
            .ok_or_else(|| Error::InvalidArgument(format!("no sheet is named {name:?}")))
    }

    pub(crate) fn sheet_names(&self) -> Vec<String> {
        self.sheets.iter().map(|sheet| sheet.name.clone()).collect()
    }

    /// Refuses a rule (a validation, a conditional format) whose formulas
    /// name a sheet the workbook lacks, or one with a space written without
    /// its quotes, as [`Workbook::check_formula_sheets`] does: its
    /// `formula`, `formula1` and `formula2`, and the `val` of each `cfvo` (a
    /// threshold of a colour scale, a data bar or an icon set), at any depth.
    pub(crate) fn check_element_sheets(&self, element: &oxoffice_xlsx_oxml::Element) -> Result<()> {
        for child in element.elements() {
            if child.tag.is("formula") || child.tag.is("formula1") || child.tag.is("formula2") {
                self.check_formula_sheets(&child.text())?;
            } else if child.tag.is("cfvo")
                && let Some(value) = child.tag.get("val")
            {
                self.check_formula_sheets(&value)?;
            } else {
                self.check_element_sheets(child)?;
            }
        }
        Ok(())
    }

    /// Refuses a formula the caller writes (in its stored form) that names a
    /// sheet the workbook lacks, or that writes a sheet name with a space or
    /// another character that asks for quotes without them (`Q1 data!A1`
    /// reads as the intersection of `Q1` and `data!A1`): the refusal says to
    /// quote it. A `#REF!` written as such is not a name, and a sheet of
    /// another workbook is not looked for: both pass. A formula the file
    /// holds is never checked.
    pub(crate) fn check_formula_sheets(&self, stored: &str) -> Result<()> {
        let names = self.sheets.iter().map(|sheet| sheet.name.as_str());
        if let Some(sheet) = oxoffice_xlsx_formula::unquoted_sheet(stored, names) {
            return Err(Error::InvalidArgument(format!(
                "`{stored}` writes the sheet name {sheet:?} without its quotes: a sheet name with a \
                 space or a symbol is written between quotes, {}",
                oxoffice_xlsx_formula::quote_sheet_name(sheet)
            )));
        }
        for name in oxoffice_xlsx_formula::sheet_names(stored) {
            if self.sheet(&name).is_none() {
                return Err(Error::InvalidArgument(format!(
                    "`{stored}` names the sheet {name:?}, which the workbook lacks: the sheets are \
                     {}; add the sheet first, or write #REF! for a broken reference",
                    self.sheet_names().join(", ")
                )));
            }
        }
        Ok(())
    }

    /// The bytes of a part as a plan leaves them: as the plan wrote them, as a
    /// sheet's staged edits make them, or as the package holds them.
    pub(crate) fn current_bytes<'a>(&'a self, plan: &'a Plan, part: &str) -> Result<Cow<'a, [u8]>> {
        if let Some(bytes) = plan.parts.get(part) {
            return Ok(Cow::Borrowed(bytes));
        }
        if let Some(position) = self
            .sheets
            .iter()
            .position(|sheet| sheet.part.eq_ignore_ascii_case(part))
            && !self.sheets[position].edits.is_empty()
        {
            let sheet = Worksheet {
                workbook: self,
                position,
            };
            let (xml, index) = sheet.index()?;
            let spliced = splice(xml, index, &self.sheets[position].edits).map_err(|error| {
                Error::MalformedPart {
                    part: part.to_owned(),
                    message: error.to_string(),
                }
            })?;
            return Ok(Cow::Owned(spliced));
        }
        self.package
            .get_part(part)
            .map(Cow::Borrowed)
            .ok_or_else(|| Error::MissingPart {
                part: part.to_owned(),
            })
    }

    /// Reads every part that holds a reference to the sheet and plans what
    /// the change makes of it. Parts in `skip` (lower case) go with the
    /// sheet and are not read.
    fn plan_parts(&self, plan: &mut Plan, ctx: &Context<'_>, skip: &HashSet<String>) -> Result<()> {
        let registry = holders::registry();
        let mut parts: Vec<&String> = self.package.parts.keys().collect();
        parts.sort();
        for part in parts {
            if skip.contains(&part.to_lowercase()) {
                continue;
            }
            let Some(content_type) = self.package.content_types.content_type_for(part) else {
                continue;
            };
            let kind = match registry.kind_of(content_type) {
                Some("none") => continue,
                Some(kind) => kind,
                // A part of a kind the registry does not know may hold a
                // reference nobody decided about: refused, not left stale.
                None => {
                    let xml = content_type.ends_with("+xml") || content_type.ends_with("/xml");
                    if xml
                        && let Some(bytes) = self.package.get_part(part)
                        && unknown_part_refers(bytes, &ctx.needles)
                    {
                        return Err(Error::Refused(format!(
                            "cannot {}: {part} ({content_type}) is a kind of part this library does not know, and it seems to refer to it",
                            ctx.subject()
                        )));
                    }
                    continue;
                }
            };
            let is_workbook = part.eq_ignore_ascii_case(&self.workbook_part);
            // The workbook part is a model, written by the plan; here it is
            // only read for what refuses.
            let holders: Vec<&Holder> = registry
                .holders_of(kind)
                .filter(|holder| {
                    let action = action(holder, ctx.class);
                    matches!(
                        (action, holder.holds),
                        (
                            Action::Rewritten | Action::Refuses,
                            Holds::Formula
                                | Holds::Location
                                | Holds::SheetName
                                | Holds::SheetId
                                | Holds::PivotSource
                                | Holds::TableId
                        )
                    ) && (!is_workbook || action == Action::Refuses)
                })
                .collect();
            if holders.is_empty() {
                continue;
            }
            let home = self
                .sheets
                .iter()
                .find(|sheet| sheet.part.eq_ignore_ascii_case(part))
                .map_or("", |sheet| sheet.name.as_str());
            let bytes = self.current_bytes(plan, part)?;
            let by_id = holders
                .iter()
                .any(|holder| matches!(holder.holds, Holds::SheetId | Holds::TableId));
            if !by_id
                && !ctx
                    .needles
                    .iter()
                    .any(|needle| bytes_mention(&bytes, needle))
            {
                continue;
            }
            if kind == "vmlDrawing" {
                scan_vml(&bytes, ctx, &holders, part, home)
                    .map_err(|stop| stop.into_error(part))?;
                continue;
            }
            let targets: Vec<Target<'_>> = holders
                .iter()
                .map(|holder| Target {
                    element: &holder.element,
                    attribute: holder.attribute.as_deref(),
                })
                .collect();
            // A link to another file keeps its `location`: it is a place there.
            let rewritten = rewrite_values_unless::<Stop>(
                &bytes,
                &targets,
                |local, tag| local == "hyperlink" && crate::hyperlinks::leads_outside(tag),
                |index, value| ctx.edit(part, home, holders[index], value),
            )
            .map_err(|stop| stop.into_error(part))?;
            if let Some(rewritten) = rewritten {
                plan.parts.insert(part.clone(), rewritten);
            }
        }
        Ok(())
    }

    /// The internal links of shapes (`#Sheet!A1` as a relationship target).
    fn plan_link_targets(&self, plan: &mut Plan, ctx: &Context<'_>, skip: &HashSet<String>) {
        let registry = holders::registry();
        let Some(holder) = registry.holders_of("relationship").next() else {
            return;
        };
        if action(holder, ctx.class) != Action::Rewritten {
            return;
        }
        let mut owners: Vec<&String> = self.package.part_rels.keys().collect();
        owners.sort();
        for owner in owners {
            if skip.contains(&owner.to_lowercase()) {
                continue;
            }
            for relationship in &self.package.part_rels[owner].items {
                if transitional_relationship_type(&relationship.rel_type)
                    != opc_rel_types::HYPERLINK
                {
                    continue;
                }
                let Some(location) = relationship.target.strip_prefix('#') else {
                    continue;
                };
                if let Ok(Some(new)) = ctx.rewrite_text("", location) {
                    plan.targets
                        .push((owner.clone(), relationship.id.clone(), format!("#{new}")));
                }
            }
        }
    }

    /// The defined names after a change: those of a sheet that goes dropped,
    /// `localSheetId` renumbered by `remap`, the text rewritten.
    fn plan_names(
        &self,
        plan: &mut Plan,
        ctx: Option<&Context<'_>>,
        remap: &dyn Fn(u32) -> Option<u32>,
    ) -> Result<()> {
        let mut changed = false;
        let mut names = Vec::new();
        for mut name in self.workbook.defined_name_elements() {
            let local = name.tag.u32("localSheetId");
            if let Some(local) = local {
                match remap(local) {
                    None => {
                        changed = true;
                        continue;
                    }
                    Some(new) if new != local => {
                        name.tag.set("localSheetId", Some(&new.to_string()));
                        changed = true;
                    }
                    Some(_) => {}
                }
            }
            if let Some(ctx) = ctx {
                let home = local
                    .and_then(|local| self.sheets.get(local as usize))
                    .map_or("", |sheet| sheet.name.as_str());
                let text = name.text();
                if !text.is_empty()
                    && let Some(new) = ctx
                        .rewrite_text(home, &text)
                        .map_err(|stop| stop.into_error(&self.workbook_part))?
                {
                    name.children = vec![Node::Text(new)];
                    changed = true;
                }
            }
            names.push(name);
        }
        if changed {
            plan.names = Some(names);
        }
        Ok(())
    }

    /// The tab the workbook opens on, and the first tab shown.
    pub(crate) fn view_tabs(&self) -> (usize, usize) {
        let view = self
            .workbook
            .book_views()
            .and_then(|views| views.child("workbookView"));
        let last = self.sheets.len().saturating_sub(1);
        let read = |attribute: &str| {
            view.and_then(|view| view.tag.u32(attribute))
                .map_or(0, |tab| (tab as usize).min(last))
        };
        (read("activeTab"), read("firstSheet"))
    }

    /// `bookViews` with the tabs given, when they differ from the ones read.
    /// A workbook with no `workbookView` gets one for a tab other than the
    /// first.
    fn plan_view_tabs(&self, plan: &mut Plan, active: usize, first: usize) {
        let mut views = match self.workbook.book_views() {
            Some(views) => views.clone(),
            None if active == 0 && first == 0 => return,
            None => Element::new(&qualified(self.workbook.prefix(), "bookViews")),
        };
        let mut changed = false;
        let mut at = views
            .children
            .iter()
            .position(|node| matches!(node, Node::Element(view) if view.tag.is("workbookView")));
        if at.is_none() && (active != 0 || first != 0) {
            let view = Element::new(&qualified(self.workbook.prefix(), "workbookView"));
            views.children.push(Node::Element(view));
            at = Some(views.children.len() - 1);
            changed = true;
        }
        if let Some(Node::Element(view)) = at.and_then(|at| views.children.get_mut(at)) {
            for (attribute, value) in [("activeTab", active), ("firstSheet", first)] {
                let before = view.tag.u32(attribute);
                if before.map_or(0, |before| before as usize) != value {
                    view.tag.set(attribute, Some(&value.to_string()));
                    changed = true;
                }
            }
        }
        if changed {
            plan.book_views = Some(views);
        }
    }

    /// Sets or removes `tabSelected` of the sheet at `position`.
    fn plan_tab_selected(&self, plan: &mut Plan, position: usize, selected: bool) -> Result<()> {
        let entry = &self.sheets[position];
        let element = if entry.kind == SheetKind::Chartsheet {
            "chartsheetView"
        } else {
            "sheetView"
        };
        let part = entry.part.clone();
        let bytes = self.current_bytes(plan, &part)?;
        let rewritten = rewrite_values::<OxmlError>(
            &bytes,
            &[Target {
                element,
                attribute: Some("tabSelected"),
            }],
            |_, value| {
                Ok(match (selected, value) {
                    (true, Some("1" | "true")) | (false, None | Some("0" | "false")) => Edit::Keep,
                    (true, _) => Edit::Set("1".to_owned()),
                    (false, Some(_)) => Edit::Remove,
                })
            },
        )
        .map_err(|error| Error::MalformedPart {
            part: part.clone(),
            message: error.to_string(),
        })?;
        if let Some(rewritten) = rewritten {
            plan.parts.insert(part, rewritten);
        }
        Ok(())
    }

    /// Writes a plan: infallible, everything that can fail has passed.
    pub(crate) fn commit(&mut self, plan: Plan, app: Option<(String, Vec<u8>)>) {
        for (part, bytes) in plan.parts {
            self.package.set_part(&part, bytes);
            if let Some(entry) = self
                .sheets
                .iter_mut()
                .find(|sheet| sheet.part.eq_ignore_ascii_case(&part))
            {
                entry.reset();
            }
        }
        for part in &plan.removed {
            self.package.remove_part(part);
            self.package.remove_part_rels(part);
            self.package.remove_content_type_override(part);
        }
        for (owner, id) in &plan.unrelated {
            self.package
                .remove_relationships_where(owner, |relationship| relationship.id == *id);
        }
        for (owner, id, target) in &plan.targets {
            self.package.set_relationship_target(owner, id, target);
        }
        if let Some((part, bytes)) = app {
            self.package.set_part(&part, bytes);
            self.properties.forget_application();
        }
        if let Some(sheets) = plan.sheets {
            self.workbook.replace_sheets(sheets);
        }
        if let Some(names) = plan.names {
            self.workbook.replace_defined_names(names);
        }
        if let Some(views) = plan.book_views {
            self.workbook.set_book_views(views);
        }
        self.mark_edited();
    }

    /// The first visible sheet to the right of `from`, else to its left,
    /// not counting `from`, by tab position.
    fn next_visible(&self, from: usize, states: &[SheetState]) -> Option<usize> {
        (from + 1..states.len())
            .chain((0..from).rev())
            .find(|&position| states[position] == SheetState::Visible)
    }

    /// Renames a sheet. Every reference to it follows: formulas of cells,
    /// names, conditional formats and validations, table formulas, charts,
    /// hyperlinks, shapes' links and pivot cache sources; a name scoped to
    /// the sheet keeps its scope. The new name follows the rules of
    /// [`Workbook::add_sheet`]; a change of case alone is allowed. A sheet
    /// of a reference this library does not rewrite (a form control linked
    /// to a cell of it) refuses the rename, and nothing changes.
    pub fn rename_sheet(&mut self, from: &str, to: &str) -> Result<()> {
        let position = self.require_sheet(from)?;
        let current = self.sheets[position].name.clone();
        if current == to {
            return Ok(());
        }
        check_sheet_name(
            to,
            self.sheets
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != position)
                .map(|(_, sheet)| sheet.name.as_str()),
        )?;
        let names = self.sheet_names();
        let order: Vec<&str> = names.iter().map(String::as_str).collect();
        let ctx = Context {
            class: Class::Rename,
            verb: "rename",
            changes: vec![Change::RenameSheet { from: &current, to }],
            order: Order(&order),
            sheet: &current,
            to: Some(to),
            sheet_id: None,
            table_ids: Vec::new(),
            needles: vec![current.clone()],
        };
        let mut plan = Plan::default();
        self.plan_parts(&mut plan, &ctx, &HashSet::new())?;
        self.plan_link_targets(&mut plan, &ctx, &HashSet::new());
        self.plan_names(&mut plan, Some(&ctx), &Some)?;
        let mut records = self.workbook.sheet_elements();
        records[position]
            .tag
            .set("name", Some(&xstring::encode(to)));
        plan.sheets = Some(records);
        let app = self.app_without_sheet_names();
        self.commit(plan, app);
        self.sheets[position].name = to.to_owned();
        // The graph knows the sheets by name: forgotten, read again at the
        // next calculation. No value changes by a rename.
        self.calc.invalidate();
        Ok(())
    }

    /// Removes a sheet with its part, its relationships and the parts only it
    /// used (drawing, charts, pictures, notes, threaded comments, tables).
    /// A reference to it becomes `#REF!` alone, as Excel writes it
    /// (`Sheet2!A1:B2` is `#REF!`), in formulas, names, conditional
    /// formats, validations, table formulas and charts; a 3D reference
    /// (`Jan:Dec!B2`) loses the sheet when it is inside the span, ends one
    /// sheet earlier when it is an end, and a span of one sheet is that
    /// sheet's reference; a name scoped to the sheet goes (Excel kept one that
    /// a formula used, as a workbook name `#REF!`, once: the formula reads
    /// `#REF!` here whatever the name), and the names of
    /// later sheets keep theirs; a table of the sheet goes, and structured
    /// references to it become `#REF!`. Pivot caches stay. The tab the
    /// workbook opens on moves to the next visible sheet to the right of
    /// the sheet, else to its left.
    ///
    /// Refused, with nothing changed: the last sheet, the last visible one,
    /// a sheet that holds a slicer or a timeline, and a sheet another part
    /// refers to in a way this library does not rewrite.
    pub fn remove_sheet(&mut self, name: &str) -> Result<()> {
        let position = self.require_sheet(name)?;
        let count = self.sheets.len();
        if count == 1 {
            return Err(Error::Refused("cannot remove the last sheet".to_owned()));
        }
        let states: Vec<SheetState> = self.sheets.iter().map(|sheet| sheet.state).collect();
        if states[position] == SheetState::Visible
            && states
                .iter()
                .filter(|state| **state == SheetState::Visible)
                .count()
                == 1
        {
            return Err(Error::Refused(
                "cannot remove the last visible sheet".to_owned(),
            ));
        }
        // Whether the workbook holds a formula is read before the sheet goes:
        // afterwards the scan may find none, and a calculation chain that
        // names the removed sheet would stay.
        self.holds_formula();
        let entry = &self.sheets[position];
        let sheet_name = entry.name.clone();
        if let Some(relationships) = self.package.get_part_rels(&entry.part)
            && relationships.items.iter().any(|relationship| {
                let rel_type = transitional_relationship_type(&relationship.rel_type);
                rel_type.ends_with("/slicer") || rel_type.ends_with("/timeline")
            })
        {
            return Err(Error::Refused(format!(
                "cannot remove sheet {sheet_name:?}: it holds a slicer or a timeline, which Excel would repair"
            )));
        }
        let sheet_id = self
            .workbook
            .sheets()
            .nth(position)
            .and_then(|record| record.sheet_id());
        let going = self.parts_with_sheet(&entry.part);
        let skip: HashSet<String> = going.iter().map(|part| part.to_lowercase()).collect();

        // The tables of the sheet go with it: their references are lost too.
        let registry = holders::registry();
        let mut tables: Vec<String> = Vec::new();
        let mut table_ids: Vec<u32> = Vec::new();
        for part in &going {
            let table_part = self
                .package
                .content_types
                .content_type_for(part)
                .is_some_and(|content_type| registry.kind_of(content_type) == Some("table"));
            if table_part
                && let Some(bytes) = self.package.get_part_shared(part)
                && let Ok(table) = Table::parse(bytes.clone())
            {
                table_ids.extend(table.id());
                for name in [table.name(), table.display_name()] {
                    if !name.is_empty() && !tables.contains(&name) {
                        tables.push(name);
                    }
                }
            }
        }
        let names = self.sheet_names();
        let order: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut changes = vec![Change::RemoveSheet { name: &sheet_name }];
        changes.extend(tables.iter().map(|name| Change::RemoveTable { name }));
        let mut needles = vec![sheet_name.clone()];
        needles.extend(tables.iter().cloned());
        let ctx = Context {
            class: Class::Remove,
            verb: "remove",
            changes,
            order: Order(&order),
            sheet: &sheet_name,
            to: None,
            sheet_id,
            table_ids,
            needles,
        };
        let mut plan = Plan::default();
        self.plan_parts(&mut plan, &ctx, &skip)?;
        self.plan_link_targets(&mut plan, &ctx, &skip);
        let removed = position as u32;
        self.plan_names(&mut plan, Some(&ctx), &move |local| match local {
            local if local == removed => None,
            local if local > removed => Some(local - 1),
            local => Some(local),
        })?;
        let mut records = self.workbook.sheet_elements();
        records.remove(position);
        plan.sheets = Some(records);

        // The tabs follow the sheets, and the sheet that was in view hands
        // the view to the next visible one.
        let (active, first) = self.view_tabs();
        let after = |old: usize| if old > position { old - 1 } else { old };
        let mut hidden_states = states.clone();
        hidden_states[position] = SheetState::Hidden;
        let successor = self.next_visible(position, &hidden_states);
        let active_after = if active == position {
            successor.map_or(0, after)
        } else {
            after(active)
        };
        let first_after = if first == position {
            active_after
        } else {
            after(first)
        };
        self.plan_view_tabs(&mut plan, active_after, first_after);
        if active == position
            && let Some(successor) = successor
        {
            self.plan_tab_selected(&mut plan, successor, true)?;
        }
        plan.removed = going.iter().cloned().collect();
        let app = self.app_without_sheet_names();
        let relationship_id = entry.relationship_id.clone();
        self.package
            .remove_relationships_where(&self.workbook_part.clone(), |relationship| {
                relationship.id == relationship_id
            });
        self.commit(plan, app);
        self.sheets.remove(position);
        self.recalculate_after_remove();
        Ok(())
    }

    /// After a sheet is removed, the graph is forgotten (it knows the sheets
    /// by position and name) and the formulas that read it, now `#REF!`, are
    /// calculated again: the whole workbook in automatic mode, pending in
    /// manual mode. (A rename, a move and an insertion change no value but
    /// `SHEET()` and 3D spans, and only forget the graph.)
    /// A calculation that cannot be made leaves the save to ask Excel.
    fn recalculate_after_remove(&mut self) {
        self.calc.invalidate();
        self.calc.first_complete = true;
        if self.calc.mode == crate::Calculation::Automatic {
            if self
                .calculate(false, crate::CalcOptions::default())
                .is_err()
            {
                self.require_calculation();
            }
        } else {
            self.calc.pending = true;
        }
    }

    /// The parts that go with a sheet's part: those only it, or only parts
    /// that go, relate to.
    fn parts_with_sheet(&self, sheet_part: &str) -> Vec<String> {
        let stored: HashMap<String, &String> = self
            .package
            .parts
            .keys()
            .map(|part| (part.to_lowercase(), part))
            .collect();
        // Who relates to each part.
        let mut incoming: HashMap<String, HashSet<String>> = HashMap::new();
        let mut outgoing: HashMap<String, Vec<String>> = HashMap::new();
        let mut relate = |owner: &str, relationships: &oxoffice_opc::Relationships| {
            for relationship in &relationships.items {
                if is_external(relationship) || relationship.target.starts_with('#') {
                    continue;
                }
                let target = OpcPackage::resolve_rel_target(
                    if owner == "/" { "/" } else { owner },
                    &relationship.target,
                )
                .to_lowercase();
                incoming
                    .entry(target.clone())
                    .or_default()
                    .insert(owner.to_lowercase());
                outgoing
                    .entry(owner.to_lowercase())
                    .or_default()
                    .push(target);
            }
        };
        relate("/", &self.package.package_rels);
        for (owner, relationships) in &self.package.part_rels {
            relate(owner, relationships);
        }
        let sheet = sheet_part.to_lowercase();
        let mut reach: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::from([sheet.clone()]);
        let mut queue = vec![sheet.clone()];
        while let Some(part) = queue.pop() {
            for target in outgoing.get(&part).into_iter().flatten() {
                if seen.insert(target.clone()) {
                    reach.push(target.clone());
                    queue.push(target.clone());
                }
            }
        }
        let mut going: HashSet<String> = HashSet::from([sheet]);
        loop {
            let before = going.len();
            for part in &reach {
                if !going.contains(part)
                    && incoming
                        .get(part)
                        .is_some_and(|owners| owners.iter().all(|owner| going.contains(owner)))
                {
                    going.insert(part.clone());
                }
            }
            if going.len() == before {
                break;
            }
        }
        let mut parts: Vec<String> = going
            .iter()
            .filter_map(|part| stored.get(part).map(|part| (*part).clone()))
            .collect();
        parts.sort();
        parts
    }

    /// Moves a sheet to the 0-based tab position `to` (its position once
    /// moved). A name scoped to a sheet keeps its sheet, the tab the
    /// workbook opens on stays on its sheet (Excel opens its own moves on the
    /// moved sheet; a library does not move the view), and a 3D reference
    /// keeps its text and spans the sheets between its ends in the new
    /// order, unless the moved sheet is an end that crosses the other: that
    /// end becomes its former neighbour inside the span, as Excel does.
    ///
    /// Refused: a position past the last tab, and a chartsheet or dialog
    /// sheet that a 3D reference would span in its new place.
    pub fn move_sheet(&mut self, name: &str, to: usize) -> Result<()> {
        let from = self.require_sheet(name)?;
        let count = self.sheets.len();
        if to >= count {
            return Err(Error::InvalidArgument(format!(
                "position {to} is past the last tab: the workbook has {count} sheets, numbered from 0"
            )));
        }
        if from == to {
            return Ok(());
        }
        // `old_at[new]` is where the sheet now at `new` was.
        let mut old_at: Vec<usize> = (0..count).collect();
        let moved = old_at.remove(from);
        old_at.insert(to, moved);
        let mut new_at = vec![0; count];
        for (new, old) in old_at.iter().enumerate() {
            new_at[*old] = new;
        }
        if self.sheets[from].kind != SheetKind::Worksheet {
            self.refuse_spanning(from, to)?;
        }
        // A 3D span whose end crosses the other when it moves changes its
        // text (oracle Q22).
        let names = self.sheet_names();
        let order: Vec<&str> = names.iter().map(String::as_str).collect();
        let sheet_name = names[from].clone();
        let ctx = Context {
            class: Class::Move,
            verb: "move",
            changes: vec![Change::MoveSheet {
                name: &sheet_name,
                to,
            }],
            order: Order(&order),
            sheet: &sheet_name,
            to: None,
            sheet_id: None,
            table_ids: Vec::new(),
            needles: vec![sheet_name.clone()],
        };
        let mut plan = Plan::default();
        self.plan_parts(&mut plan, &ctx, &HashSet::new())?;
        self.plan_link_targets(&mut plan, &ctx, &HashSet::new());
        let map = new_at.clone();
        self.plan_names(&mut plan, Some(&ctx), &move |local| {
            Some(map.get(local as usize).map_or(local, |new| *new as u32))
        })?;
        let records = self.workbook.sheet_elements();
        plan.sheets = Some(old_at.iter().map(|old| records[*old].clone()).collect());
        let (active, first) = self.view_tabs();
        self.plan_view_tabs(&mut plan, new_at[active], new_at[first]);
        let app = self.app_without_sheet_names();
        self.commit(plan, app);
        let entry = self.sheets.remove(from);
        self.sheets.insert(to, entry);
        self.calc.invalidate();
        Ok(())
    }

    /// Refuses the move of a sheet that holds no cells into a 3D span.
    fn refuse_spanning(&self, from: usize, to: usize) -> Result<()> {
        let mut spans: Vec<(String, String)> = Vec::new();
        let targets = ["f", "formula", "formula1", "formula2"].map(|element| Target {
            element,
            attribute: None,
        });
        let registry = holders::registry();
        let none = Plan::default();
        for part in self.package.parts.keys() {
            let kind = self
                .package
                .content_types
                .content_type_for(part)
                .and_then(|content_type| registry.kind_of(content_type));
            if !matches!(kind, Some("worksheet" | "chart" | "table")) {
                continue;
            }
            let bytes = self.current_bytes(&none, part)?;
            let _ = rewrite_values::<OxmlError>(&bytes, &targets, |_, value| {
                if let Some(text) = value {
                    spans.extend(sheet_spans(text));
                }
                Ok(Edit::Keep)
            });
        }
        for name in self.workbook.defined_name_elements() {
            spans.extend(sheet_spans(&name.text()));
        }
        let names = self.sheet_names();
        let lookup = |name: &str| names.iter().position(|sheet| same(sheet, name));
        let mut after = names.clone();
        let moved = after.remove(from);
        after.insert(to, moved);
        let lookup_after = |name: &str| after.iter().position(|sheet| same(sheet, name));
        for (first, last) in spans {
            let (Some(a), Some(b), Some(c), Some(d)) = (
                lookup(&first),
                lookup(&last),
                lookup_after(&first),
                lookup_after(&last),
            ) else {
                continue;
            };
            let before = (a.min(b)..=a.max(b)).contains(&from);
            let now = (c.min(d)..=c.max(d)).contains(&to);
            if !before && now {
                return Err(Error::Refused(format!(
                    "cannot move sheet {:?} there: the 3D reference {first}:{last} would span it, and a {} is no part of one",
                    self.sheets[from].name,
                    self.sheets[from].kind.as_str()
                )));
            }
        }
        Ok(())
    }

    /// Inserts an empty sheet at the 0-based tab position `at` (`at` equal
    /// to the number of sheets adds it after the others) and gives it to
    /// edit. The name follows the rules of [`Workbook::add_sheet`]. A name
    /// scoped to a sheet keeps its sheet, the tab the workbook opens on stays
    /// on its sheet, and a 3D reference spans the new sheet when it is
    /// between its ends.
    pub fn insert_sheet(&mut self, name: &str, at: usize) -> Result<WorksheetMut<'_>> {
        let count = self.sheets.len();
        if at > count {
            return Err(Error::InvalidArgument(format!(
                "position {at} is past the end: the workbook has {count} sheets, numbered from 0"
            )));
        }
        check_sheet_name(name, self.sheets.iter().map(|sheet| sheet.name.as_str()))?;
        let is_strict = self.workbook.is_strict();
        let (directory, _) = self
            .workbook_part
            .rsplit_once('/')
            .unwrap_or(("", &self.workbook_part));
        let number = (1..)
            .find(|number| {
                !self
                    .package
                    .contains_part(&format!("{directory}/worksheets/sheet{number}.xml"))
            })
            .expect("a free sheet number");
        let part = format!("{directory}/worksheets/sheet{number}.xml");
        let target = format!("worksheets/sheet{number}.xml");

        // What can fail goes first: nothing changes until it has passed.
        let app = self.app_without_sheet_names();
        let mut plan = Plan::default();
        if at < count {
            self.plan_names(&mut plan, None, &move |local| {
                Some(if local as usize >= at {
                    local + 1
                } else {
                    local
                })
            })?;
            let (active, first) = self.view_tabs();
            let shift = |tab: usize| if tab >= at { tab + 1 } else { tab };
            self.plan_view_tabs(&mut plan, shift(active), shift(first));
        }

        let rel_type = if is_strict {
            strict(rel_types::WORKSHEET)
        } else {
            rel_types::WORKSHEET
        };
        let relationship_id = self
            .package
            .get_or_create_part_rels(&self.workbook_part)
            .add(rel_type, &target);
        self.package
            .set_part(&part, sheet_template(SHEET, is_strict).into_bytes());
        self.package
            .content_types
            .add_override(&part, content_types::WORKSHEET);
        let record = self.workbook.sheet_record(
            &xstring::encode(name),
            self.workbook.next_sheet_id(),
            &relationship_id,
        );
        if at == count {
            self.workbook.push_sheet(record);
        } else {
            let mut records = self.workbook.sheet_elements();
            records.insert(at, record);
            plan.sheets = Some(records);
        }
        self.commit(plan, app);
        self.sheets
            .insert(at, SheetEntry::added(name, relationship_id, part));
        self.calc.invalidate();
        Ok(WorksheetMut {
            workbook: self,
            position: at,
        })
    }

    /// The sheet the workbook opens on (`workbookView activeTab`); none for a
    /// workbook that lists no sheet.
    pub fn active_sheet(&self) -> Option<Worksheet<'_>> {
        let (active, _) = self.view_tabs();
        self.sheet_at(active)
    }

    /// Makes the sheet `name` the one the workbook opens on: `activeTab` of
    /// the workbook view, and `tabSelected` on that sheet's view alone (a
    /// selection of several tabs, which Excel treats as a group, ends). When
    /// the tab bar would open scrolled past the tab (`firstSheet` after it),
    /// it opens at the tab.
    ///
    /// Refused: a hidden or very hidden sheet, which Excel cannot open on.
    pub fn set_active_sheet(&mut self, name: &str) -> Result<()> {
        let position = self.require_sheet(name)?;
        let entry = &self.sheets[position];
        if entry.state != SheetState::Visible {
            return Err(Error::Refused(format!(
                "the sheet {:?} is {}: a workbook cannot open on a hidden sheet, show it first",
                entry.name,
                entry.state.as_str()
            )));
        }
        let (_, first) = self.view_tabs();
        let mut plan = Plan::default();
        self.plan_view_tabs(&mut plan, position, first.min(position));
        // Every sheet is read before any is changed: a sheet that cannot be
        // read refuses the call and nothing changes.
        let mut views = Vec::new();
        for other in 0..self.sheets.len() {
            let selected = other == position;
            if self.sheets[other].kind != SheetKind::Worksheet {
                // A chart, dialog or macro sheet: its views say it, or not.
                self.plan_tab_selected(&mut plan, other, selected)?;
                continue;
            }
            let sheet = self.sheet_at(other).expect("a sheet at its position");
            let before = sheet.root_child("sheetViews")?;
            let prefix = sheet.index()?.1.prefix.clone().unwrap_or_default();
            let after = set_tab_selected(before.clone(), &prefix, selected);
            if before != after {
                views.push((other, before, after));
            }
        }
        if views.is_empty() && plan.parts.is_empty() && plan.book_views.is_none() {
            return Ok(());
        }
        for (other, before, after) in views {
            if let Some(mut sheet) = self.sheet_at_mut(other) {
                sheet.stage_child("sheetViews", &before, after);
            }
        }
        self.commit(plan, None);
        Ok(())
    }

    /// Hides or shows a sheet. Hiding the sheet the workbook opens on moves
    /// the tab to the next visible sheet to its right, else to its left.
    /// Refused: hiding the last visible sheet.
    pub fn set_sheet_state(&mut self, name: &str, state: SheetState) -> Result<()> {
        let position = self.require_sheet(name)?;
        if self.sheets[position].state == state {
            return Ok(());
        }
        let mut states: Vec<SheetState> = self.sheets.iter().map(|sheet| sheet.state).collect();
        states[position] = state;
        if !states.contains(&SheetState::Visible) {
            return Err(Error::Refused(
                "cannot hide the last visible sheet".to_owned(),
            ));
        }
        let mut plan = Plan::default();
        let mut records = self.workbook.sheet_elements();
        records[position].tag.set(
            "state",
            (state != SheetState::Visible).then(|| state.as_str()),
        );
        plan.sheets = Some(records);
        let (active, first) = self.view_tabs();
        if state != SheetState::Visible && active == position {
            let successor = self
                .next_visible(position, &states)
                .expect("a visible sheet is left");
            self.plan_view_tabs(&mut plan, successor, first);
            self.plan_tab_selected(&mut plan, position, false)?;
            self.plan_tab_selected(&mut plan, successor, true)?;
        }
        self.commit(plan, None);
        self.sheets[position].state = state;
        Ok(())
    }
}

impl WorksheetMut<'_> {
    /// Renames this sheet: [`Workbook::rename_sheet`].
    pub fn rename(&mut self, to: &str) -> Result<()> {
        let name = self.name().to_owned();
        self.workbook.rename_sheet(&name, to)
    }

    /// Hides or shows this sheet: [`Workbook::set_sheet_state`].
    pub fn set_state(&mut self, state: SheetState) -> Result<()> {
        let name = self.name().to_owned();
        self.workbook.set_sheet_state(&name, state)
    }

    /// Moves this sheet to the tab position `to`: [`Workbook::move_sheet`].
    /// The sheet is now at `to`.
    pub fn move_to(&mut self, to: usize) -> Result<()> {
        let name = self.name().to_owned();
        self.workbook.move_sheet(&name, to)?;
        self.position = to;
        Ok(())
    }
}

/// The formulas of a VML drawing (`<x:FmlaLink>Sheet1!$A$1</x:FmlaLink>`),
/// read leniently: VML is not always well-formed XML. Only refusals come
/// out of it.
fn scan_vml(
    bytes: &[u8],
    ctx: &Context<'_>,
    holders: &[&Holder],
    part: &str,
    home: &str,
) -> std::result::Result<(), Stop> {
    let text = String::from_utf8_lossy(bytes);
    for holder in holders {
        let mut rest: &str = &text;
        while let Some(found) = rest.find(&format!(":{}>", holder.element)) {
            rest = &rest[found + holder.element.len() + 2..];
            let value = rest.split('<').next().unwrap_or("");
            ctx.edit(part, home, holder, Some(value.trim()))?;
        }
    }
    Ok(())
}
