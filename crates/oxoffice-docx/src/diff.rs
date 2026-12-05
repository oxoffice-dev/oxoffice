//! The difference between two documents: the text of every story, and, with
//! [`DiffOptions::form`], the form of the paragraphs whose text did not
//! change. See `specs/2026-12-05-docx-diff-form.md`.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use oxoffice_docx_oxml::content_control::{CT_Sdt, SdtContent};
use oxoffice_docx_oxml::document::BodyContent;
use oxoffice_docx_oxml::table::{CT_Row, CT_Tbl, CT_Tc, CellContent};
use oxoffice_docx_oxml::text::CT_P;
use serde_json::{Value, json};

use oxoffice_docx_layout::table::effective_table_cell_layers;
use oxoffice_docx_oxml::properties::{CT_PPr, CT_RPr};

use crate::ContentLocation;
use crate::diff_form::{ParagraphForm, compare};
use crate::{Document, HdrFtrType, HeaderFooterKind, Result, StoryId, StoryItemKind, StoryKind};

/// What [`diff`] compares besides the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffOptions {
    /// Also compare, where the text did not change, the resolved run
    /// formatting, paragraph style, numbering, alignment, indentation and
    /// spacing.
    pub form: bool,
}

/// One compared paragraph or block content control: its story kind, its
/// location as the diff prints it between brackets, and its accepted-view
/// text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffItem {
    /// `body`, `table_cell`, `header`, `footer`, `footnote`, `endnote`,
    /// `comment` or `text_box`.
    pub story: &'static str,
    /// `12` for the twelfth body paragraph, else a story location such as
    /// `table 1, row 1, cell 2, paragraph 1`.
    pub location: String,
    pub text: String,
}

/// A paragraph whose text changed (both sides), was added (`old` is `None`)
/// or removed (`new` is `None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextChange {
    pub old: Option<DiffItem>,
    pub new: Option<DiffItem>,
}

/// A change of form of a paragraph whose text did not change.
#[derive(Clone, Debug, PartialEq)]
pub struct FormChange {
    /// The story kind, as [`DiffItem::story`].
    pub story: &'static str,
    /// The paragraph's location in the old and the new document.
    pub old_location: String,
    pub new_location: String,
    /// `run` (the characters `start..end` of the paragraph's text, counted
    /// in characters from zero, end excluded) or `paragraph` (`start` and
    /// `end` are `None`).
    pub part: &'static str,
    pub start: Option<usize>,
    pub end: Option<usize>,
    /// Each key that differs with its old and new values.
    pub changes: Vec<(&'static str, Value, Value)>,
}

/// How many changes there are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffSummary {
    pub changed: usize,
    pub added: usize,
    pub removed: usize,
    /// The changes of form; `None` when the form was not compared.
    pub form: Option<usize>,
}

impl DiffSummary {
    /// Every change counted.
    pub fn total(&self) -> usize {
        self.changed + self.added + self.removed + self.form.unwrap_or(0)
    }
}

/// The differences between two documents: [`diff`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    pub changes: Vec<TextChange>,
    /// The changes of form, when they were compared ([`DiffOptions::form`]),
    /// in the order of the stories and of the paragraphs.
    pub form: Vec<FormChange>,
    /// Stories that could not be read, named instead of dropped.
    pub not_compared: Vec<String>,
    pub summary: DiffSummary,
}

impl Diff {
    /// Whether the documents do not differ and everything was compared.
    pub fn is_empty(&self) -> bool {
        self.summary.total() == 0 && self.not_compared.is_empty()
    }

    /// The diff as schema-1 JSON, as the CLI prints it without the file
    /// names. The form, when compared, adds the count `form_changes` and the
    /// list `form` to the flat record (`xlsx diff --form` nests its count in
    /// `summary.form`).
    pub fn to_json_value(&self) -> Value {
        let side = |item: &Option<DiffItem>, field: fn(&DiffItem) -> &str| {
            item.as_ref().map(|item| field(item).to_owned())
        };
        let differences: Vec<Value> = self
            .changes
            .iter()
            .map(|change| {
                let (kind, story) = match (&change.old, &change.new) {
                    (Some(item), Some(_)) => ("changed", item.story),
                    (None, Some(item)) => ("added", item.story),
                    (Some(item), None) => ("removed", item.story),
                    (None, None) => unreachable!("a change has at least one side"),
                };
                json!({
                    "change": kind,
                    "story": story,
                    "location_a": side(&change.old, |item| &item.location),
                    "text_a": side(&change.old, |item| &item.text),
                    "location_b": side(&change.new, |item| &item.location),
                    "text_b": side(&change.new, |item| &item.text),
                })
            })
            .collect();
        let mut record = json!({
            "scope": "all-supported-stories",
            "revision_view": "accepted",
            "changed": self.summary.changed,
            "added": self.summary.added,
            "removed": self.summary.removed,
            "differences": differences,
            "not_compared": self.not_compared,
        });
        if let Some(count) = self.summary.form {
            let form: Vec<Value> = self
                .form
                .iter()
                .map(|change| {
                    let changes: serde_json::Map<String, Value> = change
                        .changes
                        .iter()
                        .map(|(key, old, new)| ((*key).to_owned(), json!([old, new])))
                        .collect();
                    json!({
                        "story": change.story,
                        "location_a": change.old_location,
                        "location_b": change.new_location,
                        "part": change.part,
                        "start": change.start,
                        "end": change.end,
                        "changes": changes,
                    })
                })
                .collect();
            record["form_changes"] = json!(count);
            record["form"] = json!(form);
        }
        record
    }

