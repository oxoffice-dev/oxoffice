//! Rewriting the texts and attribute values of a part at the byte level,
//! where its elements are found by local name: the engine under every
//! holder of a reference that is not modelled (a chart's `c:f`, a
//! validation's `formula1`, a hyperlink's `location`, a view's
//! `tabSelected`). Only the bytes of a value an edit changes are written
//! again; the rest of the part, a start tag's other attributes included,
//! stays as it was read.

use oxoffice_core::OxmlError;
use oxoffice_core::xml::escape_text;

use crate::xml::{Splice, Tag, XmlSource};

/// An element, by its local name, and one of its attributes, or its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target<'a> {
    pub element: &'a str,
    /// The local name of an attribute without a prefix; `None` for the text
    /// of the element (an element that holds elements is not a text).
    pub attribute: Option<&'a str>,
}

/// What to do with a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Keep,
    Set(String),
    /// Remove the attribute (a text is set to nothing).
    Remove,
}

/// `xml` with every value of `targets` rewritten by `rewrite`, which gets
/// the index of the target and the value (`None` when the attribute is
/// missing), or `None` when no value changed (the caller keeps the part as
/// it is). An error of `rewrite` stops the walk.
pub fn rewrite_values<E: From<OxmlError>>(
    xml: &[u8],
    targets: &[Target<'_>],
    rewrite: impl FnMut(usize, Option<&str>) -> Result<Edit, E>,
) -> Result<Option<Vec<u8>>, E> {
    rewrite_values_unless(xml, targets, |_, _| false, rewrite)
}

/// As [`rewrite_values`], leaving alone the attributes of an element that
/// `skip` names, given its local name and its start tag: a hyperlink whose
/// `location` is a place of another file.
pub fn rewrite_values_unless<E: From<OxmlError>>(
    xml: &[u8],
    targets: &[Target<'_>],
    mut skip: impl FnMut(&str, &Tag) -> bool,
    mut rewrite: impl FnMut(usize, Option<&str>) -> Result<Edit, E>,
) -> Result<Option<Vec<u8>>, E> {
    let mut source = XmlSource::new(xml);
    let mut splice = Splice::default();
    let mut changed = false;
    let root = source.root()?;
    walk::<E>(
        &mut source,
        &root,
        targets,
        &mut skip,
        &mut rewrite,
        &mut splice,
        &mut changed,
    )?;
    Ok(changed.then(|| splice.apply(xml)))
}

fn walk<E: From<OxmlError>>(
    source: &mut XmlSource<'_>,
    opened: &crate::xml::Opened<'_>,
    targets: &[Target<'_>],
    skip: &mut impl FnMut(&str, &Tag) -> bool,
    rewrite: &mut impl FnMut(usize, Option<&str>) -> Result<Edit, E>,
    splice: &mut Splice,
    changed: &mut bool,
) -> Result<(), E> {
    let local = String::from_utf8_lossy(opened.start.local_name().as_ref()).into_owned();
    let mut tag: Option<Tag> = None;
    let mut modified = false;
    let mut text_target = None;
    let mut skipped = None;
    for (index, target) in targets.iter().enumerate() {
        if target.element != local {
            continue;
        }
        match target.attribute {
            Some(attribute) => {
                let current = tag.get_or_insert_with(|| Tag::read(&opened.start));
                if *skipped.get_or_insert_with(|| skip(&local, current)) {
                    continue;
                }
                let value = current.get(attribute);
                match rewrite(index, value.as_deref())? {
                    Edit::Keep => {}
                    Edit::Set(new) => {
                        if value.as_deref() != Some(new.as_str()) {
                            current.set(attribute, Some(&new));
                            modified = true;
                        }
                    }
                    Edit::Remove => {
                        if value.is_some() {
                            current.set(attribute, None);
                            modified = true;
                        }
                    }
                }
            }
            None => text_target = Some(index),
        }
    }
    if let Some(tag) = tag.filter(|_| modified) {
        *changed = true;
        let mut written = Vec::new();
        if opened.empty {
            tag.write_empty(&mut written);
        } else {
            tag.write_start(&mut written);
        }
        splice.replace(opened.tag.clone(), written);
    }
    if opened.empty {
        return Ok(());
    }
    // The content of the element: its text, and the elements it holds are
    // walked too (`x14:formula1` holds an `xm:f`). An element that holds
    // elements, or a comment, has no text of its own to rewrite.
    let mut text = String::new();
    let mut plain = true;
    loop {
        match source.next_node()? {
            crate::xml::Content::Element(child) => {
                plain = false;
                walk::<E>(source, &child, targets, skip, rewrite, splice, changed)?;
            }
            crate::xml::Content::Text(more) => text.push_str(&more),
            crate::xml::Content::Raw(_) => plain = false,
            crate::xml::Content::End(end) => {
                let Some(index) = text_target.filter(|_| plain) else {
                    return Ok(());
                };
                let content = opened.tag.end..end.start;
                match rewrite(index, Some(&text))? {
                    Edit::Keep => {}
                    Edit::Set(new) => {
                        if new != text {
                            splice.replace(content, escape_text(&new).into_owned().into_bytes());
                            *changed = true;
                        }
                    }
                    Edit::Remove => {
                        if !text.is_empty() {
                            splice.replace(content, Vec::new());
                            *changed = true;
                        }
                    }
                }
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_rewritten_where_they_are_and_nothing_else_moves() {
        let xml = concat!(
            r#"<?xml version="1.0"?><root a:x="1" xmlns:a="urn:a"><f>Sheet1!A1</f><g><f>B2 &amp; 1</f></g>"#,
            r#"<v n = 'Old' keep="1"/><v keep="2"></v><f/><formula1><f>Sheet1!B1</f></formula1></root>"#
        );
        let targets = [
            Target {
                element: "f",
                attribute: None,
            },
            Target {
                element: "v",
                attribute: Some("n"),
            },
            // An element that holds text and elements: the elements are
            // walked (`x14:formula1` holds an `xm:f`).
            Target {
                element: "formula1",
                attribute: None,
            },
        ];
        let out = rewrite_values::<OxmlError>(xml.as_bytes(), &targets, |index, value| {
            Ok(match (index, value) {
                (0, Some(text)) if text.contains("Sheet1") => {
                    Edit::Set(text.replace("Sheet1", "S&T"))
                }
                (0, Some("B2 & 1")) => Edit::Set("B2<1".to_owned()),
                (1, Some("Old")) => Edit::Set("New".to_owned()),
                (1, None) => Edit::Set("Added".to_owned()),
                _ => Edit::Keep,
            })
        })
        .unwrap()
        .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                r#"<?xml version="1.0"?><root a:x="1" xmlns:a="urn:a"><f>S&amp;T!A1</f><g><f>B2&lt;1</f></g>"#,
                r#"<v n="New" keep="1"/><v keep="2" n="Added"/><f/><formula1><f>S&amp;T!B1</f></formula1></root>"#
            )
        );
        let kept = rewrite_values::<OxmlError>(xml.as_bytes(), &targets, |_, _| Ok(Edit::Keep));
        assert_eq!(kept.unwrap(), None);
    }
}
