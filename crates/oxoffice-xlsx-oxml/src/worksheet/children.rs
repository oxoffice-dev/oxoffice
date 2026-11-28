//! Children of a worksheet that come in several elements
//! (`conditionalFormatting`) or are written whole by one piece
//! (`dataValidations`, `tableParts`): read and replaced by their ranges in
//! the source bytes.

use super::{SheetIndex, WORKSHEET_CHILDREN};
use crate::xml::{Result, Splice, append_to};

/// The bytes of each root child of `xml` named `local`, in order.
pub fn children_named<'a>(xml: &'a [u8], index: &SheetIndex, local: &str) -> Vec<&'a [u8]> {
    index
        .children
        .iter()
        .filter(|child| child.name == local)
        .map(|child| &xml[child.range.clone()])
        .collect()
}

/// `xml`, a sheet part `index` was built from, with every root child named
/// `local` replaced by `blocks`, written together where the first was, or
/// at the schema position when the sheet has none. No block removes them.
pub fn replace_children(
    xml: &[u8],
    index: &SheetIndex,
    local: &str,
    blocks: &[Vec<u8>],
) -> Result<Vec<u8>> {
    debug_assert!(WORKSHEET_CHILDREN.contains(&local));
    let content: Vec<u8> = blocks.iter().flatten().copied().collect();
    let existing: Vec<_> = index
        .children
        .iter()
        .filter(|child| child.name == local)
        .collect();
    let mut splice = Splice::default();
    if let Some((first, rest)) = existing.split_first() {
        splice.replace(first.range.clone(), content);
        for child in rest {
            splice.replace(child.range.clone(), Vec::new());
        }
    } else if content.is_empty() {
        return Ok(xml.to_vec());
    } else if index.root.is_self_closing() {
        append_to(&mut splice, &index.root, &index.root_tag, None, content);
    } else {
        splice.insert(index.insertion_point(local), content);
    }
    Ok(splice.apply(xml))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn children_are_replaced_where_the_first_was_or_added_at_their_place() {
        let xml = br#"<worksheet><sheetData/><conditionalFormatting sqref="A1"/><mergeCells count="0"/><conditionalFormatting sqref="B1"/><pageMargins/></worksheet>"#;
        let index = SheetIndex::build(xml).unwrap();
        let one = [b"<conditionalFormatting sqref=\"C1\"/>".to_vec()];
        let out = replace_children(xml, &index, "conditionalFormatting", &one).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            r#"<worksheet><sheetData/><conditionalFormatting sqref="C1"/><mergeCells count="0"/><pageMargins/></worksheet>"#
        );
        let validations = [b"<dataValidations count=\"0\"/>".to_vec()];
        let out = replace_children(xml, &index, "dataValidations", &validations).unwrap();
        assert!(
            String::from_utf8(out)
                .unwrap()
                .ends_with(r#"<dataValidations count="0"/><pageMargins/></worksheet>"#)
        );
        assert_eq!(
            children_named(xml, &index, "conditionalFormatting").len(),
            2
        );
        let none = replace_children(xml, &index, "conditionalFormatting", &[]).unwrap();
        assert!(
            !String::from_utf8(none)
                .unwrap()
                .contains("conditionalFormatting")
        );
    }
}
