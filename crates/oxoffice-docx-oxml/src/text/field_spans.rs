//! Where the fields of a paragraph start and end in its source.

use super::*;

#[allow(non_snake_case)]
impl CT_P {
    /// Each untouched field span's source bytes, with the bytes that write its
    /// split runs as separate physical runs.
    #[doc(hidden)]
    pub fn detached_field_spans(&self) -> Result<Vec<(&[u8], Vec<u8>)>> {
        let mut spans = Vec::new();
        let mut run_idx = 0;
        while run_idx < self.runs.len() {
            let Some((end, raw, true, _)) = self.field_span_at(run_idx) else {
                run_idx += 1;
                continue;
            };
            spans.push((raw, self.detached_field_span(run_idx..end)?));
            run_idx = end;
        }
        Ok(spans)
    }

    /// Materialized source runs outside the fields of one intact physical span.
    ///
    /// The positive modeled coverage equals the vector length. Field entries
    /// are `None`. Outside entries keep their actual run shell and properties,
    /// rather than serializing the typed projection. These operation-local
    /// fragments inherit the containing paragraph's source namespace scope.
    /// An absent, changed or unproved span returns `None`.
    #[doc(hidden)]
    pub fn field_source_run_fragments_at(
        &self,
        run_idx: usize,
    ) -> Result<Option<(usize, PhysicalRunSources)>> {
        let Some((end, raw, _, _)) = self.field_span_at(run_idx) else {
            return Ok(None);
        };
        let runs = &self.runs[run_idx..end];
        let Some(field) = runs.iter().find_map(|run| match run.content.as_slice() {
            [RunContent::Field(field)] => Some(field),
            _ => None,
        }) else {
            return Ok(None);
        };
        let FieldSource::Parsed { word_prefixes, .. } = field.source.as_ref() else {
            return Ok(None);
        };
        let Some(parts) = field_span_parts(raw, word_prefixes, None, None)? else {
            return Ok(None);
        };
        if parts.len() != runs.len() {
            return Ok(None);
        }
        let mut fragments = Vec::with_capacity(parts.len());
        for (part, run) in parts.into_iter().zip(runs) {
            match part {
                FieldSpanPart::Outside(original, ranges) if original == *run => {
                    fragments.push(Some(FieldSpanPart::materialize_source(raw, &ranges)?));
                }
                FieldSpanPart::Field(_)
                    if matches!(run.content.as_slice(), [RunContent::Field(_)]) =>
                {
                    fragments.push(None);
                }
                _ => return Ok(None),
            }
        }
        Ok(Some((end - run_idx, fragments)))
    }

    /// Append the field source replacements that start at run `run_idx`, and
    /// return the number of runs they cover.
    ///
    /// A field read from a run it shared with text is replaced together with
    /// that text, as one physical span, so every field of the span can change.
    #[doc(hidden)]
    pub fn field_source_replacements_at(
        &self,
        run_idx: usize,
        output: &mut Vec<(Vec<u8>, Vec<u8>)>,
    ) -> Result<usize> {
        let mut work = WordOperationWork::model_fields(self.writer_field_roots())?;
        self.field_source_replacements_at_in(run_idx, output, &mut work)
    }

    pub(crate) fn field_source_replacements_at_in(
        &self,
        run_idx: usize,
        output: &mut Vec<(Vec<u8>, Vec<u8>)>,
        work: &mut WordOperationWork,
    ) -> Result<usize> {
        if let Some((end, raw, untouched, _)) = self.field_span_at(run_idx) {
            let replacement = if untouched {
                raw.to_vec()
            } else {
                self.detached_field_span_in(run_idx..end, work)?
            };
            output.push((raw.to_vec(), replacement));
            return Ok(end - run_idx);
        }
        for content in self.runs.get(run_idx).map_or(&[][..], |run| &run.content) {
            let RunContent::Field(field) = content else {
                continue;
            };
            let (source, replacement) = field.source_replacement_in(work)?.ok_or_else(|| {
                OxmlError::MissingElement("the source of a parsed field".to_owned())
            })?;
            output.push((source.to_vec(), replacement));
        }
        Ok(1)
    }

