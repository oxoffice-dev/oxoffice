//! Classic PowerPoint comments (`p:cmLst` parts and `p:cmAuthorLst`, as
//! PowerPoint 2007 to 2019 wrote them, and Google Slides reads them): read,
//! and appended from comments converted from modern ones.

use std::collections::HashMap;

use oxoffice_core::OxmlError;
use oxoffice_core::xml::{escape_attribute_value, escape_text, reject_non_xml_characters};
use oxoffice_core::xml_reader::Reader;
use oxoffice_core::xml_text::read_element_text;
use quick_xml::events::Event;

use crate::comments::{
    ClassicElement, P15_NS, Result, classic_apply, classic_change, classic_list, classic_number,
    classic_parent_identity, classic_parent_references, local_name,
};
use crate::namespace::P_NS;

/// The `p:ext` URI of `p15:threadingInfo` on a classic comment.
pub const THREADING_EXTENSION_URI: &str = "{C676402C-5697-4E1C-873F-D02D1690AC5C}";

/// EMU in one unit of a classic comment's `p:pos` (1/8 point).
pub const EMU_PER_CLASSIC_POSITION_UNIT: f64 = 1587.5;

/// One classic comment author (`p:cmAuthor`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClassicAuthor {
    pub id: u32,
    pub name: String,
    pub initials: String,
    pub last_idx: u32,
}

/// One classic comment (`p:cm`), identified by its author id and `idx`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClassicComment {
    pub author_id: u32,
    pub idx: u32,
    /// The `dt` attribute as written, when present.
    pub date: Option<String>,
    pub text: String,
    /// `p:pos` in classic units (1/8 point).
    pub position: (i64, i64),
    /// The author id and `idx` of the comment this one replies to.
    pub parent: Option<(u32, u32)>,
}

/// A classic comment to append, converted from a modern one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewClassicComment {
    pub author_name: String,
    pub author_initials: String,
    pub date: String,
    pub text: String,
    /// `p:pos` in classic units (1/8 point).
    pub position: (i64, i64),
    /// The index, in the same slide's batch, of the comment this one replies
    /// to; it comes earlier in the batch.
    pub parent: Option<usize>,
}

/// The classic parts after [`append_classic_comments`].
pub struct ClassicCommentsAppended {
    pub authors_xml: Vec<u8>,
    /// One comment part per batch, in batch order.
    pub comment_parts: Vec<Vec<u8>>,
    /// The author id and `idx` each appended comment took, per batch.
    pub identities: Vec<Vec<(u32, u32)>>,
}

fn invalid(message: impl Into<String>) -> OxmlError {
    OxmlError::InvalidValue(message.into())
}

fn text_attribute(element: &ClassicElement, name: &str) -> Option<String> {
    element.attributes.get(name).map(|(value, _)| value.clone())
}

/// Reads the authors of a `p:cmAuthorLst` part.
pub fn read_classic_authors(xml: &[u8]) -> Result<Vec<ClassicAuthor>> {
    classic_list(xml, b"cmAuthorLst", b"cmAuthor")?
        .elements
        .iter()
        .map(|author| {
            Ok(ClassicAuthor {
                id: classic_number(author, "id")?,
                name: text_attribute(author, "name").unwrap_or_default(),
                initials: text_attribute(author, "initials").unwrap_or_default(),
                last_idx: classic_number(author, "lastIdx")?,
            })
        })
        .collect()
}

/// Reads the comments of a `p:cmLst` part in document order.
pub fn read_classic_comments(xml: &[u8]) -> Result<Vec<ClassicComment>> {
    let list = classic_list(xml, b"cmLst", b"cm")?;
    let parents = classic_parent_references(xml)?;
    let mut comments = Vec::with_capacity(list.elements.len());
    for element in &list.elements {
        let parent = parents
            .iter()
            .find(|parent| parent.start >= element.start && parent.end <= element.end)
            .map(classic_parent_identity)
            .transpose()?
            .flatten();
        let (text, position) = classic_text_and_position(&xml[element.start..element.end])?;
        comments.push(ClassicComment {
            author_id: classic_number(element, "authorId")?,
            idx: classic_number(element, "idx")?,
            date: text_attribute(element, "dt"),
            text,
            position,
            parent,
        });
    }
    Ok(comments)
}

