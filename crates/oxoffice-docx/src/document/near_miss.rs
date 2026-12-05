//! The text a counted replacement missed by one character: it is in the
//! document, but for a no-break space, a curly quote, a dash, a soft hyphen
//! or a zero-width character.

use super::{ContentLocation, Document};
use oxoffice_core::near_miss::{character_name, look_alikes_in};

/// Text a counted replacement did not find as written, but that the
/// document holds with one character of another spelling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearMiss {
    /// The part that holds the paragraph, such as `word/document.xml`.
    pub part: String,
    /// The path of the paragraph's item in its story, as
    /// [`Document::story_items`] counts.
    pub item_path: Vec<usize>,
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
        let place = format!(
            "{} item {}",
            self.part,
            self.item_path
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(".")
        );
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
        paragraphs
            .iter()
            .filter(|paragraph| {
                scope.is_none_or(|location| {
                    paragraph.location.story.part_name == location.story.part_name
                        && paragraph.location.story.owner_index == location.story.owner_index
                        && paragraph
                            .location
                            .index_path
                            .starts_with(&location.index_path)
                })
            })
            .flat_map(|paragraph| {
                look_alikes_in(&paragraph.text, placeholder)
                    .into_iter()
                    .map(|found| NearMiss {
                        part: paragraph.part_name().to_owned(),
                        item_path: paragraph.location.index_path.clone(),
                        character: found.character,
                        offset: found.offset,
                        in_search_text: found.in_search_text,
                    })
            })
            .collect()
    }
}
