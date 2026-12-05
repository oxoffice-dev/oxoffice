//! The text a counted replacement missed by one character: it is in the
//! document, but for a no-break space, a curly quote, a dash, a soft hyphen
//! or a zero-width character.

use super::{ContentLocation, Document, StoryKind, StoryParagraph};
use oxoffice_core::near_miss::{character_name, look_alikes_in};
use std::collections::HashMap;

/// Text a counted replacement did not find as written, but that the
/// document holds with one character of another spelling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearMiss {
    /// Where the paragraph is, in words: `body paragraph 12` (counted among
    /// the paragraphs of the body outside tables, from 0), `table 2 row 1
    /// cell 3 paragraph 0` (all from 0, tables of the body), `footnote 4
    /// paragraph 0` (the note's id), `header 1 paragraph 2` (the number of
    /// the header part). An endnote, a comment and a text box are numbered
    /// from 1 in reading order; a table cell the main body does not hold
    /// says its part and the paragraph's item path.
    pub place: String,
    /// The character that differs: the document's, or the searched text's
    /// when `in_search_text` is set.
    pub character: char,
    /// The character offset of the match in the paragraph text (which counts
    /// as [`crate::Paragraph::text`] does), where the difference is: the
    /// offset of `character` in the paragraph, or of the match when the
    /// searched text holds it.
    pub offset: usize,
    /// Whether the difference is in the searched text, not in the document.
    pub in_search_text: bool,
}

impl NearMiss {
    fn describe(&self) -> String {
        let place = &self.place;
        let name = character_name(self.character);
        if self.in_search_text {
            format!(
                "{place} holds it with a plain character where the text searched for has U+{:04X} ({name}), at offset {}",
                self.character as u32, self.offset
            )
        } else {
            format!(
                "{place} holds it with U+{:04X} ({name}) at offset {}",
                self.character as u32, self.offset
            )
        }
    }
}

/// How a mismatch names the text that is there with another spelling.
pub(crate) fn near_miss_note(near_misses: &[NearMiss]) -> String {
    const SHOWN: usize = 3;
    if near_misses.is_empty() {
        return String::new();
    }
    let mut note = String::from(", and the text is there but for one character: ");
    note.push_str(
        &near_misses
            .iter()
            .take(SHOWN)
            .map(NearMiss::describe)
            .collect::<Vec<_>>()
            .join("; "),
    );
    if near_misses.len() > SHOWN {
        note.push_str(&format!("; and {} more", near_misses.len() - SHOWN));
    }
    note
}

impl Document {
    /// The paragraphs that hold `placeholder` but for look-alike characters,
    /// within `scope` (an item and what it holds) or everywhere. Read on a
    /// failed count only; a document that does not read gives none.
    pub(crate) fn near_misses(
        &self,
        placeholder: &str,
        scope: Option<&ContentLocation>,
    ) -> Vec<NearMiss> {
        let Ok(paragraphs) = self.story_paragraphs() else {
            return Vec::new();
        };
        let cells = self.cell_paragraph_story_locations().unwrap_or_default();
        let mut places = Places::new(self, &paragraphs, &cells);
        paragraphs
            .iter()
            .enumerate()
            .filter(|(_, paragraph)| {
                scope.is_none_or(|location| {
                    paragraph.location.story.part_name == location.story.part_name
                        && paragraph.location.story.owner_index == location.story.owner_index
                        && paragraph
                            .location
                            .index_path
                            .starts_with(&location.index_path)
                })
            })
            .flat_map(|(index, paragraph)| {
                let place = places.name(index);
                look_alikes_in(&paragraph.text, placeholder)
                    .into_iter()
                    .map(move |found| NearMiss {
                        place: place.clone(),
                        character: found.character,
                        offset: found.offset,
                        in_search_text: found.in_search_text,
                    })
            })
            .collect()
    }
}

/// The names of paragraph places, for the paragraphs of one read.
struct Places<'a> {
    document: &'a Document,
    paragraphs: &'a [StoryParagraph],
    cells: HashMap<(usize, usize, usize), Vec<ContentLocation>>,
}

