//! Paragraph and durable ids: reading the ones in use, allocating new ones.

use super::*;

fn occupied_para_ids(
    comments: Option<&CT_Comments>,
    extended: Option<&CT_CommentsEx>,
) -> HashSet<u32> {
    let mut occupied = comments
        .into_iter()
        .flat_map(|comments| comments.comments.iter())
        .flat_map(|comment| comment.paragraph_ids.iter())
        .filter_map(Option::as_deref)
        .filter_map(parse_para_id)
        .collect::<HashSet<_>>();
    // The paragraphs of a table in a comment are kept as written.
    for (_, raw) in comments
        .into_iter()
        .flat_map(|comments| comments.comments.iter())
        .flat_map(|comment| comment.extra_xml.iter())
    {
        occupied.extend(raw_para_ids(raw));
    }
    occupied.extend(
        extended
            .into_iter()
            .flat_map(|extended| extended.comments.iter())
            .filter_map(|entry| parse_para_id(&entry.para_id)),
    );
    occupied
}

impl Document {
    /// The paragraph ids a new comment paragraph must not take: those of the
    /// comments and of every companion entry, one that belongs to no
    /// comment included (Word leaves those when it deletes comments).
    pub(super) fn occupied_comment_para_ids(&self) -> HashSet<u32> {
        let mut occupied =
            occupied_para_ids(self.comments.as_ref(), self.comments_extended.as_ref());
        if let Ok(Some((_, entries))) = self.comment_companion(&COMMENT_IDS) {
            occupied.extend(
                entries
                    .iter()
                    .filter_map(|entry| entry.attributes.get("paraId"))
                    .filter_map(|value| parse_para_id(value)),
            );
        }
        occupied
    }
}

pub(crate) fn allocate_para_id_from_occupied(occupied: &mut HashSet<u32>) -> Result<String> {
    allocate_hex_id(occupied, PARA_ID_LIMIT)
}

pub(crate) fn allocate_durable_id_from_occupied(occupied: &mut HashSet<u32>) -> Result<String> {
    allocate_hex_id(occupied, DURABLE_ID_LIMIT)
}

/// An id above every one of `occupied`, else the lowest free one, above 0
/// and below `limit`, written as eight hexadecimal digits.
pub(super) fn allocate_hex_id(occupied: &mut HashSet<u32>, limit: u32) -> Result<String> {
    let allocated = occupied
        .iter()
        .copied()
        .max()
        .map_or(1, |max| max.saturating_add(1));
    let allocated = match allocated < limit && allocated > 0 {
        true => allocated,
        false => (1..limit)
            .find(|candidate| !occupied.contains(candidate))
            .ok_or_else(|| Error::Other("no available comment id remains".to_owned()))?,
    };
    occupied.insert(allocated);
    Ok(format!("{allocated:08X}"))
}

/// The `paraId` attributes of `raw`, an element kept as written.
fn raw_para_ids(raw: &[u8]) -> Vec<u32> {
    let mut found = Vec::new();
    let mut reader = NsReader::from_reader(raw);
    let mut buffer = Vec::new();
    while let Ok(event) = reader.read_event_into(&mut buffer) {
        match event {
            Event::Start(element) | Event::Empty(element) => {
                for attribute in element.attributes().flatten() {
                    if attribute.key.local_name().as_ref() == b"paraId"
                        && let Ok(value) = attribute
                            .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                    {
                        found.extend(parse_para_id(&value));
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    found
}

pub(super) fn parse_para_id(value: &str) -> Option<u32> {
    (value.len() == 8)
        .then(|| u32::from_str_radix(value, 16).ok())
        .flatten()
}