    /// The diff as schema-1 JSON text, pretty-printed.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_json_value()).unwrap_or_default()
    }
}

impl FormChange {
    /// The change as the CLI prints it: `[12] chars 4-10  bold false -> true`.
    pub fn to_line(&self) -> String {
        let location = if self.old_location == self.new_location {
            self.old_location.clone()
        } else {
            format!("{} -> {}", self.old_location, self.new_location)
        };
        let place = match (self.start, self.end) {
            (Some(start), Some(end)) => format!("chars {start}-{end}"),
            _ => "paragraph".to_owned(),
        };
        let keys: Vec<String> = self
            .changes
            .iter()
            .map(|(key, old, new)| format!("{key} {old} -> {new}"))
            .collect();
        format!("[{location}] {place}  {}", keys.join(", "))
    }
}

/// Compare the paragraph text of every story of two documents: the body, the
/// table cells of the body, the text boxes, the headers and footers of each
/// section, the footnotes, the endnotes and the comments. Comments pair by
/// author and text, then by author and anchor text, not by their order in
/// the file.
pub fn diff(old: &Document, new: &Document, options: &DiffOptions) -> Result<Diff> {
    let (streams_a, mut not_compared) = diff_streams(old, options.form, OLD)?;
    let (streams_b, not_compared_b) = diff_streams(new, options.form, NEW)?;
    for entry in not_compared_b {
        if !not_compared.contains(&entry) {
            not_compared.push(entry);
        }
    }

    // Streams pair by name, in the order of the first file and then of the
    // streams that only the second file has.
    let mut names: Vec<&str> = streams_a
        .iter()
        .map(|stream| stream.name.as_str())
        .collect();
    for stream in &streams_b {
        if !names.contains(&stream.name.as_str()) {
            names.push(&stream.name);
        }
    }
    let mut changes = Vec::new();
    let mut matched = Vec::new();
    for name in names {
        let (items_a, items_b) = (
            stream_items(&streams_a, name),
            stream_items(&streams_b, name),
        );
        let found = options.form.then_some(&mut matched);
        if name == "comments" {
            changes.extend(diff_comments(old, items_a, new, items_b, found));
        } else {
            changes.extend(diff_items(items_a, items_b, found));
        }
    }
    let mut form = Vec::new();
    if options.form {
        for (a, b) in &matched {
            match form_changes(old, a, new, b) {
                Ok(found) => form.extend(found),
                Err(reason) => {
                    let entry = format!("the form of the {} ({reason})", a.story_label());
                    if !not_compared.contains(&entry) {
                        not_compared.push(entry);
                    }
                }
            }
        }
    }
    let count = |a: bool, b: bool| {
        changes
            .iter()
            .filter(|(before, after)| before.is_some() == a && after.is_some() == b)
            .count()
    };
    let summary = DiffSummary {
        changed: count(true, true),
        added: count(false, true),
        removed: count(true, false),
        form: options.form.then_some(form.len()),
    };
    let public = |item: &Item<'_>| DiffItem {
        story: item.story,
        location: item.location.clone(),
        text: item.text.clone(),
    };
    Ok(Diff {
        changes: changes
            .iter()
            .map(|(before, after)| TextChange {
                old: before.as_ref().map(public),
                new: after.as_ref().map(public),
            })
            .collect(),
        form,
        not_compared,
        summary,
    })
}