impl<'a> Places<'a> {
    fn new(
        document: &'a Document,
        paragraphs: &'a [StoryParagraph],
        cells: &HashMap<(usize, usize, usize), Vec<ContentLocation>>,
    ) -> Self {
        Self {
            document,
            paragraphs,
            cells: cells.clone(),
        }
    }

    /// The ordinal of paragraph `index` among those of its own story
    /// (counting the paragraphs the story holds directly).
    fn ordinal_in_story(&self, index: usize) -> usize {
        let story = &self.paragraphs[index].location.story;
        self.paragraphs[..index]
            .iter()
            .filter(|other| {
                other.location.story.kind == story.kind
                    && other.location.story.part_name == story.part_name
                    && other.location.story.owner_index == story.owner_index
            })
            .count()
    }

    /// The ordinal of the story of paragraph `index` among the stories of
    /// its kind, from 0, in reading order.
    fn story_ordinal(&self, index: usize) -> usize {
        let story = &self.paragraphs[index].location.story;
        let mut seen = Vec::new();
        for other in &self.paragraphs[..=index] {
            let id = (
                &other.location.story.part_name,
                other.location.story.owner_index,
            );
            if other.location.story.kind == story.kind && !seen.contains(&id) {
                seen.push(id);
            }
        }
        seen.len() - 1
    }

    fn name(&mut self, index: usize) -> String {
        let paragraph = &self.paragraphs[index];
        let story = &paragraph.location.story;
        let part = story.part_name.trim_start_matches('/');
        let ordinal = self.ordinal_in_story(index);
        match story.kind {
            StoryKind::Body => format!("body paragraph {ordinal}"),
            StoryKind::TableCell => self
                .cells
                .iter()
                .find_map(|(&(table, row, cell), locations)| {
                    locations
                        .iter()
                        .position(|location| {
                            location.story.part_name == story.part_name
                                && location.story.owner_index == story.owner_index
                                && location.index_path == paragraph.location.index_path
                        })
                        .map(|at| format!("table {table} row {row} cell {cell} paragraph {at}"))
                })
                .unwrap_or_else(|| {
                    format!(
                        "a table cell paragraph in {part} (item path {})",
                        path(&paragraph.location)
                    )
                }),
            StoryKind::Header | StoryKind::Footer => {
                let word = if story.kind == StoryKind::Header {
                    "header"
                } else {
                    "footer"
                };
                let number = digits_of(part).unwrap_or_else(|| self.story_ordinal(index) + 1);
                format!("{word} {number} paragraph {ordinal}")
            }
            StoryKind::Footnote => {
                let id = self
                    .document
                    .footnotes
                    .footnotes
                    .iter()
                    .filter(|note| {
                        note.note_type == oxoffice_docx_oxml::footnotes::NoteType::Normal
                    })
                    .nth(story.owner_index)
                    .map(|note| note.id.to_string());
                match id {
                    Some(id) => format!("footnote {id} paragraph {ordinal}"),
                    None => format!(
                        "footnote {} paragraph {ordinal}",
                        self.story_ordinal(index) + 1
                    ),
                }
            }
            StoryKind::Endnote => {
                format!(
                    "endnote {} paragraph {ordinal}",
                    self.story_ordinal(index) + 1
                )
            }
            StoryKind::Comment => {
                format!(
                    "comment {} paragraph {ordinal}",
                    self.story_ordinal(index) + 1
                )
            }
            StoryKind::TextBox => format!(
                "text box {} paragraph {ordinal} in {part}",
                self.story_ordinal(index) + 1
            ),
        }
    }
}

fn path(location: &ContentLocation) -> String {
    location
        .index_path
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

/// The number in a part name such as `word/header2.xml`.
fn digits_of(part: &str) -> Option<usize> {
    let name = part.rsplit('/').next()?;
    let digits = name
        .chars()
        .filter(char::is_ascii_digit)
        .collect::<String>();
    digits.parse().ok()
}
