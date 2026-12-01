//! Form operations on the body blocks that hold their targets: the targeted
//! controls and legacy form fields are read from their blocks, the plan is
//! today's, and each changed block is swapped in place, all in one edit.

use super::form_plan::apply_binding_groups;
use super::form_state::read_physical_control;
use super::*;
use crate::field::{
    header_legacy_infos, legacy_block_infos, set_header_legacy_values, set_legacy_block_values,
};
use crate::{EditUnit, StoryId};

/// What a form operation made in place answers: its counts, and the root
/// stories of the header and footer parts it wrote, whose owners the caller
/// reads again.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormEdit {
    pub counts: Vec<usize>,
    pub stories: Vec<StoryId>,
}

/// What a form operation plans once its targets are selected.
pub(super) enum FormPlanner<'a> {
    Fill(&'a [FormFieldAssignment]),
    Reset,
}

impl Document {
    /// Make a form operation on the direct body blocks that hold its targets
    /// (`EditUnit::BodyBlocks`, one unit per changed block) and on the custom
    /// XML items its bound controls write (`EditUnit::Parts`), and answer its
    /// counts.
    ///
    /// A header or footer part that holds a target is written whole, under
    /// `EditUnit::Parts`.
    ///
    /// A legacy form field is found by its ordinal among the legacy fields
    /// the typed blocks hold, counted block by block, and set in its block
    /// (a header or footer field, in its part).
    ///
    /// `Ok(None)` changes nothing and leaves the operation to the staged
    /// route: a legacy field of a text box, a shape, a note or a comment, a
    /// call that writes a block as a control and as a legacy field at once
    /// or a legacy field inside a control it writes, a tag a note or a
    /// comment names, a body that cannot be saved after a typed edit, and a
    /// block that does not read back as it writes. A refusal leaves the
    /// document as it was.
    pub(super) fn form_in_blocks(
        &mut self,
        rules: &[FormFieldRule],
        planner: FormPlanner<'_>,
        date_names_fallback: Option<&str>,
    ) -> Result<Option<FormEdit>> {
        let assignments = match &planner {
            FormPlanner::Fill(assignments) => *assignments,
            FormPlanner::Reset => &[],
        };
        let mut tags = Vec::<String>::new();
        let mut legacy_targets = Vec::<(String, usize)>::new();
        for target in rules
            .iter()
            .map(|rule| &rule.target)
            .chain(assignments.iter().map(|assignment| &assignment.target))
        {
            match target {
                FormFieldTarget::ContentControlTag(tag) => {
                    if !tags.contains(tag) {
                        tags.push(tag.clone());
                    }
                }
                FormFieldTarget::Legacy {
                    source_part,
                    ordinal,
                } => {
                    let key = (source_part.clone(), *ordinal);
                    if !legacy_targets.contains(&key) {
                        legacy_targets.push(key);
                    }
                }
            }
        }
        if self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let story_parts = if tags.is_empty() {
            Vec::new()
        } else {
            let Some(parts) = self.header_parts_naming_control_tags(&tags)? else {
                return Ok(None);
            };
            parts
        };
        // The legacy fields the call names: a body field is found among the
        // typed blocks, a header or footer field in its part.
        let mut legacy = Vec::new();
        let mut body_sites = Vec::new();
        let mut legacy_headers = Vec::<(String, StoryKind, Vec<u8>)>::new();
        let mut header_fields = Vec::new();
        let body_ordinals = legacy_targets
            .iter()
            .filter(|(part, _)| *part == self.doc_part_name)
            .map(|(_, ordinal)| *ordinal)
            .collect::<Vec<_>>();
        if !body_ordinals.is_empty() {
            let Some(sites) = self.body_legacy_form_sites(&body_ordinals) else {
                return Ok(None);
            };
            for site in &sites {
                legacy.push(legacy_field(&site.info, &site.default));
            }
            body_sites = sites;
        }
        for (part, _) in legacy_targets
            .iter()
            .filter(|(part, _)| *part != self.doc_part_name)
        {
            if legacy_headers.iter().any(|(name, _, _)| name == part) {
                continue;
            }
            // A part that is no header or footer (a note, a comment, a part
            // the package lacks) is the staged route's; an error reading a
            // header is the staged route's too, and it is reported.
            let Some(found) = self.header_legacy_form_fields(part)? else {
                return Ok(None);
            };
            for (info, default) in &found.fields {
                legacy.push(legacy_field(info, default));
            }
            legacy_headers.push((part.clone(), found.root, found.xml));
            header_fields.push((part.clone(), found.fields));
        }
        // Every control of a block that names a tag, read as the staged route
        // reads the whole part: a block stands for its part, and the ordinal
        // counts the controls of the block.
        let mut blocks = Vec::new();
        let mut controls = Vec::new();
        for slot in self.body_slots_with_control_tags(&tags) {
            let Some(part) = self.body_block_part(slot)? else {
                return Ok(None);
            };
            let key = format!("{}#{slot}", self.doc_part_name);
            let elems = index_elements(&part.xml)?;
            for (ordinal, range) in Self::part_form_controls(&part.xml, StoryKind::Body)?
                .iter()
                .enumerate()
            {
                let elem = elems
                    .iter()
                    .find(|elem| {
                        elem.word && elem.local == b"sdt" && elem.range.start == range.start
                    })
                    .ok_or_else(|| form_fault("stale form target"))?;
                controls.push(read_physical_control(
                    &part.xml, &elems, elem, &key, ordinal,
                )?);
            }
            blocks.push((slot, key, part));
        }
        // A header or footer part is read whole, as the staged route reads it:
        // its cost is its own.
        let mut headers = Vec::new();
        for (name, root) in story_parts {
            let xml = self
                .package
                .get_part(&name)
                .ok_or_else(|| form_fault(format!("form story part {name} is missing")))?
                .to_vec();
            let elems = index_elements(&xml)?;
            for (ordinal, range) in Self::part_form_controls(&xml, root)?.iter().enumerate() {
                let elem = elems
                    .iter()
                    .find(|elem| {
                        elem.word && elem.local == b"sdt" && elem.range.start == range.start
                    })
                    .ok_or_else(|| form_fault("stale form target"))?;
                controls.push(read_physical_control(&xml, &elems, elem, &name, ordinal)?);
            }
            headers.push((name, root, xml));
        }
        for (name, root, xml) in legacy_headers {
            if !headers.iter().any(|(seen, _, _)| *seen == name) {
                headers.push((name, root, xml));
            }
        }
        let mut state = FormState {
            doc_part: self.doc_part_name.clone(),
            controls,
            legacy,
            anchors: Vec::new(),
        }
        .with_date_names_fallback(date_names_fallback);
        let selections = select_rules(self, &mut state, rules)?;
        let plan = match planner {
            FormPlanner::Fill(assignments) => plan_fill(self, &state, assignments, &selections)?,
            FormPlanner::Reset => plan_reset(self, &state, rules, &selections)?,
        };
        let placeholder_styles = placeholder_style_ids(&self.styles);
        let mut swaps = Vec::new();
        let mut same_declarations = true;
        // A legacy field inside a control the call rewrites could change the
        // ordinals of the fields after it, or be a target itself: the staged
        // route reads the anchors of the whole part for that.
        if !plan.legacy.is_empty() {
            let holds_legacy = |xml: &[u8], part: &str| {
                plan.patches
                    .iter()
                    .filter(|patch| patch.part == part)
                    .any(|patch| {
                        state
                            .controls
                            .iter()
                            .find(|control| {
                                control.part == patch.part && control.ordinal == patch.ordinal
                            })
                            .is_none_or(|control| {
                                xml.get(control.start..control.end)
                                    .is_none_or(contains_legacy_data)
                            })
                    })
            };
            if blocks
                .iter()
                .any(|(_, key, part)| holds_legacy(&part.xml, key))
                || headers.iter().any(|(name, _, xml)| holds_legacy(xml, name))
            {
                return Ok(None);
            }
        }
        let mut legacy_blocks = Vec::<(usize, Vec<(usize, crate::LegacyFormFieldValue)>)>::new();
        for write in plan
            .legacy
            .iter()
            .filter(|write| write.part == self.doc_part_name)
        {
            let site = body_sites
                .iter()
                .find(|site| site.info.ordinal == write.ordinal)
                .ok_or_else(|| form_fault("stale form target"))?;
            if blocks.iter().any(|(slot, _, _)| *slot == site.slot) {
                return Ok(None);
            }
            match legacy_blocks
                .iter_mut()
                .find(|(slot, _)| *slot == site.slot)
            {
                Some((_, writes)) => writes.push((site.local, write.value.clone())),
                None => legacy_blocks.push((site.slot, vec![(site.local, write.value.clone())])),
            }
        }
        for (slot, writes) in &legacy_blocks {
            let Some(part) = self.body_block_part(*slot)? else {
                return Ok(None);
            };
            let original = &self.document.body.content[*slot];
            let Ok(expected) = legacy_block_infos(original) else {
                return Ok(None);
            };
            let mut block = original.clone();
            if set_legacy_block_values(&mut block, writes).is_err() {
                return Ok(None);
            }
            let Ok(after) = self.document.body_item_xml(&block) else {
                return Ok(None);
            };
            let before = part.block_of(&part.xml);
            if before == after.as_slice() {
                continue;
            }
            let Some(parsed) = Self::reparse_body_block(&part.head, part.tail_bytes(), &after)
            else {
                return Ok(None);
            };
            let Ok(actual) = legacy_block_infos(&parsed) else {
                return Ok(None);
            };
            if !same_legacy_fields(&expected, &actual, writes) {
                return Ok(None);
            }
            same_declarations &= declares_only_word_extensions(before, &after);
            swaps.push((*slot, parsed));
        }
        for (slot, key, part) in &blocks {
            let mut located = Vec::new();
            for patch in plan.patches.iter().filter(|patch| &patch.part == key) {
                let control = state
                    .controls
                    .iter()
                    .find(|control| control.part == patch.part && control.ordinal == patch.ordinal)
                    .ok_or_else(|| form_fault("stale form target"))?;
                located.push((control.start, &patch.patch));
            }
            located.sort_by_key(|(start, _)| std::cmp::Reverse(*start));
            let mut edited = part.xml.clone();
            for (start, patch) in located {
                apply_control_patch(&mut edited, start, patch, &placeholder_styles)?;
            }
            let (before, after) = (part.block_of(&part.xml), part.block_of(&edited));
            if before == after {
                continue;
            }
            same_declarations &= declares_only_word_extensions(before, after);
            let Some(parsed) = Self::reparse_body_block(&part.head, part.tail_bytes(), after)
            else {
                return Ok(None);
            };
            swaps.push((*slot, parsed));
        }
        // The units of one edit are in slot order.
        swaps.sort_by_key(|(slot, _)| *slot);
        let mut written = Vec::new();
        for (name, root, xml) in headers {
            let mut located = Vec::new();
            for patch in plan.patches.iter().filter(|patch| patch.part == name) {
                let control = state
                    .controls
                    .iter()
                    .find(|control| control.part == patch.part && control.ordinal == patch.ordinal)
                    .ok_or_else(|| form_fault("stale form target"))?;
                located.push((control.start, &patch.patch));
            }
            located.sort_by_key(|(start, _)| std::cmp::Reverse(*start));
            let mut edited = xml.clone();
            for (start, patch) in located {
                apply_control_patch(&mut edited, start, patch, &placeholder_styles)?;
            }
            let writes = plan
                .legacy
                .iter()
                .filter(|write| write.part == name)
                .map(|write| (write.ordinal, write.value.clone()))
                .collect::<Vec<_>>();
            if !writes.is_empty() {
                let Some((_, expected)) = header_fields.iter().find(|(part, _)| *part == name)
                else {
                    return Ok(None);
                };
                let Ok(updated) = set_header_legacy_values(&edited, root, &writes) else {
                    return Ok(None);
                };
                let Ok(actual) = header_legacy_infos(&name, &updated, root) else {
                    return Ok(None);
                };
                if !same_legacy_fields(expected, &actual, &writes) {
                    return Ok(None);
                }
                edited = updated;
            }
            if edited != xml {
                written.push((name, root, edited));
            }
        }
        // One story publication reads the whole inventory and keeps the
        // owners of every other story, so a call that changes a body block
        // and a header or footer part at once keeps today's route, which
        // publishes both together.
        if !swaps.is_empty() && !written.is_empty() {
            return Ok(None);
        }
        let bindings = apply_binding_groups(self, &self.doc_part_name, &plan.bindings)?;
        if swaps.is_empty() && bindings.is_empty() && written.is_empty() {
            return Ok(Some(FormEdit {
                counts: plan.counts,
                stories: Vec::new(),
            }));
        }
        let stories = written
            .iter()
            .map(|(name, root, _)| StoryId::new(*root, name.clone(), 0))
            .collect::<Vec<_>>();
        let mut units = swaps
            .iter()
            .map(|(slot, _)| EditUnit::BodyBlocks {
                slot: *slot,
                count: 1,
            })
            .collect::<Vec<_>>();
        if !bindings.is_empty() || !written.is_empty() {
            units.push(EditUnit::Parts);
        }
        let slots = swaps.iter().map(|(slot, _)| *slot).collect::<Vec<_>>();
        self.edit_in_place(&units, |document| {
            for (slot, block) in swaps {
                document.document.body.content[slot] = block;
            }
            for (part, xml) in written
                .into_iter()
                .map(|(name, _, xml)| (name, xml))
                .chain(bindings)
            {
                document.package.set_part(&part, xml);
            }
            if slots.is_empty() {
                document.invalidate_layout_keeping_body_answer();
            } else {
                document.invalidate_layout();
            }
            Ok(())
        })?;
        if self.take_last_edit_changed() && !slots.is_empty() {
            // The kept answer of one typed insert reads that block alone; for
            // several blocks it holds only when no block changed a namespace
            // declaration.
            if let ([slot], true) = (slots.as_slice(), same_declarations) {
                // `body_block_part` answered that the body saved before the edit.
                self.keep_body_savable_after_typed_insert(*slot, true);
            }
            if same_declarations {
                self.keep_body_savable_after_swap();
            }
        }
        Ok(Some(FormEdit {
            counts: plan.counts,
            stories,
        }))
    }
}

