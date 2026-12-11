//! Listing the fields of a document with their place.

use super::*;
use crate::{ContentLocation, FieldKind, StoryId, StoryRunPosition, StoryRunRange};

/// One field of a document and where it sits, as [`Document::fields`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSnapshot {
    index: usize,
    instruction: String,
    result: String,
    kind: FieldKind,
    anchor: StoryRunRange,
    spans_paragraphs: bool,
    dirty: Option<bool>,
    locked: Option<bool>,
}

impl FieldSnapshot {
    /// The position of the field in [`Document::fields`], from zero, in
    /// document order. It is not the `field_index` of
    /// [`Document::evaluate_fields`], which leaves some fields out.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The instruction as [`FieldEvaluation`] reports it, trimmed.
    pub fn instruction(&self) -> &str {
        &self.instruction
    }

    /// The stored result text; for a field that spans paragraphs, the text
    /// between its separator and its end, one line per paragraph. Empty for a
    /// field with no result.
    pub fn result(&self) -> &str {
        &self.result
    }

    /// Whether the field is a `w:fldSimple` or a `w:fldChar` sequence.
    pub fn kind(&self) -> FieldKind {
        self.kind
    }

    /// The story that holds the field's beginning.
    pub fn story(&self) -> &StoryId {
        self.anchor.start.location.story()
    }

    /// From the field's begin to its end, in the story paragraphs of
    /// [`Document::comment_anchor`]: the run that holds the field is
    /// `start.run_index..end.run_index`, counting the runs the paragraph
    /// lists. A field inside a revision, a content control or a hyperlink is
    /// anchored on the whole owner, from its start to just after it, so a
    /// comment moved onto the anchor wraps the owner.
    /// The two ends are in different paragraphs for a field that spans
    /// paragraphs.
    pub fn anchor(&self) -> &StoryRunRange {
        &self.anchor
    }

    /// Whether the field begins and ends in different paragraphs, as a table
    /// of contents does.
    pub fn spans_paragraphs(&self) -> bool {
        self.spans_paragraphs
    }

    /// The producer's update marker (`w:dirty`), when written.
    pub fn dirty(&self) -> Option<bool> {
        self.dirty
    }

    /// The field-local lock (`w:fldLock`), when written.
    pub fn locked(&self) -> Option<bool> {
        self.locked
    }
}

/// One listed field before its final number: where it sorts in its story.
struct Listed {
    paragraph: usize,
    run: usize,
    snapshot: FieldSnapshot,
}

fn position_of(accepted: &AcceptedTocRun<'_>) -> TocRunPosition {
    TocRunPosition {
        run_boundary: accepted.run_boundary,
        raw_order: accepted.raw_order,
        nested_order: accepted.nested_order,
    }
}

/// The index, among the runs the paragraph lists (the ones a story range
/// counts, those inside a revision, a control or a hyperlink included), of
/// the run at `position`.
fn run_index_at(paragraph: &CT_P, position: TocRunPosition) -> usize {
    accepted_toc_runs(paragraph)
        .iter()
        .position(|accepted| position_of(accepted) == position)
        .unwrap_or(position.run_boundary)
}

fn snapshot(field: &Field, anchor: StoryRunRange, spans_paragraphs: bool) -> FieldSnapshot {
    FieldSnapshot {
        index: 0,
        instruction: field.effective_instruction().raw,
        result: field.cached_result.clone(),
        kind: if field.is_complex() {
            FieldKind::Complex
        } else {
            FieldKind::Simple
        },
        anchor,
        spans_paragraphs,
        dirty: field.dirty,
        locked: field.locked(),
    }
}

/// The fields of one typed paragraph, each anchored on the run that holds it.
fn paragraph_fields(
    paragraph: &CT_P,
    paragraph_index: usize,
    location: &ContentLocation,
    listed: &mut Vec<Listed>,
) {
    for (run, accepted) in accepted_toc_runs(paragraph).into_iter().enumerate() {
        for content in &accepted.run.content {
            let RunContent::Field(field) = content else {
                continue;
            };
            let mut fields = Vec::new();
            collect_preorder_fields(field, false, &mut fields);
            for (field, _) in fields {
                let anchor = StoryRunRange {
                    start: StoryRunPosition {
                        location: location.clone(),
                        run_index: run,
                    },
                    end: StoryRunPosition {
                        location: location.clone(),
                        run_index: run + 1,
                    },
                };
                listed.push(Listed {
                    paragraph: paragraph_index,
                    run,
                    snapshot: snapshot(field, anchor, false),
                });
            }
        }
    }
}

