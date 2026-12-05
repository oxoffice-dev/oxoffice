//! The body story blocks `docx layout --find` and `--body-index` select:
//! paragraphs and tables, direct or inside a block content control at any
//! depth, each named as `docx text --json` names a paragraph (its
//! `body_index` and `path`), with its text.

use oxoffice_docx_oxml::content_control::{CT_Sdt, SdtContent};
use oxoffice_docx_oxml::document::{BodyContent, CT_Body};
use oxoffice_docx_oxml::table::CT_Tbl;
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// What `docx layout` lists: every direct body item when empty.
#[derive(Debug, Default)]
pub(crate) struct LayoutSelection {
    /// Only the paragraphs and tables whose text contains this.
    pub find: Option<String>,
    /// Only this direct body item and, for a block content control, the
    /// paragraphs and tables it holds.
    pub body_index: Option<usize>,
    /// With `body_index`: the one paragraph or table at these content
    /// indexes, from the control down to it.
    pub path: Vec<usize>,
}

impl LayoutSelection {
    pub(crate) fn is_empty(&self) -> bool {
        self.find.is_none() && self.body_index.is_none()
    }
}

/// One block of the body story: a direct body item, or a paragraph or table
/// of a block content control.
pub(crate) struct LayoutItem {
    pub body_index: usize,
    /// The content indexes from the direct control down to the block, empty
    /// for a direct body item.
    pub path: Vec<usize>,
    /// `path` as `docx text --json` writes it, one `{kind, index}` segment
    /// per index.
    pub segments: Vec<Value>,
    pub kind: &'static str,
    /// The accepted text of a paragraph; of a table, its cells by row (tab
    /// between cells, newline between rows); none for a control.
    pub text: Option<String>,
}

impl LayoutItem {
    /// The model path the layout places it by: the direct body index, then
    /// `path`.
    pub(crate) fn layout_path(&self) -> Vec<usize> {
        std::iter::once(self.body_index)
            .chain(self.path.iter().copied())
            .collect()
    }
}

fn table_text(table: &CT_Tbl) -> String {
    table
        .rows
        .iter()
        .map(|row| {
            row.cells
                .iter()
                .map(|cell| cell.accepted_text())
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn segment(kind: &str, index: usize) -> Value {
    json!({ "kind": kind, "index": index })
}

/// Push the paragraphs and tables of `control`, at any depth, in order.
fn control_items(
    body_index: usize,
    control: &CT_Sdt,
    path: &[usize],
    segments: &[Value],
    items: &mut Vec<LayoutItem>,
) {
    for (index, content) in control.content.iter().enumerate() {
        let mut item_path = path.to_vec();
        item_path.push(index);
        let mut item_segments = segments.to_vec();
        let (kind, text) = match content {
            SdtContent::Paragraph(paragraph) => ("paragraph", paragraph.accepted_text()),
            SdtContent::Table(table) => ("table", table_text(table)),
            SdtContent::ContentControl(nested) => {
                item_segments.push(segment("content-control", index));
                control_items(body_index, nested, &item_path, &item_segments, items);
                continue;
            }
            _ => continue,
        };
        item_segments.push(segment(kind, index));
        items.push(LayoutItem {
            body_index,
            path: item_path,
            segments: item_segments,
            kind,
            text: Some(text),
        });
    }
}

/// Direct body item `body_index`, then, for a block content control, every
/// paragraph and table it holds.
fn body_item(body_index: usize, content: &BodyContent, items: &mut Vec<LayoutItem>) {
    let (kind, text) = match content {
        BodyContent::Paragraph(paragraph) => ("paragraph", Some(paragraph.accepted_text())),
        BodyContent::Table(table) => ("table", Some(table_text(table))),
        BodyContent::ContentControl(_) => ("content-control", None),
        BodyContent::RawXml(_) => ("unsupported-xml", None),
    };
    items.push(LayoutItem {
        body_index,
        path: Vec::new(),
        segments: Vec::new(),
        kind,
        text,
    });
    if let BodyContent::ContentControl(control) = content {
        control_items(body_index, control, &[], &[], items);
    }
}

/// The blocks `selection` names, in document order. An empty text to find,
/// a body index past the body, or a path that names no paragraph or table
/// of that control, is an error; a text found nowhere is an empty list.
pub(crate) fn select(body: &CT_Body, selection: &LayoutSelection) -> Result<Vec<LayoutItem>> {
    if selection.find.as_deref() == Some("") {
        return Err("--find needs a text: an empty one would match every paragraph".into());
    }
    let mut items = Vec::new();
    match selection.body_index {
        Some(body_index) => {
            let content = body.content.get(body_index).ok_or_else(|| {
                format!(
                    "body item {body_index} does not exist: the body has {} items",
                    body.content.len()
                )
            })?;
            body_item(body_index, content, &mut items);
            if !selection.path.is_empty() {
                items.retain(|item| item.path == selection.path);
                if items.is_empty() {
                    return Err(format!(
                        "path {:?} names no paragraph or table of a block content control in body item {body_index}",
                        selection.path
                    )
                    .into());
                }
            }
        }
        None => {
            for (body_index, content) in body.content.iter().enumerate() {
                body_item(body_index, content, &mut items);
            }
        }
    }
    if let Some(find) = &selection.find {
        items.retain(|item| item.text.as_deref().is_some_and(|text| text.contains(find)));
    }
    Ok(items)
}