/// The changes of form of a pair of paragraphs of the same text.
fn form_changes(
    old: &Document,
    a: &Item<'_>,
    new: &Document,
    b: &Item<'_>,
) -> std::result::Result<Vec<FormChange>, String> {
    let (Some(left), Some(right)) = (a.form(old, OLD)?, b.form(new, NEW)?) else {
        return Ok(Vec::new());
    };
    Ok(compare(&left, &right)
        .into_iter()
        .map(|change| FormChange {
            story: a.story,
            old_location: a.location.clone(),
            new_location: b.location.clone(),
            part: if change.range.is_some() {
                "run"
            } else {
                "paragraph"
            },
            start: change.range.map(|(start, _)| start),
            end: change.range.map(|(_, end)| end),
            changes: change.changes,
        })
        .collect())
}

/// How the two documents are named in a story that cannot be read; the CLI
/// puts the file names in their place.
pub const OLD_DOCUMENT: &str = "old document";
/// See [`OLD_DOCUMENT`].
pub const NEW_DOCUMENT: &str = "new document";
const OLD: &str = OLD_DOCUMENT;
const NEW: &str = NEW_DOCUMENT;

/// Where a paragraph's form is read from.
#[derive(Clone)]
enum Source<'a> {
    None,
    /// A body paragraph, resolved in place.
    Parsed(&'a CT_P),
    /// A paragraph of a table of the body, with the paragraph and run layers
    /// its table style resolved for the cell.
    Cell(&'a CT_P, Rc<(CT_PPr, Option<CT_RPr>)>),
    /// A paragraph of another story, read from its package part.
    Story(ContentLocation),
}

/// One compared paragraph or block content control.
#[derive(Clone)]
struct Item<'a> {
    story: &'static str,
    location: String,
    text: String,
    /// The comment this item belongs to, by its index in the comments part.
    comment: Option<usize>,
    source: Source<'a>,
}

impl Item<'_> {
    /// What the diff names a story of this item as.
    fn story_label(&self) -> String {
        format!("{} paragraphs", self.story.replace('_', " "))
    }

    /// The form of the paragraph; an error names why a story could not be
    /// read, a paragraph with no source (the form was not asked) gives none.
    fn form(
        &self,
        doc: &Document,
        side: &str,
    ) -> std::result::Result<Option<ParagraphForm>, String> {
        match &self.source {
            Source::None => Ok(None),
            Source::Parsed(paragraph) => Ok(Some(doc.paragraph_form(paragraph, None))),
            Source::Cell(paragraph, layers) => Ok(Some(
                doc.paragraph_form(paragraph, Some((&layers.0, layers.1.as_ref()))),
            )),
            Source::Story(location) => {
                let snapshot = doc
                    .story_range_paragraph_snapshot(location)
                    .map_err(|error| format!("{error}, in the {side}"))?;
                let paragraph = CT_P::from_xml_fragment(snapshot.xml())
                    .map_err(|error| format!("{error}, in the {side}"))?;
                Ok(Some(doc.paragraph_form(&paragraph, None)))
            }
        }
    }
}

/// The items that the diff compares as one sequence, such as the body, the
/// tables of the body, or one header. Streams of two files pair by name.
struct Stream<'a> {
    name: String,
    items: Vec<Item<'a>>,
}

/// Read every story of a document into comparable streams, and name the
/// stories that could not be read instead of dropping them silently.
fn diff_streams<'a>(
    doc: &'a Document,
    form: bool,
    side: &str,
) -> Result<(Vec<Stream<'a>>, Vec<String>)> {
    let body = doc
        .document
        .body
        .paragraphs()
        .enumerate()
        .map(|(index, paragraph)| Item {
            story: "body",
            location: (index + 1).to_string(),
            text: paragraph.accepted_text(),
            comment: None,
            source: if form {
                Source::Parsed(paragraph)
            } else {
                Source::None
            },
        })
        .collect();
    let mut streams = vec![Stream {
        name: "body".to_owned(),
        items: body,
    }];

    // The table cells of the body use the `text --json` traversal, for every
    // table the body holds: a table inside a block content control is a
    // table, whose cells the body paragraphs do not hold.
    let mut cells = Vec::new();
    let mut table_number = 0;
    for content in &doc.document.body.content {
        let mut tables = Vec::new();
        match content {
            BodyContent::Table(table) => tables.push(table.as_ref()),
            BodyContent::ContentControl(control) => control_tables(control, &mut tables),
            _ => {}
        }
        for table in tables {
            table_number += 1;
            let mut paragraphs = Vec::new();
            collect_table_paragraphs(&[], table, &mut paragraphs);
            // The table style's layers by paragraph, as layout resolves them.
            let layers: HashMap<*const CT_P, Rc<(CT_PPr, Option<CT_RPr>)>> = if form {
                effective_table_cell_layers(table, &doc.styles)
                    .into_iter()
                    .map(|(paragraph, ppr, rpr)| (paragraph as *const CT_P, Rc::new((ppr, rpr))))
                    .collect()
            } else {
                HashMap::new()
            };
            cells.extend(paragraphs.into_iter().map(|(path, paragraph)| Item {
                story: "table_cell",
                location: format!("table {table_number}, {}", path_label(&path)),
                text: paragraph.accepted_text(),
                comment: None,
                source: match layers.get(&(paragraph as *const CT_P)) {
                    Some(layers) => Source::Cell(paragraph, Rc::clone(layers)),
                    None if form => Source::Parsed(paragraph),
                    None => Source::None,
                },
            }));
        }
    }
    streams.push(Stream {
        name: "tables".to_owned(),
        items: cells,
    });

    let mut not_compared = Vec::new();
    match other_story_streams(doc, form) {
        Ok((other, unsupported)) => {
            streams.extend(other);
            not_compared.extend(unsupported);
        }
        Err(error) => not_compared.push(format!(
            "headers, footers, footnotes, endnotes, comments and text boxes of the {side} ({error})"
        )),
    }
    Ok((streams, not_compared))
}