/// The result of a field that spans paragraphs: the text between its
/// separator and its end, one line per paragraph.
fn spanning_result(typed: &[&CT_P], span: &DynamicTocSpan) -> String {
    let Some(first) = span.separator_paragraph else {
        return String::new();
    };
    (first..=span.end_paragraph)
        .filter_map(|index| typed.get(index))
        .zip(first..)
        .map(|(paragraph, index)| {
            accepted_toc_runs(paragraph)
                .iter()
                .filter(|accepted| {
                    let position = position_of(accepted);
                    !(index == first && position < span.result_start_position)
                        && !(index == span.end_paragraph && position >= span.result_end_position)
                })
                .map(|accepted| accepted.run.accepted_text())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Document {
    /// List every field of the document in document order, with its place.
    ///
    /// Covers the body, headers, footers, footnotes, endnotes, comments and
    /// text boxes, nested fields included. A field is a `w:fldSimple` or a
    /// `w:fldChar` sequence, which may begin and end in different paragraphs
    /// (a table of contents, an `IF` or `REF` with a paragraph mark in its
    /// result). The listing numbers its fields itself: `index` is the position
    /// in this list, not the `field_index` of [`Document::evaluate_fields`],
    /// which leaves some fields out. Read only.
    pub fn fields(&self) -> Result<Vec<FieldSnapshot>> {
        let mut candidate = self.clone_for_staging();
        candidate.prepare_staged_package()?;
        let stories = generated_story_inventory(&candidate, DynamicOwnerPolicy::AllFields)?;
        let positions = candidate.story_paragraph_positions(true)?;
        let mut result = Vec::new();
        for story in &stories {
            let mut typed = Vec::new();
            collect_body_paragraphs(&story.body, &mut typed, None);
            let locations = positions
                .iter()
                .filter(|(location, range)| {
                    location.story().part_name() == story.story.part_name()
                        && story.range.start <= range.start
                        && range.end <= story.range.end
                        && (location.story().kind() != StoryKind::TextBox
                            || story.story.kind() == StoryKind::TextBox)
                })
                .map(|(location, _)| location)
                .collect::<Vec<_>>();
            if locations.len() != typed.len() {
                return Err(Error::Other(format!(
                    "field paragraph inventory disagrees with its story: {} locations, {} paragraphs",
                    locations.len(),
                    typed.len()
                )));
            }
            let mut listed = Vec::new();
            for (index, (paragraph, location)) in typed.iter().zip(&locations).enumerate() {
                paragraph_fields(paragraph, index, location, &mut listed);
            }
            // The typed walk reads a field that opens and closes in one
            // paragraph, unless an enclosing field stays open: those it
            // misses are taken from the scan, the others skipped.
            let mut typed_count: HashMap<(usize, String), usize> = HashMap::new();
            for item in &listed {
                *typed_count
                    .entry((item.paragraph, item.snapshot.instruction.clone()))
                    .or_default() += 1;
            }
            for span in &story.spans {
                if span.begin_paragraph == span.end_paragraph {
                    let key = (
                        span.begin_paragraph,
                        Field::new(&span.instruction, "")
                            .effective_instruction()
                            .raw,
                    );
                    match typed_count.get_mut(&key) {
                        Some(count) if *count > 0 => {
                            *count -= 1;
                            continue;
                        }
                        _ => {}
                    }
                }
                let (Some(begin), Some(begin_paragraph), Some(end_paragraph)) = (
                    span.begin_run_position,
                    typed.get(span.begin_paragraph),
                    typed.get(span.end_paragraph),
                ) else {
                    continue;
                };
                let (Some(begin_location), Some(end_location)) = (
                    locations.get(span.begin_paragraph),
                    locations.get(span.end_paragraph),
                ) else {
                    continue;
                };
                let first = run_index_at(begin_paragraph, begin);
                let anchor = StoryRunRange {
                    start: StoryRunPosition {
                        location: (*begin_location).clone(),
                        run_index: first,
                    },
                    end: StoryRunPosition {
                        location: (*end_location).clone(),
                        run_index: run_index_at(end_paragraph, span.result_end_position) + 1,
                    },
                };
                let field = Field::new(&span.instruction, "");
                let mut item = snapshot(&field, anchor, span.begin_paragraph != span.end_paragraph);
                item.kind = FieldKind::Complex;
                item.result = spanning_result(&typed, span);
                item.dirty = span.dirty;
                item.locked = span.locked;
                listed.push(Listed {
                    paragraph: span.begin_paragraph,
                    run: first,
                    snapshot: item,
                });
            }
            // Stable: the fields of one run keep their nesting order.
            listed.sort_by_key(|item| (item.paragraph, item.run));
            result.extend(listed.into_iter().map(|item| item.snapshot));
        }
        // The places were read in a staged copy, whose serialization may
        // differ from this document's: name the stories as this document does.
        let stories = self
            .stories()?
            .into_iter()
            .map(|story| {
                (
                    (
                        story.kind(),
                        story.part_name().to_owned(),
                        story.owner_index(),
                    ),
                    story,
                )
            })
            .collect::<HashMap<_, _>>();
        let own = |position: &mut StoryRunPosition| -> Result<()> {
            let story = position.location.story();
            let key = (
                story.kind(),
                story.part_name().to_owned(),
                story.owner_index(),
            );
            let story = stories.get(&key).ok_or_else(|| {
                Error::Other("a field is in a story this document does not list".into())
            })?;
            position.location = ContentLocation::new(
                story.clone(),
                position.location.item_kind(),
                position.location.index_path().to_vec(),
            );
            Ok(())
        };
        for (index, item) in result.iter_mut().enumerate() {
            item.index = index;
            own(&mut item.anchor.start)?;
            own(&mut item.anchor.end)?;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kind, part, owner, item kind, path and byte range of each position:
    /// what the fingerprint of a story id leaves out.
    fn shape(positions: Vec<(ContentLocation, std::ops::Range<usize>)>) -> Vec<String> {
        positions
            .into_iter()
            .map(|(location, range)| {
                let story = location.story();
                format!(
                    "{:?} {} {} {:?} {range:?}",
                    story.kind(),
                    story.part_name(),
                    story.owner_index(),
                    location.index_path()
                )
            })
            .collect()
    }

    #[test]
    fn the_one_pass_positions_are_those_of_the_per_story_read() {
        for file in [
            "google-docs/toc.docx",
            "libreoffice/form.docx",
            "word/paper.docx",
        ] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/corpus/files")
                .join(file);
            let mut document = Document::from_bytes(&std::fs::read(path).unwrap()).unwrap();
            document.prepare_staged_package().unwrap();
            assert_eq!(
                shape(document.story_paragraph_positions(false).unwrap()),
                shape(document.generated_table_paragraph_positions().unwrap()),
                "{file}"
            );
        }
    }
}
