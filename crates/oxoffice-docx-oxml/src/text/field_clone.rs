//! Cloning a field and its nested fields without recursion.

use super::*;

// Every owned Field edge that can repeat without consuming a resource depth
// is scheduled here. Immutable source/span and ordered paragraph owners retain
// their existing Arc sharing. Other run payloads retain their existing Clone.
enum FieldCloneStep<'a> {
    Enter(&'a Field, Option<&'a Field>),
    Finish(&'a Field, Option<&'a Field>, usize),
}

impl Clone for Field {
    fn clone(&self) -> Self {
        // No receipt registry is entered by an ordinary clone, so this path
        // has no fallible producer operation beyond the existing allocations.
        self.clone_fields(None, None)
            .expect("ordinary Field clone has no receipt producer")
    }
}

impl Field {
    pub(super) fn clone_fields(
        &self,
        frozen: Option<&Field>,
        mut work: Option<&mut WordOperationWork>,
    ) -> Result<Self> {
        let mut pending = vec![FieldCloneStep::Enter(self, frozen)];
        let mut completed = Vec::new();
        while let Some(step) = pending.pop() {
            match step {
                FieldCloneStep::Enter(field, frozen) => {
                    let children = field.owned_clone_children();
                    let frozen_children = frozen.map(Field::owned_clone_children);
                    let same_slots = frozen_children
                        .as_ref()
                        .is_some_and(|frozen| frozen.len() == children.len());
                    pending.push(FieldCloneStep::Finish(field, frozen, completed.len()));
                    pending.extend(
                        children
                            .into_iter()
                            .enumerate()
                            .rev()
                            .map(|(index, child)| {
                                FieldCloneStep::Enter(
                                    child,
                                    same_slots.then(|| {
                                        frozen_children.as_ref().expect("checked clone slots")
                                            [index]
                                    }),
                                )
                            }),
                    );
                }
                FieldCloneStep::Finish(field, frozen, start) => {
                    let mut children = completed.split_off(start).into_iter();
                    let mut cloned = field.clone_with_children(&mut children);
                    debug_assert!(children.next().is_none(), "unconsumed field clone slot");
                    if let Some(work) = work.as_deref_mut() {
                        work.template_mint_field(field, frozen, &mut cloned)?;
                    }
                    completed.push(cloned);
                }
            }
        }
        Ok(completed.pop().expect("root field clone"))
    }

    pub(crate) fn prepare_template_in(
        &self,
        frozen: Option<&Field>,
        normalize: bool,
        work: &mut WordOperationWork,
    ) -> Result<Self> {
        fn normalize_field(field: &mut Field, work: &mut WordOperationWork) -> Result<()> {
            for argument in field.instruction.arguments.iter_mut().chain(
                field
                    .instruction
                    .switches
                    .iter_mut()
                    .filter_map(|switch| switch.argument.as_mut()),
            ) {
                for child in argument.nested_fields_mut() {
                    normalize_field(child, work)?;
                }
            }
            let count = field.cached_fields_in_source_order().len();
            for index in 0..count {
                let child = field.cached_field_mut(index).ok_or_else(|| {
                    OxmlError::InvalidValue(
                        "current field preparation lost its actual cached slot".into(),
                    )
                })?;
                normalize_field(child, work)?;
            }
            field.normalize_cached_result_owner_in(work)
        }
        let mut current = self.clone_fields(frozen, Some(work))?;
        if normalize {
            normalize_field(&mut current, work)?;
        }
        Ok(current)
    }
}

impl Field {
    /// Whether a piece this field holds answers: `raw` is asked of its
    /// stored source and of a pending ordered result, `run` of every result
    /// run it keeps (a new field's, a simple field's, the typed and parsed
    /// ones), and nested result fields are asked the same. A walk that must
    /// not miss what a field result shows (an `INCLUDEPICTURE` result) asks
    /// here.
    pub(crate) fn any_held_piece(
        &self,
        raw: &dyn Fn(&[u8]) -> bool,
        run: &dyn Fn(&CT_R) -> bool,
    ) -> bool {
        let source = match self.source.as_ref() {
            FieldSource::Parsed { raw_xml, .. } => raw(raw_xml),
            FieldSource::New { cached_runs, .. } => cached_runs.iter().flatten().any(run),
        };
        source
            || self
                .ordered_result
                .as_ref()
                .is_some_and(|ordered| raw(&ordered.normalized_xml))
            || [
                &self.simple_cached_runs,
                &self.typed_cached_runs,
                &self.parsed_cached_runs,
            ]
            .into_iter()
            .flatten()
            .flatten()
            .any(run)
            || self
                .cached_fields
                .iter()
                .any(|(_, nested)| nested.any_held_piece(raw, run))
    }
}