/// The tables written in the block content control `control`, at any
/// depth of nested block controls.
fn control_tables<'a>(control: &'a CT_Sdt, tables: &mut Vec<&'a CT_Tbl>) {
    for content in &control.content {
        match content {
            SdtContent::Table(table) => tables.push(table),
            SdtContent::ContentControl(nested) => control_tables(nested, tables),
            _ => {}
        }
    }
}

/// The path of a paragraph in a table, from the table down: a kind and a
/// zero-based index per step.
type CellPath = Vec<(&'static str, usize)>;

/// Label a path one-based, such as `row 1, cell 2, paragraph 1`.
fn path_label(path: &CellPath) -> String {
    path.iter()
        .map(|(kind, index)| format!("{} {}", kind.replace('-', " "), index + 1))
        .collect::<Vec<_>>()
        .join(", ")
}

fn pushed(path: &[(&'static str, usize)], kind: &'static str, index: usize) -> CellPath {
    let mut next = path.to_vec();
    next.push((kind, index));
    next
}

type CellParagraphs<'a> = Vec<(CellPath, &'a CT_P)>;

/// The paragraphs of a table in the order of `text --json`, rows and cells
/// with their block content controls at their place, rows an accepted view
/// removes left out.
fn collect_table_paragraphs<'a>(
    path: &[(&'static str, usize)],
    table: &'a CT_Tbl,
    output: &mut CellParagraphs<'a>,
) {
    for boundary in 0..=table.rows.len() {
        for (control_index, (at, _, control)) in table.content_controls.iter().enumerate() {
            if *at == boundary {
                let control_path = pushed(path, "content-control", control_index);
                collect_control_paragraphs(&control_path, control, output);
            }
        }
        if let Some(row) = table.rows.get(boundary)
            && !row.accepted_view_removes()
        {
            collect_row_paragraphs(&pushed(path, "row", boundary), row, output);
        }
    }
}

fn collect_row_paragraphs<'a>(
    path: &[(&'static str, usize)],
    row: &'a CT_Row,
    output: &mut CellParagraphs<'a>,
) {
    for boundary in 0..=row.cells.len() {
        for (control_index, (at, _, control)) in row.content_controls.iter().enumerate() {
            if *at == boundary {
                let control_path = pushed(path, "content-control", control_index);
                collect_control_paragraphs(&control_path, control, output);
            }
        }
        if let Some(cell) = row.cells.get(boundary) {
            collect_cell_paragraphs(&pushed(path, "cell", boundary), cell, output);
        }
    }
}

fn collect_cell_paragraphs<'a>(
    path: &[(&'static str, usize)],
    cell: &'a CT_Tc,
    output: &mut CellParagraphs<'a>,
) {
    for (index, content) in cell.content.iter().enumerate() {
        match content {
            CellContent::Paragraph(paragraph) => {
                output.push((pushed(path, "paragraph", index), paragraph));
            }
            CellContent::Table(table) => {
                collect_table_paragraphs(&pushed(path, "table", index), table, output);
            }
            CellContent::ContentControl(control) => {
                collect_control_paragraphs(
                    &pushed(path, "content-control", index),
                    control,
                    output,
                );
            }
        }
    }
}

fn collect_control_paragraphs<'a>(
    path: &[(&'static str, usize)],
    control: &'a CT_Sdt,
    output: &mut CellParagraphs<'a>,
) {
    for (index, content) in control.content.iter().enumerate() {
        match content {
            SdtContent::Paragraph(paragraph) => {
                output.push((pushed(path, "paragraph", index), paragraph));
            }
            SdtContent::Table(table) => {
                collect_table_paragraphs(&pushed(path, "table", index), table, output);
            }
            SdtContent::Row(row) if row.accepted_view_removes() => {}
            SdtContent::Row(row) => {
                collect_row_paragraphs(&pushed(path, "row", index), row, output);
            }
            SdtContent::Cell(cell) => {
                collect_cell_paragraphs(&pushed(path, "cell", index), cell, output);
            }
            SdtContent::ContentControl(nested) => {
                collect_control_paragraphs(&pushed(path, "content-control", index), nested, output);
            }
            SdtContent::Run(_) | SdtContent::RawXml(_) => {}
        }
    }
}

/// Read the stories beyond the main body and its tables: text boxes of the
/// body, headers and footers named by section and type, footnotes, endnotes,
/// and comments. Each package part is one stream. Only the direct paragraphs
/// and block content controls of a story are read, so the text of an inline
/// control or a field is not compared twice.
fn other_story_streams<'a>(doc: &Document, form: bool) -> Result<(Vec<Stream<'a>>, Vec<String>)> {
    // A header or footer part is named by the first section that references
    // it explicitly, so that a renamed part still pairs with its section.
    let mut section_names: Vec<(String, String)> = Vec::new();
    for section in 0..doc.section_count() {
        for (kind, kind_name) in [
            (HeaderFooterKind::Header, "header"),
            (HeaderFooterKind::Footer, "footer"),
        ] {
            for (hdr_type, type_name) in [
                (HdrFtrType::Default, "default"),
                (HdrFtrType::First, "first"),
                (HdrFtrType::Even, "even"),
            ] {
                if let Some(story) = doc.section_story(section, kind, hdr_type)?
                    && !story.is_inherited()
                    && !section_names
                        .iter()
                        .any(|(part, _)| part == story.story().part_name())
                {
                    section_names.push((
                        story.story().part_name().to_owned(),
                        format!("{kind_name} {type_name}, section {}", section + 1),
                    ));
                }
            }
        }
    }

    let mut main_part = None;
    let mut streams: Vec<(String, Stream<'a>)> = Vec::new();
    let mut unsupported = Vec::new();
    // The current owner and its paragraph and content control counts so far.
    let mut owner: Option<(StoryId, [usize; 2])> = None;
    for item in doc.story_item_snapshots()? {
        let story = item.location().story();
        let part = story.part_name();
        if story.kind() == StoryKind::Body {
            main_part = Some(part.to_owned());
            continue;
        }
        if story.kind() == StoryKind::TableCell && main_part.as_deref() == Some(part) {
            continue;
        }
        if !item.is_direct_child() {
            continue;
        }
        // Paragraphs and block content controls count apart within their
        // owner, so `paragraph 2` is the second paragraph of its story.
        let (item_name, is_paragraph) = match item.location().item_kind() {
            StoryItemKind::Paragraph => ("paragraph", true),
            StoryItemKind::ContentControl => ("content control", false),
            // A table's text is read from its cells, which are stories of
            // their own, and the other direct items carry no text.
            _ => continue,
        };
        if owner.as_ref().is_none_or(|(current, _)| current != story) {
            owner = Some((story.clone(), [0, 0]));
        }
        let ordinal = match &mut owner {
            Some((_, counts)) => {
                let count = &mut counts[usize::from(!is_paragraph)];
                *count += 1;
                *count
            }
            None => unreachable!("the owner was just set"),
        };
        let (story_name, owner_name) = match story.kind() {
            StoryKind::Header => ("header", None),
            StoryKind::Footer => ("footer", None),
            StoryKind::Footnote => ("footnote", Some("footnote")),
            StoryKind::Endnote => ("endnote", Some("endnote")),
            StoryKind::Comment => ("comment", Some("comment")),
            StoryKind::TableCell => ("table_cell", Some("table cell")),
            StoryKind::TextBox => ("text_box", Some("text box")),
            _ => {
                let entry = format!("a story of an unsupported kind in {part}");
                if !unsupported.contains(&entry) {
                    unsupported.push(entry);
                }
                continue;
            }
        };
        let position = match streams
            .iter()
            .position(|(stream_part, _)| stream_part == part)
        {
            Some(position) => position,
            None => {
                let name = section_names
                    .iter()
                    .find(|(named_part, _)| named_part == part)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| match story.kind() {
                        StoryKind::Header | StoryKind::Footer => format!("{story_name} {part}"),
                        StoryKind::Footnote => "footnotes".to_owned(),
                        StoryKind::Endnote => "endnotes".to_owned(),
                        StoryKind::Comment => "comments".to_owned(),
                        _ if main_part.as_deref() == Some(part) => String::new(),
                        _ => part.to_owned(),
                    });
                streams.push((
                    part.to_owned(),
                    Stream {
                        name,
                        items: Vec::new(),
                    },
                ));
                streams.len() - 1
            }
        };
        let stream = &mut streams[position].1;
        // A note or a comment names itself. A header or a footer takes the
        // name of its stream, and a cell or a text box is placed in it.
        let mut location = Vec::new();
        let names_itself = matches!(
            story.kind(),
            StoryKind::Footnote | StoryKind::Endnote | StoryKind::Comment
        );
        if !names_itself && !stream.name.is_empty() {
            location.push(stream.name.clone());
        }
        if let Some(owner_name) = owner_name {
            location.push(format!("{owner_name} {}", story.owner_index() + 1));
        }
        location.push(format!("{item_name} {ordinal}"));
        stream.items.push(Item {
            story: story_name,
            location: location.join(", "),
            text: item.text().unwrap_or_default().to_owned(),
            comment: (story.kind() == StoryKind::Comment).then(|| story.owner_index()),
            source: if form && is_paragraph {
                Source::Story(item.location().clone())
            } else {
                Source::None
            },
        });
    }
    Ok((
        streams.into_iter().map(|(_, stream)| stream).collect(),
        unsupported,
    ))
}

/// The items of the stream with this name, or none when the file lacks it.
fn stream_items<'a, 'b>(streams: &'b [Stream<'a>], name: &str) -> &'b [Item<'a>] {
    streams
        .iter()
        .find(|stream| stream.name == name)
        .map_or(&[], |stream| stream.items.as_slice())
}

/// A removed item, an added item, or both for a changed item.
type ItemChange<'a> = (Option<Item<'a>>, Option<Item<'a>>);

/// Pair the items of two streams that differ. Matched items come from a
/// shortest edit script between their texts. Between two matches, removed
/// and added items pair in order as changed items, and the rest stay removed
/// or added. The matched pairs, whose text did not change, go to `matched`
/// when the caller wants them.
fn diff_items<'a>(
    a: &[Item<'a>],
    b: &[Item<'a>],
    matched: Option<&mut Vec<(Item<'a>, Item<'a>)>>,
) -> Vec<ItemChange<'a>> {
    // Equal texts share one number, so the edit search compares integers.
    let mut numbers: HashMap<&str, u32> = HashMap::new();
    let mut numbered = Vec::with_capacity(a.len() + b.len());
    for item in a.iter().chain(b) {
        let next = numbers.len() as u32;
        numbered.push(*numbers.entry(item.text.as_str()).or_insert(next));
    }
    let (numbers_a, numbers_b) = numbered.split_at(a.len());
    let mut matches = Vec::new();
    let mut frontiers = Frontiers::new(a.len() + b.len());
    matching_indexes(
        numbers_a,
        0..a.len(),
        numbers_b,
        0..b.len(),
        &mut frontiers,
        &mut matches,
    );
    if let Some(matched) = matched {
        matched.extend(matches.iter().map(|&(i, j)| (a[i].clone(), b[j].clone())));
    }
    matches.push((a.len(), b.len()));
    let mut changes = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (next_i, next_j) in matches {
        let removed = &a[i..next_i];
        let added = &b[j..next_j];
        for index in 0..removed.len().max(added.len()) {
            changes.push((removed.get(index).cloned(), added.get(index).cloned()));
        }
        i = next_i + 1;
        j = next_j + 1;
    }
    changes
}

/// What identifies a comment across a save: Word and Google Docs write the
/// comments of a file in another order than the file they opened, Word may
/// drop the reply links, and Google rewrites the dates and may drop an anchor.
struct CommentIdentity {
    author: String,
    text: String,
    anchor: String,
    date: String,
    /// The author and text of its parent, which survive a save as its own do.
    parent: Option<(String, String)>,
}

/// The identity of each comment of `doc`, in the order of its comments part.
/// The anchor is only a second key, so a file whose anchors cannot be read
/// is compared without them.
fn comment_identities(doc: &Document) -> Vec<CommentIdentity> {
    let comments = doc.comments();
    let anchors = doc.comment_anchor_snapshot_results().unwrap_or_default();
    let by_id: HashMap<i32, (String, String)> = comments
        .iter()
        .map(|comment| {
            (
                comment.id(),
                (
                    comment.author().unwrap_or_default().to_owned(),
                    comment.text(),
                ),
            )
        })
        .collect();
    comments
        .iter()
        .map(|comment| CommentIdentity {
            author: comment.author().unwrap_or_default().to_owned(),
            text: comment.text(),
            anchor: anchors
                .get(&comment.id())
                .and_then(|snapshot| snapshot.as_ref().ok())
                .and_then(|(_, text)| text.clone())
                .unwrap_or_default(),
            date: comment.date().unwrap_or_default().to_owned(),
            parent: comment
                .parent_id()
                .and_then(|parent| by_id.get(&parent).cloned()),
        })
        .collect()
}

/// Pair the comments of two files by what identifies them rather than by
/// part order, then compare the paragraphs of each pair. A comment matches
/// one by the same author with the same text first, then one by the same
/// author on the same anchor text, whose paragraphs show as changed. Among
/// the candidates of a pass, pairs with the same anchor, then the same date,
/// then the same parent are taken first, so two equal replies pair with the
/// one in their own thread. What is left is removed or added whole. Items of
/// the comments part that belong to no comment, such as the cells of a table
/// in a comment, are compared in order after them.
fn diff_comments<'a>(
    doc_a: &Document,
    items_a: &[Item<'a>],
    doc_b: &Document,
    items_b: &[Item<'a>],
    mut matched: Option<&mut Vec<(Item<'a>, Item<'a>)>>,
) -> Vec<ItemChange<'a>> {
    let (comments_a, comments_b) = (comment_identities(doc_a), comment_identities(doc_b));
    // Items grouped by comment in part order, and the rest.
    let group = |items: &[Item<'a>], count: usize| {
        let mut owners: Vec<usize> = Vec::new();
        let mut grouped: HashMap<usize, Vec<Item<'a>>> = HashMap::new();
        let mut rest = Vec::new();
        for item in items {
            match item.comment {
                Some(owner) if owner < count => {
                    let entry = grouped.entry(owner).or_default();
                    if entry.is_empty() {
                        owners.push(owner);
                    }
                    entry.push(item.clone());
                }
                _ => rest.push(item.clone()),
            }
        }
        (owners, grouped, rest)
    };
    let (owners_a, mut grouped_a, rest_a) = group(items_a, comments_a.len());
    let (owners_b, mut grouped_b, rest_b) = group(items_b, comments_b.len());

    let mut paired_a: HashMap<usize, usize> = HashMap::new();
    let mut paired_b: HashMap<usize, usize> = HashMap::new();
    for exact in [true, false] {
        let key = |identity: &CommentIdentity| -> Option<(String, String)> {
            if exact {
                Some((identity.author.clone(), identity.text.clone()))
            } else {
                (!identity.anchor.is_empty())
                    .then(|| (identity.author.clone(), identity.anchor.clone()))
            }
        };
        let mut buckets: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for &b in owners_b.iter().filter(|b| !paired_b.contains_key(b)) {
            if let Some(key) = key(&comments_b[b]) {
                buckets.entry(key).or_default().push(b);
            }
        }
        let mut candidates = Vec::new();
        for &a in owners_a.iter().filter(|a| !paired_a.contains_key(a)) {
            let left = &comments_a[a];
            for &b in key(left)
                .and_then(|key| buckets.get(&key))
                .into_iter()
                .flatten()
            {
                let right = &comments_b[b];
                let score = (
                    right.anchor == left.anchor,
                    right.date == left.date,
                    right.parent == left.parent,
                );
                candidates.push((std::cmp::Reverse(score), a, b));
            }
        }
        // The best pairs first, then part order.
        candidates.sort();
        for (_, a, b) in candidates {
            if !paired_a.contains_key(&a) && !paired_b.contains_key(&b) {
                paired_a.insert(a, b);
                paired_b.insert(b, a);
            }
        }
    }

    let mut changes = Vec::new();
    // In the order of the first file, then the comments only the second has.
    for a in &owners_a {
        let items = grouped_a.remove(a).unwrap_or_default();
        match paired_a.get(a) {
            Some(b) => changes.extend(diff_items(
                &items,
                &grouped_b.remove(b).unwrap_or_default(),
                matched.as_deref_mut(),
            )),
            None => changes.extend(items.into_iter().map(|item| (Some(item), None))),
        }
    }
    for b in &owners_b {
        if let Some(items) = grouped_b.remove(b) {
            changes.extend(items.into_iter().map(|item| (None, Some(item))));
        }
    }
    changes.extend(diff_items(&rest_a, &rest_b, matched));
    changes
}

/// The forward and backward furthest-reaching `x` of each diagonal in
/// Myers' search, indexed by the diagonal `k` offset to stay non-negative.
struct Frontiers {
    forward: Vec<usize>,
    backward: Vec<usize>,
    offset: isize,
}

impl Frontiers {
    fn new(total: usize) -> Self {
        let size = total + 3;
        Self {
            forward: vec![0; 2 * size + 1],
            backward: vec![0; 2 * size + 1],
            offset: size as isize,
        }
    }

    fn slot(&self, k: isize) -> usize {
        (k + self.offset) as usize
    }
}

/// Collect the matched index pairs of a shortest edit script between two
/// ranges in order, by Myers' linear-space divide and conquer: O((N+M)D)
/// time and O(N+M) memory, where D is the number of edits. A few edits in a
/// long story therefore stay cheap.
fn matching_indexes(
    a: &[u32],
    mut a_range: Range<usize>,
    b: &[u32],
    mut b_range: Range<usize>,
    frontiers: &mut Frontiers,
    matches: &mut Vec<(usize, usize)>,
) {
    while !a_range.is_empty() && !b_range.is_empty() && a[a_range.start] == b[b_range.start] {
        matches.push((a_range.start, b_range.start));
        a_range.start += 1;
        b_range.start += 1;
    }
    let mut suffix = 0;
    while !a_range.is_empty() && !b_range.is_empty() && a[a_range.end - 1] == b[b_range.end - 1] {
        a_range.end -= 1;
        b_range.end -= 1;
        suffix += 1;
    }
    if !a_range.is_empty() && !b_range.is_empty() {
        let (x, y) = middle_snake(a, a_range.clone(), b, b_range.clone(), frontiers);
        matching_indexes(a, a_range.start..x, b, b_range.start..y, frontiers, matches);
        matching_indexes(a, x..a_range.end, b, y..b_range.end, frontiers, matches);
    }
    matches.extend((0..suffix).map(|offset| (a_range.end + offset, b_range.end + offset)));
}

/// Find a point on a shortest edit path that splits it into two halves of
/// about half its edits each. Both ranges are non-empty and differ at both
/// ends, so each half has fewer edits than the whole.
fn middle_snake(
    a: &[u32],
    a_range: Range<usize>,
    b: &[u32],
    b_range: Range<usize>,
    frontiers: &mut Frontiers,
) -> (usize, usize) {
    let (n, m) = (a_range.len(), b_range.len());
    let delta = n as isize - m as isize;
    let odd = delta & 1 == 1;
    let one = frontiers.slot(1);
    frontiers.forward[one] = 0;
    frontiers.backward[one] = 0;
    let common_prefix = |x: usize, y: usize| {
        a[a_range.start + x..a_range.end]
            .iter()
            .zip(&b[b_range.start + y..b_range.end])
            .take_while(|(left, right)| left == right)
            .count()
    };
    let common_suffix = |x: usize, y: usize| {
        a[a_range.start..a_range.end - x]
            .iter()
            .rev()
            .zip(b[b_range.start..b_range.end - y].iter().rev())
            .take_while(|(left, right)| left == right)
            .count()
    };
    for d in 0..=(n + m).div_ceil(2) as isize {
        for k in (-d..=d).rev().step_by(2) {
            let (below, above) = (frontiers.slot(k - 1), frontiers.slot(k + 1));
            let mut x =
                if k == -d || (k != d && frontiers.forward[below] < frontiers.forward[above]) {
                    frontiers.forward[above]
                } else {
                    frontiers.forward[below] + 1
                };
            let y = (x as isize - k) as usize;
            let start = (x, y);
            if x < n && y < m {
                x += common_prefix(x, y);
            }
            let slot = frontiers.slot(k);
            frontiers.forward[slot] = x;
            if odd
                && (k - delta).abs() < d
                && x + frontiers.backward[frontiers.slot(delta - k)] >= n
            {
                return (a_range.start + start.0, b_range.start + start.1);
            }
        }
        for k in (-d..=d).rev().step_by(2) {
            let (below, above) = (frontiers.slot(k - 1), frontiers.slot(k + 1));
            let mut x =
                if k == -d || (k != d && frontiers.backward[below] < frontiers.backward[above]) {
                    frontiers.backward[above]
                } else {
                    frontiers.backward[below] + 1
                };
            let mut y = (x as isize - k) as usize;
            if x < n && y < m {
                let common = common_suffix(x, y);
                x += common;
                y += common;
            }
            let slot = frontiers.slot(k);
            frontiers.backward[slot] = x;
            if !odd
                && (k - delta).abs() <= d
                && x + frontiers.forward[frontiers.slot(delta - k)] >= n
            {
                return (a_range.end - x, b_range.end - y);
            }
        }
    }
    unreachable!("two non-empty ranges always meet within half their total length of edits")
}
