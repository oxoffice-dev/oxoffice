//! Notes that go with their reference when a change is resolved.

use super::*;

impl NotePublication {
    pub(crate) fn new(part_name: &str, revision_id: i64, roots: &[Range<usize>]) -> Self {
        Self {
            part_name: part_name.to_owned(),
            revision_id,
            roots: roots.iter().cloned().map(Some).collect(),
            output: None,
            source_hash: None,
        }
    }

    pub(super) fn validate_source(&self, source: &[u8]) -> Result<()> {
        if self.source_hash != Some(Sha256::digest(source).into()) {
            return Err(Error::Other(
                "note publication transport lost its actual source phase".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn remove_ranges(
        &mut self,
        part: &str,
        source: &[u8],
        ranges: &[Range<usize>],
    ) -> Result<()> {
        if self.part_name != part {
            return Ok(());
        }
        self.validate_source(source)?;
        let mut previous = 0;
        for range in ranges {
            if range.start >= range.end || range.end > source.len() || range.start < previous {
                return Err(Error::Other(
                    "note publication edits overlap or leave their actual source".into(),
                ));
            }
            previous = range.end;
        }
        for range in self.roots.iter().flatten() {
            if range.start >= range.end || range.end > source.len() {
                return Err(Error::Other(
                    "note publication root is outside its actual source".into(),
                ));
            }
            for edit in ranges {
                if edit.start < range.end
                    && edit.end > range.start
                    && !(edit.start <= range.start && edit.end >= range.end)
                {
                    return Err(Error::Other(
                        "note publication root partially overlaps a retired source owner".into(),
                    ));
                }
            }
        }
        for root in &mut self.roots {
            let Some(range) = root else {
                continue;
            };
            if range.start >= range.end || range.end > source.len() {
                return Err(Error::Other(
                    "note publication root is outside its actual source".into(),
                ));
            }
            let mut removed = false;
            let mut shift = 0;
            for edit in ranges {
                if edit.start <= range.start && edit.end >= range.end {
                    removed = true;
                    break;
                }
                if edit.start < range.end && edit.end > range.start {
                    return Err(Error::Other(
                        "note publication root partially overlaps a retired source owner".into(),
                    ));
                }
                if edit.end <= range.start {
                    shift += edit.len();
                }
            }
            *root = if removed {
                None
            } else {
                Some(range.start - shift..range.end - shift)
            };
        }
        let mut hash = Sha256::new();
        let mut cursor = 0;
        for range in ranges {
            hash.update(&source[cursor..range.start]);
            cursor = range.end;
        }
        hash.update(&source[cursor..]);
        self.source_hash = Some(hash.finalize().into());
        Ok(())
    }
}

/// The ids of the normal notes of `kind` (no `w:type`: no separator) the
/// notes part `xml` holds.
pub(super) fn normal_note_ids(xml: &[u8], kind: crate::StoryKind) -> Result<HashSet<i32>> {
    let local: &[u8] = match kind {
        crate::StoryKind::Footnote => b"footnote",
        _ => b"endnote",
    };
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(xml);
    let mut ids = HashSet::new();
    loop {
        match reader
            .read_event()
            .map_err(|error| Error::Other(format!("notes: {error}")))?
        {
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref() == local =>
            {
                let mut id = None;
                let mut typed = false;
                for attribute in element.attributes().flatten() {
                    match attribute.key.local_name().as_ref() {
                        b"id" => {
                            id = oxoffice_core::xml::attribute_text(&attribute)
                                .ok()
                                .and_then(|value| value.trim().parse().ok());
                        }
                        b"type" => typed = true,
                        _ => {}
                    }
                }
                if let (Some(id), false) = (id, typed) {
                    ids.insert(id);
                }
            }
            Event::Eof => return Ok(ids),
            _ => {}
        }
    }
}

/// Whether note `id` of `kind` of `document` holds nothing a reader sees:
/// only paragraphs, with no text, no drawing and no object. A note it cannot
/// read, or one holding a table, counts as holding something.
pub(super) fn note_holds_nothing(document: &Document, kind: crate::StoryKind, id: i32) -> bool {
    let story = match kind {
        crate::StoryKind::Footnote => document.footnote_story(id),
        _ => document.endnote_story(id),
    };
    let Ok(Some(story)) = story else {
        return false;
    };
    let Ok(items) = document.story_items(&story) else {
        return false;
    };
    items.iter().all(|item| {
        item.kind() == crate::StoryItemKind::Paragraph
            && item
                .text()
                .is_ok_and(|text| text.as_deref().is_none_or(|text| text.trim().is_empty()))
            && item.xml().is_ok_and(|xml| {
                !["<w:drawing", "<w:pict", "<w:object"].iter().any(|shown| {
                    xml.windows(shown.len())
                        .any(|window| window == shown.as_bytes())
                })
            })
    })
}

/// The ids of the notes of `kind` the references of `xml`, a story part,
/// show.
pub(super) fn note_reference_ids(xml: &[u8], kind: crate::StoryKind) -> Result<HashSet<i32>> {
    let local: &[u8] = match kind {
        crate::StoryKind::Footnote => b"footnoteReference",
        _ => b"endnoteReference",
    };
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(xml);
    let mut ids = HashSet::new();
    loop {
        match reader
            .read_event()
            .map_err(|error| Error::Other(format!("note references: {error}")))?
        {
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref() == local =>
            {
                for attribute in element.attributes().flatten() {
                    if attribute.key.local_name().as_ref() == b"id"
                        && let Ok(id) = oxoffice_core::xml::attribute_text(&attribute)
                            .map_err(|error| Error::Other(error.to_string()))?
                            .trim()
                            .parse()
                    {
                        ids.insert(id);
                    }
                }
            }
            Event::Eof => return Ok(ids),
            _ => {}
        }
    }
}