fn legacy_field(
    info: &crate::LegacyFormFieldInfo,
    default: &Option<crate::LegacyFormFieldValue>,
) -> LegacyField {
    LegacyField {
        part: info.source_part.clone(),
        ordinal: info.ordinal,
        kind: info.kind,
        value: info.value.clone(),
        default_value: default.clone(),
        choices: info.choices.clone(),
    }
}

/// Whether the bytes of a control hold a legacy form field.
fn contains_legacy_data(control: &[u8]) -> bool {
    const MARK: &[u8] = b"ffData";
    control.windows(MARK.len()).any(|window| window == MARK)
}

type LegacyFields = [(
    crate::LegacyFormFieldInfo,
    Option<crate::LegacyFormFieldValue>,
)];

/// Whether the legacy fields of a block or a part read after a write as
/// before it, but for the values written: the same fields in the same order,
/// of the same name and kind, each written one holding its value.
fn same_legacy_fields(
    before: &LegacyFields,
    after: &LegacyFields,
    writes: &[(usize, crate::LegacyFormFieldValue)],
) -> bool {
    before.len() == after.len()
        && before
            .iter()
            .zip(after)
            .enumerate()
            .all(|(index, ((was, _), (now, _)))| {
                let same_identity = was.name == now.name
                    && was.kind == now.kind
                    && was.enabled == now.enabled
                    && was.choices == now.choices;
                match writes.iter().rev().find(|(ordinal, _)| *ordinal == index) {
                    Some((_, value)) => same_identity && now.value == *value,
                    None => same_identity && was.value == now.value,
                }
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LegacyFormFieldInfo, LegacyFormFieldKind, LegacyFormFieldValue};

    fn field(
        name: &str,
        kind: LegacyFormFieldKind,
        value: LegacyFormFieldValue,
    ) -> LegacyFormFieldInfo {
        LegacyFormFieldInfo {
            source_part: String::new(),
            ordinal: 0,
            name: Some(name.to_owned()),
            enabled: true,
            calculate_on_exit: false,
            kind,
            value,
            choices: Vec::new(),
        }
    }

    fn text(value: &str) -> LegacyFormFieldValue {
        LegacyFormFieldValue::Text(value.to_owned())
    }

    fn pair(
        fields: Vec<LegacyFormFieldInfo>,
    ) -> Vec<(LegacyFormFieldInfo, Option<LegacyFormFieldValue>)> {
        fields.into_iter().map(|field| (field, None)).collect()
    }

    type Edit = dyn Fn(&mut Vec<LegacyFormFieldInfo>);

    #[test]
    fn a_read_back_must_hold_the_same_fields_and_the_values_written() {
        let kind = LegacyFormFieldKind::TextInput;
        let before = pair(vec![
            field("a", kind, text("1")),
            field("b", kind, text("2")),
        ]);
        let writes = [(1, text("new"))];
        let after = |edit: &Edit| {
            let mut fields = vec![field("a", kind, text("1")), field("b", kind, text("new"))];
            edit(&mut fields);
            pair(fields)
        };
        assert!(same_legacy_fields(&before, &after(&|_| {}), &writes));
        let refused: [(&str, &Edit); 7] = [
            ("another field's value", &|fields| {
                fields[0].value = text("x");
            }),
            ("the value written", &|fields| {
                fields[1].value = text("old");
            }),
            ("a name", &|fields| {
                fields[0].name = Some("z".to_owned());
            }),
            ("a kind", &|fields| {
                fields[0].kind = LegacyFormFieldKind::CheckBox;
            }),
            ("the list", &|fields| {
                fields[0].choices.push("x".to_owned());
            }),
            ("a field gone", &|fields| {
                fields.pop();
            }),
            ("enabled", &|fields| {
                fields[0].enabled = false;
            }),
        ];
        for (what, edit) in refused {
            assert!(
                !same_legacy_fields(&before, &after(edit), &writes),
                "{what} is refused"
            );
        }
    }
}