/// The `p:text` and `p:pos` children of one `p:cm` element.
fn classic_text_and_position(xml: &[u8]) -> Result<(String, (i64, i64))> {
    let mut reader = Reader::from_reader(xml);
    let mut depth = 0usize;
    let mut text = String::new();
    let mut position = (0, 0);
    loop {
        match reader.read_event()? {
            event @ (Event::Start(_) | Event::Empty(_)) => {
                let (Event::Start(start) | Event::Empty(start)) = &event else {
                    unreachable!("matched above")
                };
                let opens = matches!(event, Event::Start(_));
                if depth == 1 && opens && local_name(start.name().as_ref()) == b"text" {
                    text = read_element_text(&mut reader, start.name());
                    continue;
                }
                if depth == 1 && local_name(start.name().as_ref()) == b"pos" {
                    for attribute in start.attributes() {
                        let attribute = attribute?;
                        let value = oxoffice_core::xml::attribute_text(&attribute)?
                            .parse::<i64>()
                            .map_err(|_| invalid("classic comment position is not an integer"))?;
                        match attribute.key.as_ref() {
                            b"x" => position.0 = value,
                            b"y" => position.1 = value,
                            _ => {}
                        }
                    }
                }
                if opens {
                    depth += 1;
                }
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Eof => break,
            _ => {}
        }
    }
    Ok((text, position))
}

/// Appends converted comments to classic parts.
///
/// `authors_xml` is the deck's `p:cmAuthorLst`, when it has one.
/// `deck_parts` are every classic comment part of the deck, so that each
/// author's next `idx` is above every comment it already wrote. Each batch
/// holds one slide's classic part, when it has one (one of `deck_parts`),
/// and the comments to append to it. An author is matched by name and
/// initials, and added when absent.
pub fn append_classic_comments(
    authors_xml: Option<&[u8]>,
    deck_parts: &[&[u8]],
    batches: &[(Option<&[u8]>, Vec<NewClassicComment>)],
) -> Result<ClassicCommentsAppended> {
    let empty = format!(r#"<p:cmAuthorLst xmlns:p="{P_NS}"></p:cmAuthorLst>"#).into_bytes();
    let authors_source = authors_xml.unwrap_or(&empty);
    let existing = classic_list(authors_source, b"cmAuthorLst", b"cmAuthor")?;
    let mut high_water = HashMap::<u32, u32>::new();
    let mut by_identity = HashMap::<(String, String), u32>::new();
    let mut colours = 0u32;
    for author in &existing.elements {
        let id = classic_number(author, "id")?;
        if high_water
            .insert(id, classic_number(author, "lastIdx")?)
            .is_some()
        {
            return Err(invalid("duplicate classic author id"));
        }
        by_identity
            .entry((
                text_attribute(author, "name").unwrap_or_default(),
                text_attribute(author, "initials").unwrap_or_default(),
            ))
            .or_insert(id);
        if let Some((value, _)) = author.attributes.get("clrIdx")
            && let Ok(colour) = value.parse::<u32>()
        {
            colours = colours.max(colour.saturating_add(1));
        }
    }
    for xml in deck_parts {
        for comment in classic_list(xml, b"cmLst", b"cm")?.elements {
            let id = classic_number(&comment, "authorId")?;
            let index = classic_number(&comment, "idx")?;
            let high = high_water
                .get_mut(&id)
                .ok_or_else(|| invalid("classic comment has no author"))?;
            *high = (*high).max(index);
        }
    }
    let mut new_authors: Vec<(u32, String, String, u32)> = Vec::new();
    let mut parts = Vec::with_capacity(batches.len());
    let mut all_identities = Vec::with_capacity(batches.len());
    for (part, comments) in batches {
        let mut identities: Vec<(u32, u32)> = Vec::with_capacity(comments.len());
        let mut fragment = String::new();
        for (position, comment) in comments.iter().enumerate() {
            reject_non_xml_characters("comment author name", &comment.author_name)?;
            reject_non_xml_characters("comment author initials", &comment.author_initials)?;
            reject_non_xml_characters("comment text", &comment.text)?;
            let key = (comment.author_name.clone(), comment.author_initials.clone());
            let author = if let Some(&id) = by_identity.get(&key) {
                id
            } else {
                let id = (1..=u32::MAX)
                    .find(|id| !high_water.contains_key(id))
                    .ok_or_else(|| invalid("classic author ids exhausted"))?;
                high_water.insert(id, 0);
                by_identity.insert(key, id);
                new_authors.push((
                    id,
                    comment.author_name.clone(),
                    comment.author_initials.clone(),
                    colours,
                ));
                colours = colours.saturating_add(1);
                id
            };
            let high = high_water
                .get_mut(&author)
                .expect("every author has a counter");
            *high = high
                .checked_add(1)
                .ok_or_else(|| invalid("classic comment indices exhausted"))?;
            let idx = *high;
            identities.push((author, idx));
            let parent = match comment.parent {
                Some(parent) if parent < position => {
                    let (author, idx) = identities[parent];
                    format!(r#"<p15:parentCm authorId="{author}" idx="{idx}"/>"#)
                }
                Some(_) => return Err(invalid("a classic reply must follow its thread")),
                None => String::new(),
            };
            fragment.push_str(&format!(
                r#"<p:cm xmlns:p="{P_NS}" authorId="{author}" dt="{}" idx="{idx}"><p:pos x="{}" y="{}"/><p:text>{}</p:text><p:extLst><p:ext uri="{THREADING_EXTENSION_URI}"><p15:threadingInfo xmlns:p15="{P15_NS}" timeZoneBias="0">{parent}</p15:threadingInfo></p:ext></p:extLst></p:cm>"#,
                escape_attribute_value(&comment.date),
                comment.position.0,
                comment.position.1,
                escape_text(&comment.text),
            ));
        }
        let xml = match part {
            Some(xml) => {
                let list = classic_list(xml, b"cmLst", b"cm")?;
                classic_apply(xml, vec![list.insertion(xml, fragment.into_bytes())])?
            }
            None => format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:cmLst xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"{P_NS}\">{fragment}</p:cmLst>"
            )
            .into_bytes(),
        };
        parts.push(xml);
        all_identities.push(identities);
    }
    let mut changes = Vec::new();
    for author in &existing.elements {
        let id = classic_number(author, "id")?;
        classic_change(author, "lastIdx", high_water[&id], &mut changes)?;
    }
    let mut authors = classic_apply(authors_source, changes)?;
    if !new_authors.is_empty() {
        let written = new_authors
            .iter()
            .map(|(id, name, initials, colour)| {
                format!(
                    r#"<p:cmAuthor xmlns:p="{P_NS}" id="{id}" name="{}" initials="{}" lastIdx="{}" clrIdx="{colour}"/>"#,
                    escape_attribute_value(name),
                    escape_attribute_value(initials),
                    high_water[id],
                )
            })
            .collect::<String>();
        let list = classic_list(&authors, b"cmAuthorLst", b"cmAuthor")?;
        let insertion = list.insertion(&authors, written.into_bytes());
        authors = classic_apply(&authors, vec![insertion])?;
    }
    if authors_xml.is_none() {
        let mut document =
            b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".to_vec();
        document.extend_from_slice(&authors);
        authors = document;
    }
    Ok(ClassicCommentsAppended {
        authors_xml: authors,
        comment_parts: parts,
        identities: all_identities,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_append_to_a_deck_without_classic_authors() {
        let comment = |text: &str, parent| NewClassicComment {
            author_name: "Ada Lovelace".into(),
            author_initials: "AL".into(),
            date: "2026-11-16T09:30:00Z".into(),
            text: text.into(),
            position: (10, 20),
            parent,
        };
        let appended = append_classic_comments(
            None,
            &[],
            &[(
                None,
                vec![comment("A & B", None), comment("Reply", Some(0))],
            )],
        )
        .unwrap();
        let authors = read_classic_authors(&appended.authors_xml).unwrap();
        assert_eq!(
            authors,
            [ClassicAuthor {
                id: 1,
                name: "Ada Lovelace".into(),
                initials: "AL".into(),
                last_idx: 2,
            }]
        );
        let comments = read_classic_comments(&appended.comment_parts[0]).unwrap();
        assert_eq!(comments[0].text, "A & B");
        assert_eq!(comments[0].position, (10, 20));
        assert_eq!(comments[1].parent, Some((1, 1)));
        assert_eq!(appended.identities, [vec![(1, 1), (1, 2)]]);
    }

    #[test]
    fn a_stale_last_idx_does_not_give_a_comment_index_twice() {
        let authors = format!(
            r#"<p:cmAuthorLst xmlns:p="{P_NS}"><p:cmAuthor id="1" name="Ada Lovelace" initials="AL" lastIdx="1" clrIdx="0"/></p:cmAuthorLst>"#
        );
        let part = format!(
            r#"<p:cmLst xmlns:p="{P_NS}"><p:cm authorId="1" dt="2026-11-16T09:30:00" idx="3"><p:pos x="1" y="2"></p:pos><p:text>Old</p:text></p:cm></p:cmLst>"#
        );
        let comment = NewClassicComment {
            author_name: "Ada Lovelace".into(),
            author_initials: "AL".into(),
            date: "2026-11-17T09:30:00Z".into(),
            text: "New".into(),
            position: (0, 0),
            parent: None,
        };
        let appended = append_classic_comments(
            Some(authors.as_bytes()),
            &[part.as_bytes()],
            &[(Some(part.as_bytes()), vec![comment])],
        )
        .unwrap();
        assert_eq!(appended.identities, [vec![(1, 4)]]);
        assert_eq!(
            read_classic_authors(&appended.authors_xml).unwrap()[0].last_idx,
            4
        );
        let comments = read_classic_comments(&appended.comment_parts[0]).unwrap();
        // A position written with an end tag reads as one written self-closed.
        assert_eq!(comments[0].position, (1, 2));
        assert_eq!(comments[1].idx, 4);
    }

    #[test]
    fn a_self_closed_author_list_takes_a_new_author() {
        let authors = format!(r#"<p:cmAuthorLst xmlns:p="{P_NS}" />"#);
        let comment = NewClassicComment {
            author_name: "Ada Lovelace".into(),
            author_initials: "AL".into(),
            date: "2026-11-17T09:30:00Z".into(),
            text: "New".into(),
            position: (0, 0),
            parent: None,
        };
        let appended =
            append_classic_comments(Some(authors.as_bytes()), &[], &[(None, vec![comment])])
                .unwrap();
        let read = read_classic_authors(&appended.authors_xml).unwrap();
        assert_eq!(
            (read[0].name.as_str(), read[0].last_idx),
            ("Ada Lovelace", 1)
        );
        assert!(
            String::from_utf8(appended.authors_xml)
                .unwrap()
                .ends_with("</p:cmAuthorLst>")
        );
    }
}
