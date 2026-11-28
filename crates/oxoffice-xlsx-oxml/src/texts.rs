//! Rewriting the texts and attribute values of a part at the byte level,
//! where its elements are found by local name: the engine under every
//! holder of a reference that is not modelled (a chart's `c:f`, a
//! validation's `formula1`, a hyperlink's `location`, a view's
//! `tabSelected`). Only the bytes of a value an edit changes are written
//! again; the rest of the part, a start tag's other attributes included,
//! stays as it was read.

use oxoffice_core::OxmlError;
use oxoffice_core::xml::escape_text;

use crate::xml::{Element, Splice, Tag, XmlSource};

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
    mut rewrite: impl FnMut(usize, Option<&str>) -> Result<Edit, E>,
) -> Result<Option<Vec<u8>>, E> {
    let mut source = XmlSource::new(xml);
    let mut splice = Splice::default();
    let mut changed = false;
    let root = source.root()?;
    walk::<E>(
        xml,
        &mut source,
        &root,
        targets,
        &mut rewrite,
        &mut splice,
        &mut changed,
    )?;
    Ok(changed.then(|| splice.apply(xml)))
}

fn walk<E: From<OxmlError>>(
    xml: &[u8],
    source: &mut XmlSource<'_>,
    opened: &crate::xml::Opened<'_>,
    targets: &[Target<'_>],
    rewrite: &mut impl FnMut(usize, Option<&str>) -> Result<Edit, E>,
    splice: &mut Splice,
    changed: &mut bool,
) -> Result<(), E> {
    let local = String::from_utf8_lossy(opened.start.local_name().as_ref()).into_owned();
    let mut tag: Option<Tag> = None;
    let mut modified = false;
    let mut text_target = None;
    for (index, target) in targets.iter().enumerate() {
        if target.element != local {
            continue;
        }
        match target.attribute {
            Some(attribute) => {
                let current = tag.get_or_insert_with(|| Tag::read(&opened.start));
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
    if let Some(index) = text_target {
        let span = source.finish(opened)?;
        let element = Element::parse(&xml[span.range()])?;
        if element.elements().next().is_none() {
            let text = element.text();
            match rewrite(index, Some(&text))? {
                Edit::Keep => {}
                Edit::Set(new) => {
                    if new != text {
                        splice.replace(span.content, escape_text(&new).into_owned().into_bytes());
                        *changed = true;
                    }
                }
                Edit::Remove => {
                    if !text.is_empty() {
                        splice.replace(span.content, Vec::new());
                        *changed = true;
                    }
                }
            }
        }
        return Ok(());
    }
    loop {
        match source.next_node()? {
            crate::xml::Content::Element(child) => {
                walk::<E>(xml, source, &child, targets, rewrite, splice, changed)?;
            }
            crate::xml::Content::End(_) => return Ok(()),
            _ => {}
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
            r#"<v n = 'Old' keep="1"/><v keep="2"></v><f/></root>"#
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
                r#"<v n="New" keep="1"/><v keep="2" n="Added"/><f/></root>"#
            )
        );
        let kept = rewrite_values::<OxmlError>(xml.as_bytes(), &targets, |_, _| Ok(Edit::Keep));
        assert_eq!(kept.unwrap(), None);
    }
}