impl Field {
    /// The direct formatting of the run that opens this field, read from its
    /// source. A field that stores no result, such as a legacy checkbox
    /// saved by Word, draws with it.
    pub fn begin_run_properties(&self) -> Option<CT_RPr> {
        let FieldSource::Parsed {
            raw_xml,
            word_prefixes,
            ..
        } = self.source.as_ref()
        else {
            return None;
        };
        // Entries starting with NUL carry namespace bindings, the rest are the
        // prefixes bound to the main namespace.
        let mut prefixes: Vec<String> = word_prefixes
            .iter()
            .filter(|entry| !entry.starts_with('\0'))
            .cloned()
            .collect();
        if prefixes.is_empty() {
            prefixes.push("w".to_owned());
        }
        let mut reader = Reader::from_reader(raw_xml.as_slice());
        let mut buf = Vec::new();
        let mut in_run = false;
        loop {
            match reader.read_event_into(&mut buf).ok()? {
                Event::Start(start) if !in_run => {
                    in_run = matches_local_name(start.name().as_ref(), b"r");
                }
                Event::Start(start) if matches_local_name(start.name().as_ref(), b"rPr") => {
                    return CT_RPr::from_xml_with_prefixes(&mut reader, &prefixes).ok();
                }
                // The run's first child is not its properties: it has none.
                Event::Start(_) | Event::Empty(_) | Event::End(_) if in_run => return None,
                Event::Eof => return None,
                _ => {}
            }
            buf.clear();
        }
    }

    fn owned_clone_children(&self) -> Vec<&Field> {
        let mut children = Vec::new();
        for argument in self.instruction.arguments.iter().chain(
            self.instruction
                .switches
                .iter()
                .filter_map(|switch| switch.argument.as_ref()),
        ) {
            children.extend(argument.nested_fields());
        }
        children.extend(self.cached_fields.iter().map(|(_, child)| child));
        for runs in [
            &self.simple_cached_runs,
            &self.typed_cached_runs,
            &self.parsed_cached_runs,
        ]
        .into_iter()
        .flatten()
        {
            for run in runs {
                for content in &run.content {
                    if let RunContent::Field(child) = content {
                        children.push(child);
                    }
                }
            }
        }
        children
    }

    fn clone_with_children(&self, children: &mut std::vec::IntoIter<Field>) -> Self {
        let instruction = FieldInstruction {
            raw: self.instruction.raw.clone(),
            name: self.instruction.name.clone(),
            arguments: self
                .instruction
                .arguments
                .iter()
                .map(|argument| clone_field_argument(argument, children))
                .collect(),
            switches: self
                .instruction
                .switches
                .iter()
                .map(|switch| FieldSwitch {
                    name: switch.name.clone(),
                    argument: switch
                        .argument
                        .as_ref()
                        .map(|argument| clone_field_argument(argument, children)),
                })
                .collect(),
        };
        let cached_fields = self
            .cached_fields
            .iter()
            .map(|(range, _)| {
                (
                    range.clone(),
                    children.next().expect("cached field clone slot"),
                )
            })
            .collect();
        let simple_cached_runs = self
            .simple_cached_runs
            .as_ref()
            .map(|runs| clone_field_runs(runs, children));
        let typed_cached_runs = self
            .typed_cached_runs
            .as_ref()
            .map(|runs| clone_field_runs(runs, children));
        let parsed_cached_runs = self
            .parsed_cached_runs
            .as_ref()
            .map(|runs| clone_field_runs(runs, children));
        Self {
            instruction,
            cached_result: self.cached_result.clone(),
            dirty: self.dirty,
            locked: self.locked,
            legacy_form: self.legacy_form.clone(),
            legacy_form_parse_error: self.legacy_form_parse_error,
            legacy_reset_default: self.legacy_reset_default.clone(),
            legacy_text_default: self.legacy_text_default.clone(),
            legacy_result_published: self.legacy_result_published,
            derived_parent_cache: self.derived_parent_cache.clone(),
            legacy_author: self.legacy_author.clone(),
            nested_order: self.nested_order.clone(),
            cached_fields,
            simple_cached_runs,
            typed_cached_runs,
            checked_payload_source_bytes: self.checked_payload_source_bytes,
            typed_cached_comment_ranges: self.typed_cached_comment_ranges.clone(),
            parsed_cached_comment_ranges: self.parsed_cached_comment_ranges.clone(),
            parsed_cached_runs,
            ordered_result: self.ordered_result.clone(),
            source: Arc::clone(&self.source),
            template_word_receipt: self.template_word_receipt.clone(),
            span: self.span.as_ref().map(Arc::clone),
        }
    }
}

fn clone_field_argument(
    argument: &FieldArgument,
    children: &mut std::vec::IntoIter<Field>,
) -> FieldArgument {
    match argument {
        FieldArgument::Text(text) => FieldArgument::Text(text.clone()),
        FieldArgument::Nested(_) => FieldArgument::Nested(Box::new(
            children.next().expect("instruction field clone slot"),
        )),
        FieldArgument::Joined(pieces) => FieldArgument::Joined(
            pieces
                .iter()
                .map(|piece| clone_field_argument(piece, children))
                .collect(),
        ),
    }
}

fn clone_field_runs(runs: &[CT_R], children: &mut std::vec::IntoIter<Field>) -> Vec<CT_R> {
    runs.iter()
        .map(|run| CT_R {
            properties: run.properties.clone(),
            content: run
                .content
                .iter()
                .map(|content| match content {
                    RunContent::Field(_) => {
                        RunContent::Field(Box::new(children.next().expect("run field clone slot")))
                    }
                    content => content.clone(),
                })
                .collect(),
            extra_xml: run.extra_xml.clone(),
            extra_xml_positions: run.extra_xml_positions.clone(),
            alt_drawings: run.alt_drawings.clone(),
        })
        .collect()
}