    /// Write the runs of one field span as separate physical runs.
    fn detached_field_span(&self, runs: std::ops::Range<usize>) -> Result<Vec<u8>> {
        let mut work = WordOperationWork::model_fields(self.writer_field_roots())?;
        self.detached_field_span_in(runs, &mut work)
    }

    fn detached_field_span_in(
        &self,
        runs: std::ops::Range<usize>,
        work: &mut WordOperationWork,
    ) -> Result<Vec<u8>> {
        let _source_scope = root_binding_scope(0);
        let owner = self
            .field_span_at(runs.start)
            .map(|(_, _, _, field)| field)
            .ok_or_else(|| OxmlError::MissingElement("detached span owner".into()))?;
        let context = match owner.source.as_ref() {
            FieldSource::Parsed { word_prefixes, .. } => field_scope_bindings(word_prefixes),
            FieldSource::New { .. } => Vec::new(),
        };
        let mut writer = Writer::new(Vec::new());
        for run in &self.runs[runs] {
            match run.content.as_slice() {
                [RunContent::Field(field)] => write_run_field(
                    &mut writer,
                    field,
                    None,
                    run.properties.as_deref(),
                    None,
                    work,
                )?,
                _ => run.write_xml_role(
                    &mut writer,
                    None,
                    XmlWriteRole::Source,
                    Some(&context),
                    Some(&work.field_xml_emission()),
                    work.template_word_capture(),
                )?,
            }
        }
        Ok(writer.into_inner())
    }

    /// The field span whose runs start at `run_idx`, while they are still the
    /// runs the reader split it into: its end, source bytes, and whether its
    /// fields are unchanged too.
    ///
    /// The reader splits a run shared by a field and text into sibling runs.
    /// While those runs, their fields and the boundaries between them are as
    /// read, the span is written back as its original bytes.
    pub(super) fn field_span_at(&self, run_idx: usize) -> Option<(usize, &[u8], bool, &Field)> {
        for lead in 0..=1 {
            let [RunContent::Field(field)] = self.runs.get(run_idx + lead)?.content.as_slice()
            else {
                continue;
            };
            let Some(span) = field.span.as_deref() else {
                continue;
            };
            let FieldSource::Parsed {
                raw_xml, owner_id, ..
            } = field.source.as_ref()
            else {
                continue;
            };
            if span.position != lead || span.field_index != 0 {
                continue;
            }
            let end = run_idx + span.runs.len();
            let runs = self.runs.get(run_idx..end)?;
            let in_place = runs.iter().zip(&span.runs).all(|(run, shape)| match shape {
                Some(shape) => run == shape,
                None => matches!(
                    run.content.as_slice(),
                    [RunContent::Field(candidate)]
                        if candidate.source_owner_id() == Some(*owner_id)
                ),
            });
            let last = end - 1;
            let inside = |at: usize| at > run_idx && at <= last;
            let bounded = has_typed_boundary_inside(
                run_idx,
                last,
                &self.comment_ranges,
                &self.bookmark_markers,
                &self.content_controls,
                &self.revisions,
                &self.hyperlinks,
            ) || self.extra_xml.iter().any(|(at, _)| inside(*at))
                || self.equations.iter().any(|(at, _, _)| inside(*at))
                || self
                    .rubies
                    .iter()
                    .any(|ruby| ruby.base_start < end && ruby.base_end > run_idx)
                || self.hyperlinks.iter().any(|hyperlink| {
                    hyperlink
                        .extra_xml
                        .iter()
                        .any(|(boundary, _, _)| inside(hyperlink.run_start + *boundary))
                });
            if !in_place || bounded {
                return None;
            }
            let unchanged = runs.iter().all(|run| match run.content.as_slice() {
                [RunContent::Field(field)] => field.is_unchanged(),
                _ => true,
            });
            return Some((end, raw_xml.as_slice(), unchanged, field));
        }
        None
    }
}
