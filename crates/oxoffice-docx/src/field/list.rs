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
    /// The position of the field in [`Document::fields`], from zero. For a
    /// field in the body it is the `field_index` that
    /// [`Document::evaluate_fields`] gives the same field.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The instruction as [`FieldEvaluation`] reports it, trimmed.
    pub fn instruction(&self) -> &str {
        &self.instruction
    }

    /// The stored result text. Empty for a field that spans paragraphs: read
    /// the paragraphs of its [`Self::anchor`].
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
    /// `start.run_index..end.run_index`. The two ends are in different
    /// paragraphs for a field that spans paragraphs.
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
    boundary: usize,
    spanning: bool,
    snapshot: FieldSnapshot,
}

fn run_range(
    location: &ContentLocation,
    boundary: usize,
    top_level: bool,
) -> (StoryRunPosition, StoryRunPosition) {
    let start = StoryRunPosition {
        location: location.clone(),
        run_index: boundary,
    };
    // A run inside a hyperlink, control or revision sits at its owner's
    // boundary: the field is then the point there.
    let end = StoryRunPosition {
        location: location.clone(),
        run_index: boundary + usize::from(top_level),
    };
    (start, end)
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

/// The fields of one typed paragraph in the order [`Evaluator`] numbers them.
fn paragraph_fields(
    paragraph: &CT_P,
    paragraph_index: usize,
    location: &ContentLocation,
    listed: &mut Vec<Listed>,
) {
    for accepted in accepted_toc_runs(paragraph) {
        let top_level = accepted.raw_order == TocRawOrder::AfterRaw;
        for content in &accepted.run.content {
            let RunContent::Field(field) = content else {
                continue;
            };
            let mut fields = Vec::new();
            collect_preorder_fields(field, false, &mut fields);
            for (field, _) in fields {
                let (start, end) = run_range(location, accepted.run_boundary, top_level);
                listed.push(Listed {
                    paragraph: paragraph_index,
                    boundary: accepted.run_boundary,
                    spanning: false,
                    snapshot: snapshot(field, StoryRunRange { start, end }, false),
                });
            }
        }
    }
}

impl Document {
    /// List every field of the document in document order, with its place.
    ///
    /// Covers the body, headers, footers, footnotes, endnotes, comments and
    /// text boxes, nested fields included. A field is a `w:fldSimple`, or a
    /// `w:fldChar` sequence that a generated table such as a table of
    /// contents may stretch over many paragraphs. Fields of one story come
    /// in the order [`Document::evaluate_fields`] numbers them. Read only.
    pub fn fields(&self) -> Result<Vec<FieldSnapshot>> {
        let mut candidate = self.clone_for_staging();
        candidate.prepare_staged_package()?;
        let stories = generated_story_inventory(&candidate, DynamicOwnerPolicy::GeneratedTables)?;
        let positions = candidate.story_paragraph_positions()?;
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
            for span in &story.spans {
                // One paragraph is read as a typed field above.
                if span.begin_paragraph == span.end_paragraph {
                    continue;
                }
                let (Some(begin), Some(end)) =
                    (span.begin_run_position, locations.get(span.end_paragraph))
                else {
                    continue;
                };
                let Some(begin_location) = locations.get(span.begin_paragraph) else {
                    continue;
                };
                let field = parse_dynamic_toc_field(&story.xml, span)?;
                let end_boundary = span.result_end_position.run_boundary
                    + usize::from(span.result_end_position.raw_order == TocRawOrder::AfterRaw);
                let anchor = StoryRunRange {
                    start: StoryRunPosition {
                        location: (*begin_location).clone(),
                        run_index: begin.run_boundary,
                    },
                    end: StoryRunPosition {
                        location: (*end).clone(),
                        run_index: end_boundary,
                    },
                };
                let mut item = snapshot(&field, anchor, true);
                item.result.clear();
                listed.push(Listed {
                    paragraph: span.begin_paragraph,
                    boundary: begin.run_boundary,
                    spanning: true,
                    snapshot: item,
                });
            }
            // Stable: a field that spans paragraphs comes before the fields
            // that start at the same run, the ones inside it.
            listed.sort_by_key(|item| (item.paragraph, item.boundary, !item.spanning));
            result.extend(listed.into_iter().map(|item| item.snapshot));
        }
        for (location, xml) in candidate.comment_story_paragraphs()? {
            let paragraph = parsed_physical_field_paragraph(&xml)?;
            let mut listed = Vec::new();
            paragraph_fields(&paragraph, 0, &location, &mut listed);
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
