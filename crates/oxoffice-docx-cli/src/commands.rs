//! CLI command implementations.

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use oxoffice_cli_support::{
    StagedOutputSet, default_output_path, ensure_output_paths_allowed,
    ensure_output_paths_allowed_without_force, ensure_output_paths_available, json_envelope,
    parse_range,
};
use oxoffice_docx::{
    BodyItemRef, CommentDate, ComparisonGranularity, ComparisonOptions, ComparisonStoryKind,
    ContentControlValueOptions, ContentLocation, CoreProperties, CustomProperty,
    CustomPropertyValue, Document, FieldDateTime, FieldEvaluationContext, PictureOccurrence,
    RasterFormat, RasterOptions, RasterOutput, ReplaceOptions, ReplacementRefusal, RevisionKind,
    RevisionStyle, RevisionView, RunRange, StoryId, StoryItemKind, StoryKind, StoryRevision,
    TextCommentOptions,
};
use oxoffice_docx_oxml::content_control::{CT_Sdt, SdtContent};
use oxoffice_docx_oxml::document::{BodyContent, CT_Document};
use oxoffice_docx_oxml::table::{CT_Row, CT_Tbl, CT_Tc, CellContent};
use oxoffice_docx_oxml::text::{CT_P, CT_R};
use quick_xml::escape::escape;
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Opens a document, with the password of `OXOFFICE_PASSWORD` when the file
/// is password-protected.
pub(crate) fn open_document<P: AsRef<Path>>(path: P) -> Result<Document> {
    match oxoffice_cli_support::input_password(path.as_ref())? {
        Some(password) => Ok(Document::open_encrypted(path, &password)?),
        None => Ok(Document::open(path)?),
    }
}

/// The package of a file, decrypted with the password of `OXOFFICE_PASSWORD`
/// when the file is password-protected.
fn open_package(path: &Path) -> Result<oxoffice_opc::OpcPackage> {
    match oxoffice_cli_support::input_password(path)? {
        Some(password) => Ok(oxoffice_opc::OpcPackage::from_encrypted_reader(
            std::fs::File::open(path).map_err(oxoffice_cli_support::io_at(path))?,
            &password,
        )?),
        None => Ok(oxoffice_opc::OpcPackage::open(path)?),
    }
}

/// The bytes of `document` to write, saved for the class of `output` (or as
/// opened when `None`): password-protected when `--encrypt` is given, or when
/// it was opened with a password and `--decrypt` is not.
fn output_bytes(document: &mut Document, output: Option<&Path>) -> Result<Vec<u8>> {
    let plain = match output {
        Some(output) => document.to_bytes_for_path(output)?,
        None => document.to_bytes()?,
    };
    match oxoffice_cli_support::output_password(document.is_password_protected())? {
        Some(password) => Ok(oxoffice_opc::OpcPackage::encrypt_bytes(&plain, &password)?),
        None => Ok(plain),
    }
}

pub struct ImageOptions<'a> {
    pub pages: Option<&'a str>,
    pub quality: u8,
    pub transparent: bool,
    /// Fail with exit code 3 when the render left content out.
    pub strict: bool,
}

/// The font switches of a render: system fonts first, bundled fonts only,
/// or neither (bundled fonts first, a system font for what they lack).
#[derive(Debug, Clone, Copy, Default)]
pub struct FontSwitches {
    pub system_fonts: bool,
    pub bundled_fonts_only: bool,
}

pub fn font_switches(system_fonts: bool, bundled_fonts_only: bool) -> FontSwitches {
    FontSwitches {
        system_fonts,
        bundled_fonts_only,
    }
}

impl FontSwitches {
    fn apply(self, options: oxoffice_docx::RenderOptions) -> oxoffice_docx::RenderOptions {
        options
            .with_system_fonts(self.system_fonts)
            .with_bundled_fonts_only(self.bundled_fonts_only)
    }

    fn any(self) -> bool {
        self.system_fonts || self.bundled_fonts_only
    }
}

/// The layout a PDF or image render draws, for its font switches and caller
/// fonts, which keep priority over every other font.
fn render_layout(
    doc: &Document,
    font_refs: &[(&str, &[u8])],
    options: oxoffice_docx::RenderOptions,
) -> Result<std::sync::Arc<oxoffice_docx::WordLayoutResult>> {
    Ok(doc.layout_for_render(font_refs, options)?)
}

pub struct RenderOptions<'a> {
    pub font_dir: Option<&'a Path>,
    pub fonts: FontSwitches,
    pub page: Option<usize>,
    pub pages: Option<&'a str>,
    pub format: &'a str,
    pub quality: u8,
    pub transparent: bool,
    pub revision_view: RevisionView,
    pub revision_style: RevisionStyle,
    pub comments: oxoffice_docx::CommentsDisplay,
    /// Fail with exit code 3 when the render left content out.
    pub strict: bool,
}

/// Which pages `render` draws and how, beyond `--page` and `--pages`: the
/// pages that hold a text, the pages that changed, one contact sheet.
#[derive(Default)]
pub struct RenderView<'a> {
    /// `--around`: the pages holding this text.
    pub around: Option<&'a str>,
    /// `--ignore-case` of `--around`.
    pub ignore_case: bool,
    /// `--body-index`: the pages holding this body item.
    pub body_index: Option<usize>,
    /// `--changed-from`: the pages that differ from this version.
    pub changed_from: Option<&'a Path>,
    /// `--max-pages`: the most pages `--around`, `--body-index` and
    /// `--changed-from` draw as separate images.
    pub max_pages: usize,
    /// `--contact-sheet`: one image of the selected pages.
    pub contact_sheet: bool,
    /// `--columns` of the contact sheet, 0 to choose.
    pub columns: usize,
    /// `--max-size` of the contact sheet, in pixels.
    pub max_size: u32,
}

/// The pages a [`RenderView`] chose, and what to tell about the choice.
struct ViewPages {
    /// Zero-based pages to draw, the cap applied.
    pages: Vec<usize>,
    /// The `selection` record of `--json`.
    record: Value,
    /// The lines printed before the images.
    notes: Vec<String>,
}

impl RenderView<'_> {
    /// The pages `--around`, `--body-index` or `--changed-from` choose, in
    /// the layout the render draws; `None` when none was asked.
    fn pick(
        &self,
        doc: &Document,
        layout: &oxoffice_docx::WordLayoutResult,
        other: Option<&oxoffice_docx::WordLayoutResult>,
    ) -> Result<Option<ViewPages>> {
        let total = layout.layout.pages.len();
        let cap = self.max_pages.max(1);
        let (all, mut record, mut notes) = if let Some(other) = other {
            let changes = oxoffice_pdf::changed_pages(&other.layout, &layout.layout);
            let from = self.changed_from.map(|p| p.display().to_string());
            let record = json!({
                "mode": "changed-from", "from": from, "page_count": changes.page_count,
                "from_page_count": changes.old_page_count,
                "changed": changes.changed.iter().map(|p| p + 1).collect::<Vec<_>>(),
                "removed": (changes.page_count..changes.old_page_count).map(|p| p + 1).collect::<Vec<_>>(),
            });
            let mut notes = Vec::new();
            if changes.old_page_count != changes.page_count {
                notes.push(format!(
                    "{} has {} pages, this document {}: pages are compared by position",
                    from.as_deref().unwrap_or("the other version"),
                    changes.old_page_count,
                    changes.page_count
                ));
            }
            if changes.changed.is_empty() {
                notes.push(format!("No page differs ({total} pages)"));
            } else {
                notes.push(format!(
                    "{} of {total} pages differ: {}",
                    changes.changed.len(),
                    page_list(&changes.changed)
                ));
            }
            if changes.old_page_count > changes.page_count {
                let removed = (changes.page_count..changes.old_page_count).collect::<Vec<_>>();
                notes.push(format!(
                    "{} page(s) of the other version are removed: {}",
                    removed.len(),
                    page_list(&removed)
                ));
            }
            (changes.changed, record, notes)
        } else {
            let target = match (self.around, self.body_index) {
                (Some(text), _) => oxoffice_docx::PageTarget::Text {
                    text,
                    ignore_case: self.ignore_case,
                },
                (None, Some(index)) => oxoffice_docx::PageTarget::BodyIndex(index),
                (None, None) => return Ok(None),
            };
            let found = doc.pages_holding(layout, target)?;
            if found.body_indexes.is_empty() {
                return Err(format!(
                    "no body item contains {:?} (only the body is searched, not headers, footers, text boxes or notes)",
                    self.around.unwrap_or_default()
                )
                .into());
            }
            if found.pages.is_empty() {
                return Err("the body item takes no room on any page".into());
            }
            let pages = found.pages.iter().map(|p| p - 1).collect::<Vec<_>>();
            let what = match self.around {
                Some(text) => format!("{:?} is in {} body item(s)", text, found.body_indexes.len()),
                None => format!("body index {}", found.body_indexes[0]),
            };
            let record = json!({
                "mode": if self.around.is_some() { "around" } else { "body-index" },
                "body_indexes": found.body_indexes, "pages": found.pages,
            });
            let notes = vec![format!("{what}, on page(s) {}", page_list(&pages))];
            (pages, record, notes)
        };
        let mut pages = all.clone();
        if !self.contact_sheet && pages.len() > cap {
            pages.truncate(cap);
            notes.push(format!(
                "Drawing the first {cap} of {} pages (--max-pages raises it)",
                all.len()
            ));
            record["capped_to"] = json!(cap);
        }
        Ok(Some(ViewPages {
            pages,
            record,
            notes,
        }))
    }
}

/// Zero-based pages as the one-based list a person reads: `3, 7, 8`.
fn page_list(pages: &[usize]) -> String {
    pages
        .iter()
        .map(|page| (page + 1).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Clone, Copy)]
pub enum RevisionAction {
    Accept,
    Reject,
}

pub struct RevisionSelector<'a> {
    pub id: Option<i64>,
    pub author: Option<&'a str>,
    pub start_date: Option<&'a str>,
    pub end_date: Option<&'a str>,
}

/// Inspect a DOCX file and print structure information.
pub fn inspect(file: &Path, json: bool) -> Result<()> {
    let doc = open_document(file)?;

    let paragraph_count = doc.paragraph_count();
    let table_count = doc.table_count();
    let content_count = doc.content_count();

    let title = doc.title().map(|s| s.to_string());
    let author = doc.author().map(|s| s.to_string());
    let subject = doc.subject().map(|s| s.to_string());
    let keywords = doc.keywords().map(|s| s.to_string());

    // Collect style IDs used in paragraphs
    let mut style_ids: Vec<String> = Vec::new();
    for para in doc.paragraphs() {
        if let Some(style) = para.style_id() {
            let s = style.to_string();
            if !style_ids.contains(&s) {
                style_ids.push(s);
            }
        }
    }

    let mut stdout = io::stdout().lock();
    if json {
        let obj = inspect_json(file, &doc, style_ids)?;
        writeln!(stdout, "{}", serde_json::to_string_pretty(&obj)?)?;
    } else {
        writeln!(stdout, "File: {}", file.display())?;
        writeln!(stdout, "Paragraphs: {paragraph_count}")?;
        writeln!(stdout, "Tables: {table_count}")?;
        writeln!(stdout, "Content elements: {content_count}")?;
        writeln!(stdout, "Words (accepted main body): {}", doc.word_count())?;
        writeln!(
            stdout,
            "Characters (including spaces): {}",
            doc.character_count(true)
        )?;
        writeln!(
            stdout,
            "Pages (deterministic layout): {}",
            doc.layout_deterministic()?.layout.pages.len()
        )?;
        writeln!(stdout, "Pictures: {}", doc.pictures()?.len())?;
        writeln!(stdout)?;
        writeln!(stdout, "Metadata:")?;
        if let Some(t) = &title {
            writeln!(stdout, "  Title: {t}")?;
        }
        if let Some(a) = &author {
            writeln!(stdout, "  Author: {a}")?;
        }
        if let Some(s) = &subject {
            writeln!(stdout, "  Subject: {s}")?;
        }
        if let Some(k) = &keywords {
            writeln!(stdout, "  Keywords: {k}")?;
        }
        if title.is_none() && author.is_none() && subject.is_none() && keywords.is_none() {
            writeln!(stdout, "  (none)")?;
        }
        writeln!(stdout)?;
        writeln!(stdout, "Styles used:")?;
        if style_ids.is_empty() {
            writeln!(stdout, "  (none)")?;
        } else {
            for sid in &style_ids {
                writeln!(stdout, "  - {sid}")?;
            }
        }
    }

    Ok(())
}

fn inspect_json(file: &Path, doc: &Document, style_ids: Vec<String>) -> Result<Value> {
    let layout = doc.layout_deterministic()?;
    let pictures = doc.pictures()?;
    Ok(json_envelope(json!({
        "file": file.display().to_string(),
        "paragraphs": doc.paragraph_count(),
        "tables": doc.table_count(),
        "content_elements": doc.content_count(),
        "metadata": {
            "title": doc.title(),
            "author": doc.author(),
            "subject": doc.subject(),
            "keywords": doc.keywords(),
        },
        "styles_used": style_ids,
        "word_count":doc.word_count(),"character_count":doc.character_count(true),"page_count":layout.layout.pages.len(),
        "count_scope":"accepted-main-body","character_include_spaces":true,"page_count_source":"deterministic-layout",
        "diagnostics":layout.layout.diagnostics.iter().map(|d|d.message.clone()).collect::<Vec<_>>(),
        "pictures":pictures.iter().map(|p|picture_json(p,None)).collect::<Vec<_>>(),
    }))?)
}

/// The part of the body `text` reads, from its flags.
#[derive(Debug, Default)]
pub struct TextParts {
    pub range: Option<String>,
    pub section: Option<String>,
    pub grep: Option<String>,
    pub ignore_case: bool,
    pub context: usize,
    pub numbered: bool,
    pub outline: bool,
}

impl TextParts {
    fn selects(&self) -> bool {
        self.range.is_some() || self.section.is_some() || self.grep.is_some()
    }

    fn select(&self) -> Result<oxoffice_docx::TextSelect<'_>> {
        Ok(oxoffice_docx::TextSelect {
            range: self.range.as_deref().map(parse_body_range).transpose()?,
            section: self.section.as_deref(),
            grep: self.grep.as_deref(),
            ignore_case: self.ignore_case,
            context: self.context,
        })
    }
}

/// `A-B`, `A`, `A-` or `-B` as first and last body index.
fn parse_body_range(text: &str) -> Result<(usize, usize)> {
    let bad = || format!("--range {text:?} is not A-B, A, A- or -B with body indexes");
    let number = |part: &str| part.trim().parse::<usize>().map_err(|_| bad());
    Ok(match text.split_once('-') {
        None => {
            let index = number(text)?;
            (index, index)
        }
        Some((from, "")) => (number(from)?, usize::MAX),
        Some(("", to)) => (0, number(to)?),
        Some((from, to)) => (number(from)?, number(to)?),
    })
}

/// The `[104 Heading1] ` prefix of a line of a body index.
fn line_prefix(line: &oxoffice_docx::BodyLine) -> String {
    match (&line.style, line.kind) {
        (Some(style), _) => format!("[{} {style}] ", line.body_index),
        (None, oxoffice_docx::BodyLineKind::Paragraph) => format!("[{}] ", line.body_index),
        (None, kind) => format!("[{} {}] ", line.body_index, kind.name()),
    }
}

fn outline_json(entries: &[oxoffice_docx::OutlineEntry]) -> Vec<Value> {
    entries
        .iter()
        .map(|entry| {
            json!({
                "body_index": entry.body_index,
                "level": entry.level,
                "style": entry.style,
                "text": entry.text,
                "page": entry.page,
                "displayed_page": entry.displayed_page,
            })
        })
        .collect()
}

fn text_outline(doc: &Document, json_output: bool, parts: &TextParts) -> Result<()> {
    let entries = doc.outline(&parts.select()?, true)?;
    if json_output {
        print_json(json!({
            "scope": "main",
            "revision_view": "accepted",
            "page_source": "deterministic-layout",
            "headings": outline_json(&entries),
        }))?;
    } else {
        let mut stdout = io::stdout().lock();
        for entry in &entries {
            let indent = "  ".repeat(entry.level.saturating_sub(1) as usize);
            let style = entry.style.as_deref().unwrap_or("-");
            let page = entry.page.map_or(String::new(), |page| format!(" p{page}"));
            writeln!(
                stdout,
                "{indent}[{} L{} {style}{page}] {}",
                entry.body_index, entry.level, entry.text
            )?;
        }
    }
    Ok(())
}

/// Print the lines of a selection, the stretches apart by `--` as grep does.
fn print_selected_lines(selection: &oxoffice_docx::TextSelection, numbered: bool) -> Result<()> {
    let mut stdout = io::stdout().lock();
    for (index, (from, to)) in selection.groups.iter().enumerate() {
        if index > 0 {
            writeln!(stdout, "--")?;
        }
        for line in selection
            .lines
            .iter()
            .filter(|line| (*from..=*to).contains(&line.body_index))
        {
            let prefix = if numbered {
                line_prefix(line)
            } else {
                String::new()
            };
            for physical in line.text.split('\n') {
                writeln!(stdout, "{prefix}{physical}")?;
            }
        }
    }
    Ok(())
}

/// Extract plain text from a DOCX file.
///
/// Body paragraphs and table cell text are both emitted, in document order —
/// printing only `paragraphs()` would silently drop everything inside tables.
/// Every other story follows the body: text boxes, headers, footers,
/// footnotes, endnotes, and comments.
///
/// With a range, a section or a search (`parts`), only those body indexes are
/// read and the other stories are left out; `--outline` lists the headings.
pub fn text(file: &Path, json_output: bool, parts: &TextParts) -> Result<()> {
    let doc = open_document(file)?;
    if parts.outline {
        return text_outline(&doc, json_output, parts);
    }
    let selection = if parts.selects() {
        let selection = doc.select_text(&parts.select()?)?;
        if selection.lines.is_empty() {
            eprintln!(
                "Warning: {}",
                if selection.region.is_none() {
                    "the range and the section share no body index"
                } else {
                    "no body index matches"
                }
            );
        }
        Some(selection)
    } else {
        None
    };
    if json_output {
        let document = parsed_main_document(file)?;
        let mut paragraphs = Vec::new();
        let mut joining = Vec::new();
        for (body_index, content) in document.body.content.iter().enumerate() {
            match content {
                BodyContent::Paragraph(paragraph) => {
                    joining.push(paragraph.as_ref());
                    if !document.body.accepted_paragraph_joins_next(body_index) {
                        paragraphs.push(joined_paragraph_json(body_index, &[], &joining));
                        joining.clear();
                    }
                }
                BodyContent::Table(table) => {
                    collect_table_paragraphs(body_index, &[], table, &mut paragraphs);
                }
                BodyContent::ContentControl(control) => {
                    collect_control_paragraphs(body_index, &[], control, true, &mut paragraphs);
                }
                BodyContent::RawXml(_) => {}
            }
        }
        if let Some(selection) = &selection {
            // The paragraphs of the selected lines, by the index they carry.
            paragraphs.retain(|paragraph| {
                let index = paragraph["body_index"].as_u64().unwrap_or(0) as usize;
                selection.lines.iter().any(|line| line.body_index == index)
            });
            return print_json(json!({
                "scope": "main",
                "revision_view": "accepted",
                "selection": {
                    "range": selection.region,
                    "section": selection.section.as_ref().map(|entry| json!({
                        "body_index": entry.body_index,
                        "level": entry.level,
                        "text": entry.text,
                    })),
                    "matches": parts.grep.as_ref().map(|_| &selection.matches),
                    "shown": selection.groups,
                },
                "paragraphs": paragraphs,
                "stories": [],
            }));
        }
        let (stories, left_out) = readable_stories(&doc);
        // Without the other stories the record covers the main story only; a
        // story part that does not read is named, the others are kept.
        let scope = match (&stories, left_out.is_empty()) {
            (None, _) => "main",
            (Some(_), false) => "partial",
            (Some(_), true) => "all-supported-stories",
        };
        // The direct style of each paragraph of the other stories. Styles
        // that cannot be read leave the text as it is, with a warning.
        let styles = match stories.as_ref().map(|_| doc.story_paragraphs_leaving_out()) {
            Some(Ok((paragraphs, _))) => paragraphs
                .into_iter()
                .map(|paragraph| (paragraph.location, paragraph.style))
                .collect::<HashMap<_, _>>(),
            Some(Err(error)) => {
                eprintln!("Warning: styles of the other stories left out: {error}");
                HashMap::new()
            }
            None => HashMap::new(),
        };
        // One entry per story, its items in story order, although the stories
        // come in reading order, where a table or a text box splits a story.
        let mut grouped: Vec<StoryText> = Vec::new();
        for story in stories.unwrap_or_default() {
            match grouped.iter_mut().find(|known| known.story == story.story) {
                Some(known) => known.items.extend(story.items),
                None => grouped.push(story),
            }
        }
        let stories = grouped
            .iter()
            .map(|story| {
                let items = story
                    .items
                    .iter()
                    .map(|(index_path, kind, text)| {
                        let location = ContentLocation::new(
                            story.story.clone(),
                            StoryItemKind::Paragraph,
                            index_path.clone(),
                        );
                        let style = styles.get(&location).cloned().flatten();
                        json!({ "index_path": index_path, "kind": kind, "style": style, "text": text })
                    })
                    .collect::<Vec<_>>();
                json!({
                    "kind": story_kind_name(story.story.kind()),
                    "part_name": story.story.part_name(),
                    "owner_index": story.story.owner_index(),
                    "items": items,
                })
            })
            .collect::<Vec<_>>();
        print_json(json!({
            "scope": scope,
            "left_out": left_out,
            "revision_view": "accepted",
            "paragraphs": paragraphs,
            "stories": stories,
        }))?;
    } else if let Some(selection) = &selection {
        print_selected_lines(selection, parts.numbered)?;
    } else {
        let report = doc.text_report();
        for diagnostic in &report.diagnostics {
            eprintln!("Warning: {}", diagnostic.message);
        }
        if parts.numbered {
            // The body with its prefixes, then the other stories as they are.
            let all = doc.select_text(&oxoffice_docx::TextSelect::default())?;
            print_selected_lines(&all, true)?;
            let body = doc.text();
            let others = report.text.strip_prefix(body.as_str()).unwrap_or_default();
            write!(io::stdout().lock(), "{others}")?;
        } else {
            write!(io::stdout().lock(), "{}", report.text)?;
        }
    }
    Ok(())
}

/// Count a literal text in every story of a DOCX file, by story kind.
pub fn count(file: &Path, text: &str, json_output: bool) -> Result<()> {
    let doc = open_document(file)?;
    let counts = doc.count_text(text)?;
    let total = counts.iter().map(|(_, count)| count).sum::<usize>();
    // What replacement searches: every story but the comments.
    let outside_comments = counts
        .iter()
        .filter(|(kind, _)| *kind != StoryKind::Comment)
        .map(|(_, count)| count)
        .sum::<usize>();
    if json_output {
        let by_kind = counts
            .iter()
            .map(|(kind, count)| (story_kind_name(*kind).to_owned(), json!(count)))
            .collect::<serde_json::Map<_, _>>();
        print_json(json!({
            "text": text,
            "revision_view": "accepted",
            "counts": by_kind,
            "total": total,
            "outside_comments": outside_comments,
        }))?;
    } else {
        let mut stdout = io::stdout().lock();
        for (kind, count) in &counts {
            writeln!(stdout, "{}: {count}", story_kind_name(*kind))?;
        }
        writeln!(stdout, "total: {total}")?;
        writeln!(stdout, "outside comments: {outside_comments}")?;
    }
    Ok(())
}

/// One story that the body view leaves out, with the index path, kind, and
/// accepted-view text of each of its direct paragraphs and block content
/// controls.
struct StoryText {
    story: StoryId,
    items: Vec<(Vec<usize>, &'static str, String)>,
}

/// Read the other stories for a text view that already has its body.
///
/// A story part that cannot be read, such as a truncated header or a header
/// relationship to a missing part, costs neither the body nor the other
/// stories: it is left out, with a warning on stderr naming it, and the
/// reason is returned beside the stories. When the other stories cannot be
/// read at all, none is listed and the one reason is returned. `validate`
/// reports the same part as an error.
fn readable_stories(doc: &Document) -> (Option<Vec<StoryText>>, Vec<String>) {
    match doc.other_story_texts_leaving_out() {
        Ok((stories, left_out)) => {
            for reason in &left_out {
                eprintln!("Warning: story left out: {reason}");
            }
            let stories = stories
                .into_iter()
                .map(|story| StoryText {
                    story: story.story,
                    items: story
                        .items
                        .into_iter()
                        .map(|item| {
                            let kind = match item.kind {
                                StoryItemKind::ContentControl => "content_control",
                                _ => "paragraph",
                            };
                            (item.index_path, kind, item.text)
                        })
                        .collect(),
                })
                .collect();
            (Some(stories), left_out)
        }
        Err(reason) => {
            eprintln!("Warning: other stories left out: {reason}");
            (None, vec![format!("other stories: {reason}")])
        }
    }
}

/// Group the texts of the stories by package part, each part labelled with
/// the kind of its first story, such as a header part holding table cells.
/// A part without any text, such as an empty header variant, is left out.
fn story_parts(stories: &[StoryText]) -> Vec<(StoryKind, &str, Vec<&str>)> {
    let mut parts: Vec<(StoryKind, &str, Vec<&str>)> = Vec::new();
    for story in stories {
        let part_name = story.story.part_name();
        if parts.last().is_none_or(|(_, last, _)| *last != part_name) {
            parts.push((story.story.kind(), part_name, Vec::new()));
        }
        if let Some((_, _, texts)) = parts.last_mut() {
            texts.extend(story.items.iter().map(|(_, _, text)| text.as_str()));
        }
    }
    parts.retain(|(_, _, texts)| texts.iter().any(|text| !text.trim().is_empty()));
    parts
}

/// Name a story kind as Python `Story.kind` does.
fn story_kind_name(kind: StoryKind) -> &'static str {
    match kind {
        StoryKind::Body => "body",
        StoryKind::TableCell => "table_cell",
        StoryKind::Header => "header",
        StoryKind::Footer => "footer",
        StoryKind::Footnote => "footnote",
        StoryKind::Endnote => "endnote",
        StoryKind::Comment => "comment",
        StoryKind::TextBox => "text_box",
        _ => "unknown",
    }
}

/// The story parts a converted document carries after its body. Comments are
/// review annotations rather than document content, so they are left out.
fn converted_story_parts(stories: &[StoryText]) -> Vec<(StoryKind, &str, Vec<&str>)> {
    story_parts(stories)
        .into_iter()
        .filter(|(kind, _, _)| *kind != StoryKind::Comment)
        .collect()
}

/// Append the stories after the Markdown body, each part under a bold label.
fn push_markdown_stories(markdown: &mut String, stories: &[StoryText]) {
    let parts = converted_story_parts(stories);
    if parts.is_empty() {
        return;
    }
    if !markdown.is_empty() {
        if !markdown.ends_with("\n\n") {
            markdown.push_str(if markdown.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            });
        }
        markdown.push_str("---\n\n");
    }
    for (kind, part_name, texts) in parts {
        markdown.push_str(&format!("**{}** ({part_name})\n\n", story_kind_name(kind)));
        for text in texts.iter().map(|text| text.trim()) {
            if !text.is_empty() {
                markdown.push_str(text);
                markdown.push_str("\n\n");
            }
        }
    }
}

/// Insert the stories before the end of the HTML body, one section per part.
fn push_html_stories(html: &mut String, stories: &[StoryText]) {
    let parts = converted_story_parts(stories);
    if parts.is_empty() {
        return;
    }
    let mut sections = String::from("<hr>\n");
    for (kind, part_name, texts) in parts {
        sections.push_str(&format!(
            "<section>\n<p><strong>{}</strong> ({})</p>\n",
            story_kind_name(kind),
            escape(part_name)
        ));
        for text in texts.iter().map(|text| text.trim()) {
            if !text.is_empty() {
                sections.push_str(&format!("<p>{}</p>\n", escape(text)));
            }
        }
        sections.push_str("</section>\n");
    }
    match html.rfind("</body>") {
        Some(end) => html.insert_str(end, &sections),
        None => html.push_str(&sections),
    }
}

/// Emit deterministic point-space extents for every direct body item, or
/// for the blocks `selection` names.
pub(crate) fn layout(
    file: &Path,
    json_output: bool,
    font_dir: Option<&Path>,
    font_switches: FontSwitches,
    selection: &crate::layout_items::LayoutSelection,
) -> Result<()> {
    let doc = open_document(file)?;
    let fonts = font_dir
        .map(oxoffice_layout::FontFile::from_dir)
        .transpose()?
        .unwrap_or_default();
    let refs = fonts
        .iter()
        .map(|font| (font.family.as_str(), font.data.as_slice()))
        .collect::<Vec<_>>();
    let layout = render_layout(
        &doc,
        &refs,
        font_switches.apply(oxoffice_docx::RenderOptions::default()),
    )?;
    if !selection.is_empty() {
        return selected_layout(file, &layout, json_output, selection);
    }
    let body_items = doc
        .body_items()
        .enumerate()
        .map(|(body_index, item)| {
            let kind = match item {
                BodyItemRef::Paragraph(_) => "paragraph",
                BodyItemRef::Table(_) => "table",
                BodyItemRef::ContentControl(_) => "content-control",
                BodyItemRef::UnsupportedXml(_) => "unsupported-xml",
            };
            let fragments = layout
                .body_layout_fragments(body_index)
                .unwrap_or_default()
                .iter()
                .map(|fragment| {
                    json!({
                        "physical_page": fragment.physical_page,
                        "displayed_page": fragment.displayed_page,
                        "x": fragment.x,
                        "y": fragment.y,
                        "width": fragment.width,
                        "height": fragment.height,
                    })
                })
                .collect::<Vec<_>>();
            json!({
                "body_index": body_index,
                "kind": kind,
                "fragments": fragments,
            })
        })
        .collect::<Vec<_>>();

    if json_output {
        print_json(json!({
            "scope": "main",
            "revision_view": "accepted",
            "units": "points",
            "page_count": layout.layout.pages.len(),
            "body_items": body_items,
        }))?;
    } else {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "Pages: {}", layout.layout.pages.len())?;
        for item in body_items {
            writeln!(
                stdout,
                "Body item {} ({}): {} fragment(s)",
                item["body_index"],
                item["kind"].as_str().unwrap_or("unknown"),
                item["fragments"].as_array().map_or(0, Vec::len)
            )?;
        }
    }
    Ok(())
}

fn fragment_json(fragment: &oxoffice_docx::WordBodyLayoutFragment) -> Value {
    json!({
        "physical_page": fragment.physical_page,
        "displayed_page": fragment.displayed_page,
        "x": fragment.x,
        "y": fragment.y,
        "width": fragment.width,
        "height": fragment.height,
    })
}

/// `docx layout` for the blocks `selection` names: each with its path, text
/// and pages.
fn selected_layout(
    file: &Path,
    layout: &oxoffice_docx::WordLayoutResult,
    json_output: bool,
    selection: &crate::layout_items::LayoutSelection,
) -> Result<()> {
    let document = parsed_main_document(file)?;
    let items = crate::layout_items::select(&document.body, selection)?;
    let placed = items
        .iter()
        .map(|item| {
            let fragments = layout
                .item_layout_fragments(&document.body, &item.layout_path())
                .unwrap_or_default();
            (item, fragments)
        })
        .collect::<Vec<_>>();
    if json_output {
        let body_items = placed
            .iter()
            .map(|(item, fragments)| {
                json!({
                    "body_index": item.body_index,
                    "path": item.segments,
                    "kind": item.kind,
                    "text": item.text,
                    "fragments": fragments.iter().map(fragment_json).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>();
        return print_json(json!({
            "scope": "main",
            "revision_view": "accepted",
            "units": "points",
            "page_count": layout.layout.pages.len(),
            "body_items": body_items,
        }));
    }
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "Pages: {}", layout.layout.pages.len())?;
    if placed.is_empty() {
        writeln!(stdout, "No paragraph or table matches")?;
    }
    for (item, fragments) in placed {
        let path = item
            .segments
            .iter()
            .map(|segment| {
                format!(
                    " > {} {}",
                    segment["kind"].as_str().unwrap_or_default(),
                    segment["index"]
                )
            })
            .collect::<String>();
        let pages = |page: fn(&oxoffice_docx::WordBodyLayoutFragment) -> usize| {
            fragments
                .iter()
                .map(|fragment| page(fragment).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let shown = item.text.as_deref().map_or_else(String::new, |text| {
            let text = match text.char_indices().nth(80) {
                Some((end, _)) => format!("{}...", &text[..end]),
                None => text.to_owned(),
            };
            format!(": {}", text.replace(['\n', '\t'], " "))
        });
        writeln!(
            stdout,
            "Body item {}{path} ({}): page {} (displayed {}){shown}",
            item.body_index,
            item.kind,
            pages(|fragment| fragment.physical_page),
            pages(|fragment| fragment.displayed_page),
        )?;
    }
    Ok(())
}

fn parsed_main_document(file: &Path) -> Result<CT_Document> {
    let package = open_package(file)?;
    let part = package
        .main_document_part()
        .ok_or("package declares no main document relationship")?;
    let bytes = package
        .get_part(&part)
        .ok_or_else(|| format!("main document part {part} is missing"))?;
    Ok(CT_Document::from_xml(bytes)?)
}

fn path_segment(kind: &str, index: usize) -> Value {
    json!({ "kind": kind, "index": index })
}

fn paragraph_json(body_index: usize, path: &[Value], paragraph: &CT_P) -> Value {
    let runs = paragraph
        .accepted_bookmark_runs()
        .into_iter()
        .enumerate()
        .map(|(index, run)| {
            json!({
                "index": index,
                "text": run.accepted_text(),
                "formatting": run_formatting_json(run),
            })
        })
        .collect::<Vec<_>>();
    let style = paragraph
        .properties
        .as_ref()
        .and_then(|properties| properties.style_id.as_deref());
    let numbering = paragraph.properties.as_ref().and_then(|properties| {
        properties.num_id.map(|num_id| {
            json!({
                "num_id": num_id,
                "level": properties.num_ilvl.unwrap_or(0),
            })
        })
    });
    json!({
        "body_index": body_index,
        "path": path,
        "style": style,
        "numbering": numbering,
        "text": paragraph.accepted_text(),
        "runs": runs,
    })
}

fn joined_paragraph_json(body_index: usize, path: &[Value], paragraphs: &[&CT_P]) -> Value {
    let mut result = paragraph_json(body_index, path, paragraphs[paragraphs.len() - 1]);
    if paragraphs.len() == 1 {
        return result;
    }
    let mut text = String::new();
    let mut runs = Vec::new();
    for paragraph in paragraphs {
        let projected = paragraph_json(body_index, path, paragraph);
        text.push_str(projected["text"].as_str().unwrap_or_default());
        if let Some(projected_runs) = projected["runs"].as_array() {
            runs.extend(projected_runs.iter().cloned());
        }
    }
    for (index, run) in runs.iter_mut().enumerate() {
        run["index"] = json!(index);
    }
    result["text"] = json!(text);
    result["runs"] = json!(runs);
    result
}

fn run_formatting_json(run: &CT_R) -> Value {
    let Some(properties) = run.properties.as_ref() else {
        return Value::Null;
    };
    json!({
        "bold": properties.bold,
        "italic": properties.italic,
        "strike": properties.strike,
        "underline": properties.underline.map(|value| value.to_str()),
        "font": properties.font_ascii,
        "size_points": properties.sz.map(|value| value.to_pt()),
        "color": properties.color,
        "highlight": properties.highlight.map(|value| value.to_str()),
        "language": properties.language,
        "style": properties.style_id,
    })
}

fn collect_table_paragraphs(
    body_index: usize,
    path: &[Value],
    table: &CT_Tbl,
    output: &mut Vec<Value>,
) {
    // Row controls and direct rows retain their model paths and source order.
    for boundary in 0..=table.rows.len() {
        for (control_index, (at, _, control)) in table.content_controls.iter().enumerate() {
            if *at == boundary {
                let mut control_path = path.to_vec();
                control_path.push(path_segment("content-control", control_index));
                collect_control_paragraphs(body_index, &control_path, control, false, output);
            }
        }
        if let Some(row) = table.rows.get(boundary)
            && !row.accepted_view_removes()
        {
            let mut row_path = path.to_vec();
            row_path.push(path_segment("row", boundary));
            collect_row_paragraphs(body_index, &row_path, row, output);
        }
    }
}

fn collect_row_paragraphs(
    body_index: usize,
    path: &[Value],
    row: &CT_Row,
    output: &mut Vec<Value>,
) {
    for boundary in 0..=row.cells.len() {
        for (control_index, (at, _, control)) in row.content_controls.iter().enumerate() {
            if *at == boundary {
                let mut control_path = path.to_vec();
                control_path.push(path_segment("content-control", control_index));
                collect_control_paragraphs(body_index, &control_path, control, false, output);
            }
        }
        if let Some(cell) = row.cells.get(boundary) {
            let mut cell_path = path.to_vec();
            cell_path.push(path_segment("cell", boundary));
            collect_cell_paragraphs(body_index, &cell_path, cell, output);
        }
    }
}

fn collect_cell_paragraphs(
    body_index: usize,
    path: &[Value],
    cell: &CT_Tc,
    output: &mut Vec<Value>,
) {
    for (content_index, content) in cell.content.iter().enumerate() {
        let mut content_path = path.to_vec();
        match content {
            CellContent::Paragraph(paragraph) => {
                content_path.push(path_segment("paragraph", content_index));
                output.push(paragraph_json(body_index, &content_path, paragraph));
            }
            CellContent::Table(table) => {
                content_path.push(path_segment("table", content_index));
                collect_table_paragraphs(body_index, &content_path, table, output);
            }
            CellContent::ContentControl(control) => {
                content_path.push(path_segment("content-control", content_index));
                collect_control_paragraphs(body_index, &content_path, control, false, output);
            }
        }
    }
}

fn collect_control_paragraphs(
    body_index: usize,
    path: &[Value],
    control: &CT_Sdt,
    joins: bool,
    output: &mut Vec<Value>,
) {
    // Paragraphs of the control whose deleted mark joins them to the next
    // one, as for the body: one entry, at the place of the last of them.
    let mut joining: Vec<&CT_P> = Vec::new();
    for (content_index, content) in control.content.iter().enumerate() {
        let mut content_path = path.to_vec();
        match content {
            SdtContent::Paragraph(paragraph) => {
                content_path.push(path_segment("paragraph", content_index));
                joining.push(paragraph);
                if !(joins && control.accepted_paragraph_joins_next(content_index)) {
                    output.push(joined_paragraph_json(body_index, &content_path, &joining));
                    joining.clear();
                }
            }
            SdtContent::Table(table) => {
                content_path.push(path_segment("table", content_index));
                collect_table_paragraphs(body_index, &content_path, table, output);
            }
            SdtContent::Row(row) if row.accepted_view_removes() => {}
            SdtContent::Row(row) => {
                content_path.push(path_segment("row", content_index));
                collect_row_paragraphs(body_index, &content_path, row, output);
            }
            SdtContent::Cell(cell) => {
                content_path.push(path_segment("cell", content_index));
                collect_cell_paragraphs(body_index, &content_path, cell, output);
            }
            SdtContent::ContentControl(nested) => {
                content_path.push(path_segment("content-control", content_index));
                collect_control_paragraphs(body_index, &content_path, nested, joins, output);
            }
            SdtContent::Run(_) | SdtContent::RawXml(_) => {}
        }
    }
}

/// Import text into DOCX or retain the existing DOCX conversion routes.
#[allow(clippy::too_many_arguments)]
pub fn convert_input(
    file: &Path,
    to: Option<&str>,
    template: Option<&Path>,
    rendering_options: bool,
    output: Option<&Path>,
    force: bool,
    dpi: u32,
    font_dir: Option<&Path>,
    font_switches: FontSwitches,
    revision_view: RevisionView,
    revision_style: RevisionStyle,
    image: ImageOptions<'_>,
    fillable_forms: bool,
    comments: oxoffice_docx::CommentsDisplay,
    json_output: bool,
) -> Result<()> {
    let extension = file
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "html" | "htm" | "md" | "markdown") {
        if template.is_some() {
            return Err("--template requires HTML or Markdown input".into());
        }
        return convert(
            file,
            to.ok_or("--to is required for DOCX input")?,
            output,
            force,
            dpi,
            font_dir,
            font_switches,
            revision_view,
            revision_style,
            image,
            fillable_forms,
            comments,
            json_output,
        );
    }
    if to.unwrap_or("docx") != "docx" {
        return Err("HTML and Markdown input supports only --to docx".into());
    }
    if rendering_options
        || font_dir.is_some()
        || font_switches.any()
        || revision_view != RevisionView::Accepted
        || image.pages.is_some()
        || image.transparent
        || dpi != 150
        || image.quality != 90
    {
        return Err("rendering options do not apply to HTML or Markdown input".into());
    }
    let destination = output.map_or_else(|| default_output_path(file, "docx"), Path::to_path_buf);
    ensure_output_paths_allowed(std::slice::from_ref(&destination), file, force)?;
    let loaded = template.map(open_document).transpose()?;
    if let Some(path) = template {
        ensure_output_paths_allowed(std::slice::from_ref(&destination), path, force)?;
    }
    let mut imported = if matches!(extension.as_str(), "md" | "markdown") {
        Document::open_markdown_with_local_images(file, loaded.as_ref())?
    } else {
        Document::open_html_with_local_images(file, loaded.as_ref())?
    };
    for diagnostic in &imported.diagnostics {
        eprintln!(
            "{}{}: {}",
            diagnostic.location,
            diagnostic
                .property
                .as_ref()
                .map(|p| format!(" ({p})"))
                .unwrap_or_default(),
            diagnostic.message
        );
    }
    let bytes = output_bytes(&mut imported.document, None)?;
    let written = written_json(&destination, None, bytes.len());
    stage_and_publish(&[(destination, bytes)], force)?;
    if json_output {
        print_json(converted_json(file, "docx", None, vec![written]))?;
    }
    Ok(())
}

/// One file `convert` or `render` wrote, for their `--json` records: its
/// path, the one-based pages it holds when it holds pages, and its size.
fn written_json(path: &Path, pages: Option<&[usize]>, bytes: usize) -> Value {
    let mut record = json!({"path": path.display().to_string(), "bytes": bytes});
    if let Some(pages) = pages {
        record["pages"] = json!(pages);
    }
    record
}

/// Puts the render's notes in a `--json` record, as `diagnostics`: the lines
/// printed on standard error.
fn with_notes(mut record: Value, notes: &[String]) -> Value {
    record["diagnostics"] = json!(notes);
    record
}

/// `--strict`: an error, after the output is written, when a note says the
/// render left content out. A font substitution is not one.
fn check_strict(strict: bool, notes: &[String]) -> Result<()> {
    Ok(oxoffice_cli_support::check_strict(
        strict,
        notes.iter().map(String::as_str),
    )?)
}

/// The `--json` record of `convert` and `render`: the input, the output
/// format, the resolution of a raster output, and the files written.
fn converted_json(file: &Path, format: &str, dpi: Option<f64>, outputs: Vec<Value>) -> Value {
    let mut record = json!({
        "file": file.display().to_string(),
        "format": format,
        "outputs": outputs,
    });
    if let Some(dpi) = dpi {
        record["dpi"] = json!(dpi);
    }
    record
}

/// Convert a DOCX file to another format.
#[allow(clippy::too_many_arguments)]
pub fn convert(
    file: &Path,
    to: &str,
    output: Option<&Path>,
    force: bool,
    dpi: u32,
    font_dir: Option<&Path>,
    font_switches: FontSwitches,
    revision_view: RevisionView,
    revision_style: RevisionStyle,
    image: ImageOptions<'_>,
    fillable_forms: bool,
    comments: oxoffice_docx::CommentsDisplay,
    json_output: bool,
) -> Result<()> {
    check_revision_style(revision_view, revision_style)?;
    if fillable_forms && to != "pdf" {
        return Err("--fillable-forms applies only to --to pdf".into());
    }
    let doc = open_document(file)?;
    let render_options = font_switches.apply(
        oxoffice_docx::RenderOptions::default()
            .with_revision_view(revision_view)
            .with_revision_style(revision_style)
            .with_fillable_forms(fillable_forms)
            .with_comments(comments),
    );

    let default_ext = match to {
        "pdf" => "pdf",
        "html" => "html",
        "md" | "markdown" => "md",
        "png" => "png",
        "jpg" | "jpeg" => "jpg",
        "tif" | "tiff" => "tiff",
        other => {
            return Err(format!(
                "Unknown format: {other}. Supported: pdf, html, md, png, jpeg, tiff"
            )
            .into());
        }
    };

    if revision_view == RevisionView::Tracked && matches!(default_ext, "html" | "md") {
        return Err("--revision-view tracked applies only to PDF and image output".into());
    }

    if comments != oxoffice_docx::CommentsDisplay::None && matches!(default_ext, "html" | "md") {
        return Err("--comments applies only to PDF and image output".into());
    }

    if font_dir.is_some() && matches!(default_ext, "html" | "md") {
        return Err("--font-dir applies only to PDF and image output".into());
    }
    let fonts = font_dir
        .map(oxoffice_layout::FontFile::from_dir)
        .transpose()?
        .unwrap_or_default();
    let font_refs = fonts
        .iter()
        .map(|font| (font.family.as_str(), font.data.as_slice()))
        .collect::<Vec<_>>();
    let output_path = match output {
        Some(p) => p.to_path_buf(),
        None => default_output_path(file, default_ext),
    };
    // Several PNG or JPEG pages are written under numbered names, so those
    // outputs are checked once the pages are selected.
    if !matches!(to, "png" | "jpg" | "jpeg") {
        ensure_output_paths_allowed(std::slice::from_ref(&output_path), file, force)?;
    }

    // The format the record names, one spelling for each.
    let format_name = match default_ext {
        "jpg" => "jpeg",
        other => other,
    };
    let mut written = Vec::new();
    // What the render said about itself: the lines on standard error, and the
    // `diagnostics` of the `--json` record.
    let mut notes: Vec<String> = Vec::new();
    let mut stdout = io::stdout().lock();
    match to {
        "pdf" => {
            let layout = render_layout(&doc, &font_refs, render_options)?;
            let bytes = oxoffice_pdf::render_to_pdf_checked(&layout.layout)?;
            let pages = (1..=layout.layout.pages.len()).collect::<Vec<_>>();
            written.push(written_json(&output_path, Some(&pages), bytes.len()));
            stage_and_publish(&[(output_path.clone(), bytes)], force)?;
            for diagnostic in &layout.layout.diagnostics {
                eprintln!("{}", diagnostic.message);
                notes.push(diagnostic.message.clone());
            }
        }
        "html" => {
            let (mut html, diagnostics) = doc.to_html_with_diagnostics();
            if let Some(stories) = readable_stories(&doc).0 {
                push_html_stories(&mut html, &stories);
            }
            written.push(written_json(&output_path, None, html.len()));
            stage_and_publish(&[(output_path.clone(), html.into_bytes())], force)?;
            for diagnostic in diagnostics {
                eprintln!("{diagnostic}");
                notes.push(diagnostic.to_string());
            }
        }
        "md" | "markdown" => {
            let (mut md, diagnostics) = doc.to_markdown_with_diagnostics();
            if let Some(stories) = readable_stories(&doc).0 {
                push_markdown_stories(&mut md, &stories);
            }
            written.push(written_json(&output_path, None, md.len()));
            stage_and_publish(&[(output_path.clone(), md.into_bytes())], force)?;
            for diagnostic in diagnostics {
                eprintln!("{diagnostic}");
                notes.push(diagnostic.to_string());
            }
        }
        "png" | "jpg" | "jpeg" | "tif" | "tiff" => {
            let (format, extension) = parse_image_format(to, image.quality, image.transparent)?;
            let layout = render_layout(&doc, &font_refs, render_options)?;
            let selected = selected_zero_based_pages(layout.layout.pages.len(), image.pages)?;
            match format {
                RasterFormat::Tiff => {
                    let output = oxoffice_pdf::render_pages(
                        &layout.layout,
                        &selected,
                        RasterOptions {
                            dpi: dpi as f64,
                            format,
                        },
                    )?;
                    let RasterOutput::MultiPageTiff(tiff) = output else {
                        return Err("TIFF render did not produce one stream".into());
                    };
                    let pages = selected.iter().map(|page| page + 1).collect::<Vec<_>>();
                    written.push(written_json(&output_path, Some(&pages), tiff.len()));
                    stage_and_publish(&[(output_path.clone(), tiff)], force)?;
                    if !json_output {
                        writeln!(stdout, "Written to {}", output_path.display())?;
                    }
                }
                RasterFormat::Png { .. } | RasterFormat::Jpeg { .. } => {
                    let output_paths =
                        convert_separate_output_paths(&output_path, extension, selected.len());
                    ensure_output_paths_allowed(&output_paths, file, force)?;
                    let mut staged = StagedOutputSet::with_replace_existing(force);
                    for (page_index, path) in selected.iter().zip(output_paths.iter()) {
                        let image = render_one_raster_page(
                            &layout.layout,
                            *page_index,
                            RasterOptions {
                                dpi: dpi as f64,
                                format,
                            },
                        )?;
                        staged.stage_bytes(path, &image)?;
                        written.push(written_json(path, Some(&[page_index + 1]), image.len()));
                    }
                    staged.publish()?;
                    if json_output {
                        // The record names every file.
                    } else if output_paths.len() == 1 {
                        writeln!(stdout, "Written to {}", output_path.display())?;
                    } else {
                        let stem = output_path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy();
                        let parent = output_path.parent().unwrap_or(Path::new("."));
                        writeln!(
                            stdout,
                            "Written {} pages to {}/{stem}_NNN.{extension}",
                            output_paths.len(),
                            parent.display()
                        )?;
                    }
                }
            }
            for diagnostic in
                layout
                    .layout
                    .diagnostics
                    .iter()
                    .chain(&oxoffice_pdf::raster_left_out_diagnostics(
                        &layout.layout,
                        &selected,
                    ))
            {
                eprintln!("{}", diagnostic.message);
                notes.push(diagnostic.message.clone());
            }
            if json_output {
                drop(stdout);
                print_json(with_notes(
                    converted_json(file, format_name, Some(f64::from(dpi)), written),
                    &notes,
                ))?;
            }
            return check_strict(image.strict, &notes);
        }
        _ => unreachable!(),
    }

    if json_output {
        drop(stdout);
        print_json(with_notes(
            converted_json(file, format_name, None, written),
            &notes,
        ))?;
        return check_strict(image.strict, &notes);
    }
    writeln!(stdout, "Written to {}", output_path.display())?;
    drop(stdout);
    check_strict(image.strict, &notes)?;
    Ok(())
}

/// Compare the paragraph text of every story of two DOCX files, and with
/// `form` the form of the paragraphs whose text did not change.
///
/// The body paragraphs keep their historical `[i]` locations, every other
/// paragraph is located by its story. `diff_status` is set before anything is
/// printed, so the verdict survives a reader that closes standard output.
pub fn diff(
    file_a: &Path,
    file_b: &Path,
    json_output: bool,
    form: bool,
    diff_status: &mut i32,
) -> Result<()> {
    let doc_a = open_document(file_a)?;
    let doc_b = open_document(file_b)?;
    let mut result = oxoffice_docx::diff(&doc_a, &doc_b, &oxoffice_docx::DiffOptions { form })?;
    // The library names the sides; the files are named here.
    for entry in &mut result.not_compared {
        *entry = entry
            .replace(
                &format!("the {}", oxoffice_docx::OLD_DOCUMENT),
                &file_a.display().to_string(),
            )
            .replace(
                &format!("the {}", oxoffice_docx::NEW_DOCUMENT),
                &file_b.display().to_string(),
            );
    }
    *diff_status = if !result.not_compared.is_empty() {
        2
    } else if result.summary.total() == 0 {
        0
    } else {
        1
    };

    if json_output {
        let mut record = result.to_json_value();
        record["file_a"] = json!(file_a.display().to_string());
        record["file_b"] = json!(file_b.display().to_string());
        print_json(record)?;
        return Ok(());
    }

    let summary = &result.summary;
    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "--- {} ({} paragraphs, {} tables)",
        file_a.display(),
        doc_a.paragraph_count(),
        doc_a.table_count()
    )?;
    writeln!(
        stdout,
        "+++ {} ({} paragraphs, {} tables)",
        file_b.display(),
        doc_b.paragraph_count(),
        doc_b.table_count()
    )?;
    writeln!(stdout)?;
    for change in &result.changes {
        if let Some(item) = &change.old {
            writeln!(stdout, "- [{}] {}", item.location, item.text)?;
        }
        if let Some(item) = &change.new {
            writeln!(stdout, "+ [{}] {}", item.location, item.text)?;
        }
    }
    if !result.changes.is_empty() {
        writeln!(stdout)?;
    }
    if !result.form.is_empty() {
        writeln!(stdout, "form:")?;
        for change in &result.form {
            writeln!(stdout, "{}", change.to_line())?;
        }
        writeln!(stdout)?;
    }
    for entry in &result.not_compared {
        writeln!(stdout, "(not compared: {entry})")?;
    }
    if summary.total() == 0 && result.not_compared.is_empty() {
        writeln!(
            stdout,
            "(no differences in paragraph text{})",
            if form { " or form" } else { "" }
        )?;
    } else if summary.total() != 0 {
        let form_count = summary
            .form
            .map(|count| format!(", {count} form change(s)"))
            .unwrap_or_default();
        writeln!(
            stdout,
            "{} paragraph(s) changed, {} added, {} removed{form_count}.",
            summary.changed, summary.added, summary.removed
        )?;
    }
    Ok(())
}

fn comment_position_json(
    document: &Document,
    position: &oxoffice_docx::StoryRunPosition,
    items: &mut HashMap<oxoffice_docx::ContentLocation, oxoffice_docx::StoryItemSnapshot>,
) -> Result<Value> {
    if !items.contains_key(&position.location) {
        items.insert(
            position.location.clone(),
            document.story_range_paragraph_snapshot(&position.location)?,
        );
    }
    let snapshot = &items[&position.location];
    let location = snapshot.location();
    Ok(json!({
        "story_kind": story_kind_name(location.story().kind()),
        "part_name": location.story().part_name(),
        "owner_index": location.story().owner_index(),
        "item_kind": "paragraph",
        "index_path": location.index_path(),
        "run_index": position.run_index,
        "direct_body_index": snapshot.direct_body_index(),
    }))
}

/// List Word comments in their package order.
pub fn comment_list(file: &Path, json_output: bool) -> Result<()> {
    let doc = open_document(file)?;
    let comments = doc.comments();
    let metadata = doc.comment_metadata();
    let mut anchors = if json_output {
        doc.comment_anchor_snapshot_results()?
    } else {
        Default::default()
    };
    let mut items = if json_output {
        doc.story_item_snapshots()?
            .into_iter()
            .map(|item| (item.location().clone(), item))
            .collect::<HashMap<_, _>>()
    } else {
        HashMap::new()
    };
    let records = comments
        .iter()
        .map(|comment| -> Result<Value> {
            let (anchor, anchor_text, anchor_issue) = if json_output {
                let snapshot = anchors
                    .remove(&comment.id())
                    .ok_or_else(|| io::Error::other("checked comment ownership record missing"))?;
                // A comment whose anchor cannot be read or placed keeps its
                // record. The reason is that comment's issue.
                match snapshot
                    .map_err(|error| error.to_string())
                    .and_then(|(range, text)| {
                        range
                            .map(|range| -> Result<Value> {
                                Ok(json!({
                                    "start": comment_position_json(&doc, &range.start, &mut items)?,
                                    "end": comment_position_json(&doc, &range.end, &mut items)?,
                                }))
                            })
                            .transpose()
                            .map(|anchor| (anchor, text))
                            .map_err(|error| error.to_string())
                    }) {
                    Ok((anchor, text)) => (anchor, text, None),
                    Err(issue) => (None, None, Some(issue)),
                }
            } else {
                (None, None, None)
            };
            let metadata = metadata.get(&comment.id()).cloned().unwrap_or_default();
            Ok(json!({
                "id": comment.id(), "author": comment.author(), "initials": comment.initials(),
                "date": comment.date(), "text": comment.text(), "parent_id": comment.parent_id(),
                "resolved": comment.resolved() == Some(true), "durable_id": metadata.durable_id,
                "date_utc": metadata.date_utc, "anchor_text": anchor_text, "anchor": anchor,
                "anchor_issue": anchor_issue,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut stdout = io::stdout().lock();
    if json_output {
        print_json(json!({
            "scope": "all_stories",
            "comments": records,
        }))?;
    } else if comments.is_empty() {
        writeln!(stdout, "(no comments)")?;
    } else {
        for comment in comments {
            writeln!(
                stdout,
                "{}\t{}\t{}\t{}",
                comment.id(),
                comment.author().unwrap_or(""),
                if comment.resolved() == Some(true) {
                    "resolved"
                } else {
                    "open"
                },
                comment.text().replace('\n', " ")
            )?;
        }
    }
    Ok(())
}

/// Where `comment add` anchors its comment.
pub enum CommentAnchor<'a> {
    /// A zero-based half-open body run range.
    Range(RunRange),
    /// The zero-based occurrence of a literal text in the main story, or in
    /// its table cells only.
    Text {
        text: &'a str,
        occurrence: usize,
        tables_only: bool,
    },
}

/// Add one Word comment and publish the complete mutated document atomically.
#[allow(clippy::too_many_arguments)]
pub fn comment_add(
    file: &Path,
    anchor: CommentAnchor<'_>,
    author: &str,
    initials: Option<&str>,
    text: &str,
    date: CommentDate<'_>,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    let mut doc = open_document(file)?;
    let id = match anchor {
        CommentAnchor::Range(range) => {
            doc.add_comment_with_date(range, author, initials, text, date)?
        }
        CommentAnchor::Text {
            text: anchor,
            occurrence,
            tables_only,
        } => doc.add_comment_on_text(
            anchor,
            author,
            text,
            TextCommentOptions {
                occurrence,
                tables_only,
                initials,
                date,
            },
        )?,
    };
    publish_document(&mut doc, output)?;
    mutation_record(
        json_output,
        "main",
        "add",
        json!({ "comment_id": id }),
        output,
    )
}

/// Move one existing thread and publish only the reopened complete package.
pub fn comment_move(
    file: &Path,
    id: i32,
    text: &str,
    occurrence: usize,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    let mut doc = open_document(file)?;
    doc.move_comment_to_text(id, text, occurrence)?;
    publish_document(&mut doc, output)?;
    mutation_record(
        json_output,
        "main",
        "move",
        json!({"comment_id": id}),
        output,
    )
}

/// Add one reply and publish the complete mutated document atomically.
#[allow(clippy::too_many_arguments)]
pub fn comment_reply(
    file: &Path,
    parent_id: i32,
    author: &str,
    initials: Option<&str>,
    text: &str,
    date: CommentDate<'_>,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    let mut doc = open_document(file)?;
    let id = doc.reply_to_with_initials(parent_id, author, initials, text, date)?;
    publish_document(&mut doc, output)?;
    mutation_record(
        json_output,
        "main",
        "reply",
        json!({ "comment_id": id, "parent_id": parent_id }),
        output,
    )
}

/// Resolve one comment thread and publish the complete document atomically.
pub fn comment_resolve(file: &Path, id: i32, output: &Path, json_output: bool) -> Result<()> {
    let mut doc = open_document(file)?;
    if !doc.resolve_comment(id, true)? {
        return Err(format!("comment id {id} does not exist").into());
    }
    publish_document(&mut doc, output)?;
    mutation_record(
        json_output,
        "main",
        "resolve",
        json!({ "comment_id": id }),
        output,
    )
}

/// Remove one comment thread and publish the complete document atomically.
pub fn comment_remove(file: &Path, id: i32, output: &Path, json_output: bool) -> Result<()> {
    let mut doc = open_document(file)?;
    if !doc.remove_comment(id)? {
        return Err(format!("comment id {id} does not exist").into());
    }
    publish_document(&mut doc, output)?;
    mutation_record(
        json_output,
        "main",
        "remove",
        json!({ "comment_id": id }),
        output,
    )
}

/// List modeled revisions from every supported story.
pub fn revision_list(file: &Path, json_output: bool) -> Result<()> {
    let doc = open_document(file)?;
    let revisions = doc.story_revisions()?;
    let records = revisions
        .iter()
        .map(|revision| {
            json!({
                "id": revision.id(),
                "author": revision.author(),
                "timestamp": revision.timestamp(),
                "kind": revision_kind_label(revision.kind()),
                "text": revision.text(),
                "story": story_json(revision.story()),
            })
        })
        .collect::<Vec<_>>();
    let mut stdout = io::stdout().lock();
    if json_output {
        print_json(json!({
            "scope": "all-supported-stories",
            "revisions": records,
        }))?;
    } else if revisions.is_empty() {
        writeln!(stdout, "(no revisions)")?;
    } else {
        for revision in revisions {
            writeln!(
                stdout,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                revision.id(),
                revision.author(),
                revision.timestamp().unwrap_or(""),
                revision_kind_label(revision.kind()),
                story_kind_label(revision.story().kind()),
                revision.story().part_name(),
                revision.story().owner_index()
            )?;
        }
    }
    Ok(())
}

/// Accept or reject a validated revision selection across every supported story.
pub fn resolve_revisions(
    file: &Path,
    action: RevisionAction,
    selector: RevisionSelector<'_>,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    validate_revision_selector(&selector)?;
    let mut doc = open_document(file)?;
    let count = match (
        action,
        selector.id,
        selector.author,
        selector.start_date,
        selector.end_date,
    ) {
        (RevisionAction::Accept, Some(id), None, None, None) => doc.accept_revision_id(id)?,
        (RevisionAction::Reject, Some(id), None, None, None) => doc.reject_revision_id(id)?,
        (RevisionAction::Accept, None, Some(author), None, None) => {
            doc.accept_revisions_by_author(author)?
        }
        (RevisionAction::Reject, None, Some(author), None, None) => {
            doc.reject_revisions_by_author(author)?
        }
        (RevisionAction::Accept, None, None, Some(start), Some(end)) => {
            doc.accept_revisions_in_date_range(start, end)?
        }
        (RevisionAction::Reject, None, None, Some(start), Some(end)) => {
            doc.reject_revisions_in_date_range(start, end)?
        }
        (RevisionAction::Accept, None, None, None, None) => doc.accept_all()?,
        (RevisionAction::Reject, None, None, None, None) => doc.reject_all()?,
        _ => return Err("revision selector is invalid".into()),
    };
    publish_document(&mut doc, output)?;
    let action_label = action.label();
    if json_output {
        print_json(json!({
            "scope": "all-supported-stories",
            "action": action_label,
            "selector": selector_json(&selector),
            "resolved": count,
            "output": output.display().to_string(),
        }))?;
    } else {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "{action_label}: {count} revision element(s)")?;
        writeln!(stdout, "Written to {}", output.display())?;
    }
    Ok(())
}

/// Granularity names, shared by argument parsing and the JSON record.
const COMPARISON_GRANULARITIES: [(&str, ComparisonGranularity); 3] = [
    ("run", ComparisonGranularity::Run),
    ("word", ComparisonGranularity::Word),
    ("character", ComparisonGranularity::Character),
];

/// Ignorable story names. They follow the Python `Story.kind` names, so
/// `body` selects the main story.
const COMPARISON_STORIES: [(&str, ComparisonStoryKind); 7] = [
    ("body", ComparisonStoryKind::Main),
    ("header", ComparisonStoryKind::Header),
    ("footer", ComparisonStoryKind::Footer),
    ("comment", ComparisonStoryKind::Comment),
    ("text_box", ComparisonStoryKind::TextBox),
    ("footnote", ComparisonStoryKind::Footnote),
    ("endnote", ComparisonStoryKind::Endnote),
];

/// Parse a `--granularity` value.
pub fn parse_comparison_granularity(
    name: &str,
) -> std::result::Result<ComparisonGranularity, String> {
    COMPARISON_GRANULARITIES
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, granularity)| *granularity)
        .ok_or_else(|| {
            format!("unknown comparison granularity {name:?}, expected run, word, or character")
        })
}

/// Parse `--comments`: `none` or `margin`.
pub fn parse_comments_display(
    name: &str,
) -> std::result::Result<oxoffice_docx::CommentsDisplay, String> {
    match name {
        "none" => Ok(oxoffice_docx::CommentsDisplay::None),
        "margin" => Ok(oxoffice_docx::CommentsDisplay::Margin),
        other => Err(format!(
            "unknown comments display {other:?}: use none or margin"
        )),
    }
}

pub fn parse_revision_view(name: &str) -> std::result::Result<RevisionView, String> {
    match name {
        "accepted" => Ok(RevisionView::Accepted),
        "tracked" => Ok(RevisionView::Tracked),
        _ => Err(format!(
            "unknown revision view {name:?}, expected accepted or tracked"
        )),
    }
}

pub fn parse_revision_style(name: &str) -> std::result::Result<RevisionStyle, String> {
    match name {
        "plain" => Ok(RevisionStyle::Plain),
        "legal" => Ok(RevisionStyle::Legal),
        _ => Err(format!(
            "unknown revision style {name:?}, expected plain or legal"
        )),
    }
}

/// Refuse a revision style other than plain outside the tracked view, which
/// alone marks revisions.
fn check_revision_style(view: RevisionView, style: RevisionStyle) -> Result<()> {
    if style != RevisionStyle::Plain && view != RevisionView::Tracked {
        return Err("--revision-style applies only with --revision-view tracked".into());
    }
    Ok(())
}

/// Parse one `--ignore-story` value.
pub fn parse_comparison_story(name: &str) -> std::result::Result<ComparisonStoryKind, String> {
    COMPARISON_STORIES
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, kind)| *kind)
        .ok_or_else(|| {
            format!(
                "unknown comparison story {name:?}, expected body, header, footer, comment, \
                 text_box, footnote, or endnote"
            )
        })
}

fn comparison_options_json(options: &ComparisonOptions) -> Value {
    let granularity = COMPARISON_GRANULARITIES
        .iter()
        .find(|(_, known)| *known == options.granularity)
        .map(|(name, _)| *name);
    let stories = options
        .ignored_stories
        .iter()
        .map(|kind| {
            COMPARISON_STORIES
                .iter()
                .find(|(_, known)| known == kind)
                .map(|(name, _)| *name)
        })
        .collect::<Vec<_>>();
    json!({
        "granularity": granularity,
        "ignore_formatting": options.ignore_formatting,
        "ignore_whitespace": options.ignore_whitespace,
        "ignore_fields": options.ignore_fields,
        "ignore_comments": options.ignore_comments,
        "accept_existing": options.accept_existing,
        "ignored_stories": stories,
    })
}

/// The items of `after` left once each key of `before` removes one item
/// with an equal key.
fn without_existing<T, K: Eq + std::hash::Hash>(
    before: Vec<K>,
    after: Vec<T>,
    key: impl Fn(&T) -> K,
) -> Vec<T> {
    let mut existing = HashMap::<K, usize>::new();
    for key in before {
        *existing.entry(key).or_default() += 1;
    }
    after
        .into_iter()
        .filter(|item| match existing.get_mut(&key(item)) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
        .collect()
}

/// Create a tracked-changes document from an original and edited input.
pub fn compare(
    original: &Path,
    edited: &Path,
    author: &str,
    timestamp: &str,
    options: &ComparisonOptions,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    let mut original_doc = open_document(original)?;
    let edited_doc = open_document(edited)?;
    // The counts name the revisions this comparison created. The original
    // may already hold revisions, which the result keeps as they are.
    let main_keys = |document: &Document| {
        document
            .revisions()
            .iter()
            .map(|revision| {
                (
                    revision.id(),
                    revision.author().to_owned(),
                    revision.timestamp().map(str::to_owned),
                )
            })
            .collect::<Vec<_>>()
    };
    let story_key = |revision: &StoryRevision| {
        (
            revision.story().kind(),
            revision.story().part_name().to_owned(),
            revision.story().owner_index(),
            revision.id(),
            revision.author().to_owned(),
            revision.timestamp().map(str::to_owned),
        )
    };
    let existing_main = main_keys(&original_doc);
    let existing_stories = original_doc
        .story_revisions()?
        .iter()
        .map(story_key)
        .collect::<Vec<_>>();
    let diagnostics = original_doc.compare_with_options(&edited_doc, author, timestamp, options)?;
    let main_story_revisions =
        without_existing(existing_main, main_keys(&original_doc), Clone::clone).len();
    let revisions = without_existing(existing_stories, original_doc.story_revisions()?, story_key);
    let mut stories = Vec::<(&StoryId, usize)>::new();
    for revision in &revisions {
        match stories
            .iter_mut()
            .find(|(story, _)| *story == revision.story())
        {
            Some((_, count)) => *count += 1,
            None => stories.push((revision.story(), 1)),
        }
    }
    let records = diagnostics
        .iter()
        .map(|diagnostic| {
            json!({
                "location": diagnostic.location,
                "message": diagnostic.message,
            })
        })
        .collect::<Vec<_>>();
    publish_document(&mut original_doc, output)?;
    if json_output {
        let story_records = stories
            .iter()
            .map(|(story, count)| {
                let mut record = story_json(story);
                record["revisions"] = json!(count);
                record
            })
            .collect::<Vec<_>>();
        print_json(json!({
            "scope": "all-supported-stories",
            "options": comparison_options_json(options),
            "revisions": revisions.len(),
            "stories": story_records,
            "main_story_revisions": main_story_revisions,
            "diagnostics": records,
            "output": output.display().to_string(),
        }))?;
    } else {
        let mut stdout = io::stdout().lock();
        writeln!(
            stdout,
            "Created {} revision element(s) in {} story(ies)",
            revisions.len(),
            stories.len()
        )?;
        for (story, count) in &stories {
            writeln!(
                stdout,
                "  {}\t{}\t{}\t{count}",
                story_kind_label(story.kind()),
                story.part_name(),
                story.owner_index()
            )?;
        }
        writeln!(stdout, "Diagnostics: {}", diagnostics.len())?;
        writeln!(stdout, "Written to {}", output.display())?;
    }
    Ok(())
}

/// Rebuild supported existing table-of-contents fields.
pub fn toc_rebuild(file: &Path, output: &Path, json_output: bool) -> Result<()> {
    let mut doc = open_document(file)?;
    let report = doc.rebuild_toc()?;
    publish_document(&mut doc, output)?;
    if json_output {
        print_json(json!({
            "scope": "main",
            "entry_count": report.entry_count,
            "bookmark_count": report.bookmark_count,
            "diagnostic_count": report.diagnostic_count(),
            "output": output.display().to_string(),
        }))?;
    } else {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "Entries: {}", report.entry_count)?;
        writeln!(stdout, "Bookmarks: {}", report.bookmark_count)?;
        writeln!(stdout, "Diagnostics: {}", report.diagnostic_count())?;
        writeln!(stdout, "Written to {}", output.display())?;
    }
    Ok(())
}

impl RevisionAction {
    fn label(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Reject => "reject",
        }
    }
}

fn validate_revision_selector(selector: &RevisionSelector<'_>) -> Result<()> {
    let date_count =
        usize::from(selector.start_date.is_some()) + usize::from(selector.end_date.is_some());
    if date_count == 1 {
        return Err("--start-date and --end-date must be provided together".into());
    }
    let selector_count = usize::from(selector.id.is_some())
        + usize::from(selector.author.is_some())
        + usize::from(date_count == 2);
    if selector_count > 1 {
        return Err("--id, --author, and the date range are mutually exclusive".into());
    }
    Ok(())
}

fn selector_json(selector: &RevisionSelector<'_>) -> Value {
    if let Some(id) = selector.id {
        json!({ "kind": "id", "id": id })
    } else if let Some(author) = selector.author {
        json!({ "kind": "author", "author": author })
    } else if let (Some(start), Some(end)) = (selector.start_date, selector.end_date) {
        json!({ "kind": "date-range", "start": start, "end": end })
    } else {
        json!({ "kind": "all" })
    }
}

fn revision_kind_label(kind: RevisionKind) -> &'static str {
    kind.name()
}

fn story_kind_label(kind: StoryKind) -> &'static str {
    match kind {
        StoryKind::Body => "body",
        StoryKind::TableCell => "table-cell",
        StoryKind::Header => "header",
        StoryKind::Footer => "footer",
        StoryKind::Footnote => "footnote",
        StoryKind::Endnote => "endnote",
        StoryKind::Comment => "comment",
        StoryKind::TextBox => "text-box",
        _ => "unknown",
    }
}

fn story_json(story: &StoryId) -> Value {
    json!({
        "kind": story_kind_label(story.kind()),
        "part_name": story.part_name(),
        "owner_index": story.owner_index(),
    })
}

pub(crate) fn publish_document(doc: &mut Document, output: &Path) -> Result<()> {
    let bytes = output_bytes(doc, Some(output))?;
    stage_and_publish(&[(output.to_path_buf(), bytes)], false)
}

pub(crate) fn mutation_record(
    json_output: bool,
    scope: &str,
    action: &str,
    detail: Value,
    output: &Path,
) -> Result<()> {
    if json_output {
        let mut payload = json!({
            "scope": scope,
            "action": action,
            "output": output.display().to_string(),
        });
        let object = payload.as_object_mut().expect("literal is an object");
        let Value::Object(detail) = detail else {
            return Err("mutation detail must be an object".into());
        };
        object.extend(detail);
        print_json(payload)?;
    } else {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "{action}")?;
        writeln!(stdout, "Written to {}", output.display())?;
    }
    Ok(())
}

pub(crate) fn print_json(payload: Value) -> Result<()> {
    writeln!(
        io::stdout(),
        "{}",
        serde_json::to_string_pretty(&json_envelope(payload)?)?
    )?;
    Ok(())
}

pub struct ReplaceInput<'a> {
    pub pair: Option<(String, String)>,
    pub map: Option<&'a Path>,
    pub expect: Option<usize>,
    pub regex: bool,
    pub allow_unreached: bool,
    /// The author, date and undated flag of tracked changes, when the
    /// replacements are written as such.
    pub track: Option<(String, Option<String>, bool)>,
}

/// Replace one pair or an ordered map through the shared checked transaction.
pub fn replace(
    file: &Path,
    input: ReplaceInput<'_>,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let pairs = if let Some(map) = input.map {
        oxoffice_cli_support::parse_replacement_map(
            &std::fs::read_to_string(map).map_err(oxoffice_cli_support::io_at(map))?,
        )?
    } else {
        let (placeholder, value) = input.pair.ok_or("replace requires a pair or --map")?;
        vec![oxoffice_cli_support::ReplacementPair {
            placeholder,
            value,
            expect: input.expect,
        }]
    };
    let borrowed = pairs
        .iter()
        .map(|pair| (pair.placeholder.as_str(), pair.value.as_str(), pair.expect))
        .collect::<Vec<_>>();
    let mut doc = open_document(file)?;
    let changes = input
        .track
        .as_ref()
        .map(|(author, timestamp, undated)| {
            let date = match (timestamp, undated) {
                (Some(timestamp), _) => oxoffice_docx::RevisionDate::At(timestamp),
                (None, true) => oxoffice_docx::RevisionDate::Undated,
                (None, false) => oxoffice_docx::RevisionDate::Now,
            };
            oxoffice_docx::TrackedChanges::new(author, date)
        })
        .transpose()?;
    let options = ReplaceOptions {
        allow_unreached: input.allow_unreached,
    };
    let mut revision_ids = None;
    let report = match &changes {
        Some(changes) => {
            let mut tracked = doc.track_changes(changes);
            let report = if input.regex {
                tracked.try_replace_all_regex_checked(&borrowed, options)?
            } else {
                tracked.try_replace_all_checked(&borrowed, options)?
            };
            revision_ids = Some(tracked.revision_ids());
            report
        }
        None if input.regex => doc.try_replace_all_regex_checked(&borrowed, options)?,
        None => doc.try_replace_all_checked(&borrowed, options)?,
    }
    .map_err(|refusal| match refusal {
        ReplacementRefusal::Count(mismatch) => mismatch.to_string(),
        ReplacementRefusal::Unreached(unreached) => {
            format!("{unreached}; pass --allow-unreached once handled")
        }
        ReplacementRefusal::Unchecked(unchecked) => {
            format!("{unchecked}; pass --allow-unreached to replace without the check")
        }
        ReplacementRefusal::Uneditable(uneditable) => format!(
            "{uneditable}; pass --allow-unreached to leave it as it is and replace the others"
        ),
    })?;
    let counts = report.counts;
    // Under --allow-unreached each match left as it is is named, never
    // silent: on stderr, and in "left" with --json.
    for left in &report.left {
        eprintln!("Warning: {left}; left as it is");
    }
    // A pair without an expected count must replace something. Said in the
    // form the pairs came in: --expect conflicts with --map.
    let expect_none = if input.map.is_some() {
        "\"expect\": 0 in the map"
    } else {
        "--expect 0"
    };
    for (index, (pair, count)) in pairs.iter().zip(&counts).enumerate() {
        if *count == 0 && pair.expect.is_none() {
            // Under --allow-unreached the text may still be there, every
            // occurrence out of reach: say so rather than "not found".
            let left = if !input.allow_unreached {
                0
            } else if input.regex {
                report
                    .left
                    .iter()
                    .filter(|left| left.index == index)
                    .count()
            } else {
                doc.count_text(&pair.placeholder)?
                    .iter()
                    .filter(|(kind, _)| *kind != StoryKind::Comment)
                    .map(|(_, count)| count)
                    .sum::<usize>()
            };
            let number = index + 1;
            let placeholder = &pair.placeholder;
            return Err(if left > 0 {
                format!(
                    "pair {number}: the {left} occurrence(s) of \"{placeholder}\" are all out of the replacement's reach, nothing written; drop --allow-unreached to see where they are, or give {expect_none} to write the file without replacing them"
                )
            } else {
                format!(
                    "pair {number}: no replacements found for \"{placeholder}\", nothing written; say that none is expected with {expect_none}"
                )
            }
            .into());
        }
    }
    let total = counts
        .iter()
        .try_fold(0usize, |sum, count| sum.checked_add(*count))
        .ok_or("replacement total overflow")?;
    publish_document(&mut doc, output)?;
    if json_output {
        let mut payload = json!({"operation":"replace","mode":if input.regex {"regex"} else {"literal"},
            "pairs":pairs.iter().zip(&counts).enumerate().map(|(index,(pair,count))|json!({"index":index,"placeholder":pair.placeholder,"value":pair.value,"count":count,"expected":pair.expect})).collect::<Vec<_>>(),
            "total_count":total,"output":output.display().to_string(),
            "left":report.left.iter().map(|left|json!({"index":left.index,"text":left.text,"paragraph":left.paragraph,"place":left.place()})).collect::<Vec<_>>()});
        if let Some(ids) = revision_ids {
            payload["revision_ids"] = json!(ids);
        }
        return print_json(payload);
    }
    let mut stdout = io::stdout().lock();
    for (pair, count) in pairs.iter().zip(counts) {
        if input.regex {
            writeln!(
                stdout,
                "Replaced {count} occurrence(s) of pattern {:?} -> {:?}",
                pair.placeholder, pair.value
            )?;
        } else {
            writeln!(
                stdout,
                "Replaced {count} occurrence(s) of \"{}\" -> \"{}\"",
                pair.placeholder, pair.value
            )?;
        }
    }
    writeln!(stdout, "Written to {}", output.display())?;
    Ok(())
}

/// Render document pages to image files.
pub fn render(
    file: &Path,
    output_dir: Option<&Path>,
    force: bool,
    dpi: f64,
    options: RenderOptions<'_>,
    view: RenderView<'_>,
    json_output: bool,
) -> Result<()> {
    validate_dpi(dpi)?;
    check_revision_style(options.revision_view, options.revision_style)?;
    let doc = open_document(file)?;
    let out_dir = output_dir.unwrap_or_else(|| Path::new("."));
    let (format, extension) =
        parse_image_format(options.format, options.quality, options.transparent)?;
    let fonts = options
        .font_dir
        .map(oxoffice_layout::FontFile::from_dir)
        .transpose()?
        .unwrap_or_default();
    let font_refs = fonts
        .iter()
        .map(|font| (font.family.as_str(), font.data.as_slice()))
        .collect::<Vec<_>>();
    let render_options = options.fonts.apply(
        oxoffice_docx::RenderOptions::default()
            .with_revision_view(options.revision_view)
            .with_revision_style(options.revision_style)
            .with_comments(options.comments),
    );
    let layout = render_layout(&doc, &font_refs, render_options)?;
    let other_layout = match view.changed_from {
        Some(other) => {
            let other = open_document(other)?;
            Some(render_layout(&other, &font_refs, render_options)?)
        }
        None => None,
    };
    let picked = view.pick(&doc, &layout, other_layout.as_deref())?;
    let mut selection_record = None;
    let selected = match picked {
        Some(picked) => {
            if !json_output {
                for note in &picked.notes {
                    println!("{note}");
                }
            }
            selection_record = Some(picked.record);
            picked.pages
        }
        None => selected_render_pages(layout.layout.pages.len(), options.page, options.pages)?,
    };
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let legacy_single_page = options.page.is_some();
    if view.contact_sheet {
        if !matches!(format, RasterFormat::Png { .. }) {
            return Err("--contact-sheet writes a PNG".into());
        }
        let mut written = Vec::new();
        if !selected.is_empty() {
            let sheet = oxoffice_pdf::render_contact_sheet(
                &layout.layout,
                &selected,
                oxoffice_pdf::ContactSheetOptions {
                    dpi,
                    columns: view.columns,
                    max_width: view.max_size,
                    max_height: view.max_size,
                },
            )?;
            let out_path = out_dir.join(format!("{stem}_contact.png"));
            ensure_output_paths_allowed(std::slice::from_ref(&out_path), file, force)?;
            std::fs::create_dir_all(out_dir)?;
            let pages = selected.iter().map(|page| page + 1).collect::<Vec<_>>();
            let mut record = written_json(&out_path, Some(&pages), sheet.png.len());
            record["width"] = json!(sheet.width);
            record["height"] = json!(sheet.height);
            record["columns"] = json!(sheet.columns);
            stage_and_publish(&[(out_path.clone(), sheet.png)], force)?;
            if !json_output {
                println!(
                    "Contact sheet of {} page(s), {} x {} px, {} column(s) -> {}",
                    pages.len(),
                    sheet.width,
                    sheet.height,
                    sheet.columns,
                    out_path.display()
                );
            }
            written.push(record);
        }
        let mut notes = Vec::new();
        for diagnostic in
            layout
                .layout
                .diagnostics
                .iter()
                .chain(&oxoffice_pdf::raster_left_out_diagnostics(
                    &layout.layout,
                    &selected,
                ))
        {
            eprintln!("{}", diagnostic.message);
            notes.push(diagnostic.message.clone());
        }
        if json_output {
            let mut record = converted_json(file, "png", Some(dpi), written);
            if let Some(selection) = selection_record {
                record["selection"] = selection;
            }
            print_json(with_notes(record, &notes))?;
        }
        return check_strict(options.strict, &notes);
    }

    let format_name = match extension {
        "jpg" => "jpeg",
        other => other,
    };
    if selected.is_empty() {
        // `--changed-from` found no page that differs: nothing to draw.
        if json_output {
            let mut record = converted_json(file, format_name, Some(dpi), Vec::new());
            if let Some(selection) = selection_record {
                record["selection"] = selection;
            }
            print_json(record)?;
        }
        return Ok(());
    }
    let mut written = Vec::new();
    let mut stdout = io::stdout().lock();
    // Writing into a directory the user named but has not created should not
    // fail with a bare "No such file or directory". Do it after validation and
    // encoding so invalid options leave no partial output.
    match format {
        RasterFormat::Tiff => {
            let out_path = out_dir.join(format!("{stem}.tiff"));
            ensure_output_paths_allowed(std::slice::from_ref(&out_path), file, force)?;
            let output = oxoffice_pdf::render_pages(
                &layout.layout,
                &selected,
                RasterOptions { dpi, format },
            )?;
            let RasterOutput::MultiPageTiff(tiff) = output else {
                return Err("TIFF render did not produce one stream".into());
            };
            std::fs::create_dir_all(out_dir).map_err(oxoffice_cli_support::io_at(out_dir))?;
            let tiff_len = tiff.len();
            stage_and_publish(&[(out_path.clone(), tiff)], force)?;
            let pages = selected.iter().map(|page| page + 1).collect::<Vec<_>>();
            written.push(written_json(&out_path, Some(&pages), tiff_len));
            if !json_output {
                writeln!(
                    stdout,
                    "Pages {} -> {} ({} bytes)",
                    pages
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(","),
                    out_path.display(),
                    tiff_len
                )?;
            }
        }
        RasterFormat::Png { .. } | RasterFormat::Jpeg { .. } => {
            let output_paths = selected
                .iter()
                .map(|page_index| {
                    let one_based = page_index + 1;
                    out_dir.join(format!("{stem}_page{one_based}.{extension}"))
                })
                .collect::<Vec<_>>();
            std::fs::create_dir_all(out_dir).map_err(oxoffice_cli_support::io_at(out_dir))?;
            ensure_output_paths_allowed(&output_paths, file, force)?;
            let mut staged = StagedOutputSet::with_replace_existing(force);
            let mut rendered = Vec::with_capacity(selected.len());
            for (page_index, out_path) in selected.iter().zip(output_paths.iter()) {
                let one_based = page_index + 1;
                let image = render_one_raster_page(
                    &layout.layout,
                    *page_index,
                    RasterOptions { dpi, format },
                )?;
                staged.stage_bytes(out_path, &image)?;
                rendered.push((one_based, out_path.clone(), image.len()));
            }
            staged.publish()?;
            for (one_based, out_path, len) in rendered {
                written.push(written_json(&out_path, Some(&[one_based]), len));
                if !json_output {
                    writeln!(
                        stdout,
                        "Page {one_based} -> {} ({len} bytes)",
                        out_path.display()
                    )?;
                }
            }
            if !legacy_single_page && !json_output {
                writeln!(stdout, "Rendered {} page(s) at {dpi} DPI", selected.len())?;
            }
        }
    }

    let mut notes = Vec::new();
    for diagnostic in
        layout
            .layout
            .diagnostics
            .iter()
            .chain(&oxoffice_pdf::raster_left_out_diagnostics(
                &layout.layout,
                &selected,
            ))
    {
        eprintln!("{}", diagnostic.message);
        notes.push(diagnostic.message.clone());
    }
    if json_output {
        drop(stdout);
        let mut record = converted_json(file, format_name, Some(dpi), written);
        if let Some(selection) = selection_record {
            record["selection"] = selection;
        }
        print_json(with_notes(record, &notes))?;
    }

    check_strict(options.strict, &notes)
}

fn parse_image_format(
    format: &str,
    quality: u8,
    transparent: bool,
) -> Result<(RasterFormat, &'static str)> {
    match format {
        "png" => Ok((
            RasterFormat::Png {
                transparent_background: transparent,
            },
            "png",
        )),
        "jpg" | "jpeg" => {
            if !(1..=100).contains(&quality) {
                return Err(format!("JPEG quality must be 1 through 100, got {quality}").into());
            }
            Ok((RasterFormat::Jpeg { quality }, "jpg"))
        }
        "tif" | "tiff" => Ok((RasterFormat::Tiff, "tiff")),
        other => Err(format!("Unknown image format: {other}. Supported: png, jpeg, tiff").into()),
    }
}

fn selected_zero_based_pages(page_count: usize, pages: Option<&str>) -> Result<Vec<usize>> {
    let one_based = match pages {
        Some(pages) => parse_range(pages)?,
        None => (1..=page_count).collect(),
    };
    if let Some(page) = one_based.iter().copied().find(|page| *page > page_count) {
        return Err(format!("page {page} is out of range for {page_count} pages").into());
    }
    Ok(one_based.into_iter().map(|page| page - 1).collect())
}

fn selected_render_pages(
    page_count: usize,
    page: Option<usize>,
    pages: Option<&str>,
) -> Result<Vec<usize>> {
    match (page, pages) {
        (Some(_), Some(_)) => Err("--page and --pages cannot be used together".into()),
        (Some(page), None) => {
            if page >= page_count {
                return Err(format!(
                    "zero-based page {page} is out of range for {page_count} pages"
                )
                .into());
            }
            Ok(vec![page])
        }
        (None, pages) => selected_zero_based_pages(page_count, pages),
    }
}

fn convert_separate_output_paths(
    output_path: &Path,
    extension: &str,
    page_count: usize,
) -> Vec<PathBuf> {
    if page_count == 1 {
        return vec![output_path.to_path_buf()];
    }
    let stem = output_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let parent = output_path.parent().unwrap_or(Path::new("."));
    (1..=page_count)
        .map(|index| parent.join(format!("{stem}_{index:03}.{extension}")))
        .collect()
}

fn render_one_raster_page(
    layout: &oxoffice_layout::LayoutResult,
    page_index: usize,
    options: RasterOptions,
) -> Result<Vec<u8>> {
    let output = oxoffice_pdf::render_pages(layout, &[page_index], options)?;
    let RasterOutput::SeparatePages(mut pages) = output else {
        return Err("single-page render did not produce a separate image".into());
    };
    if pages.len() != 1 {
        return Err("single-page render returned the wrong page count".into());
    }
    Ok(pages.remove(0))
}

/// Publishes complete outputs, replacing existing files only with `force`.
fn stage_and_publish(outputs: &[(PathBuf, Vec<u8>)], force: bool) -> Result<()> {
    if !force {
        let paths = outputs
            .iter()
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>();
        ensure_output_paths_available(&paths)?;
    }
    let mut staged = StagedOutputSet::with_replace_existing(force);
    for (path, bytes) in outputs {
        staged.stage_bytes(path, bytes)?;
    }
    staged.publish()?;
    Ok(())
}

fn validate_dpi(dpi: f64) -> Result<()> {
    if !dpi.is_finite() || dpi <= 0.0 {
        return Err("DPI must be a positive finite number".into());
    }
    Ok(())
}

/// Validate a DOCX file's structure.
///
/// Returns `Ok(false)` when a structural error was found, so the caller can
/// exit non-zero — a validator that always succeeds cannot gate anything in CI.
/// A related part that is not well-formed XML and a paragraph, character, or
/// table style id that no style defines are structural errors too.
/// Advisory findings (empty paragraphs, missing metadata) are reported but do
/// not affect the exit status.
pub fn validate(file: &Path, json_output: bool) -> Result<bool> {
    let report = oxoffice_docx::validate_document_file(file)?;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for finding in report.findings {
        match finding.severity {
            oxoffice_docx::ValidationSeverity::Error => errors.push(finding.message),
            oxoffice_docx::ValidationSeverity::Warning => warnings.push(finding.message),
        }
    }
    report_validation(file, &errors, &warnings, json_output)
}

/// `validate --fix -o OUT`: writes the fixed document and prints what was
/// fixed and what was left; true when nothing is left.
pub fn validate_fix(file: &Path, output: &Path, as_json: bool) -> Result<bool> {
    let report = oxoffice_docx::fix_document_file(file, output)?;
    Ok(oxoffice_cli_support::print_fix_report(
        file,
        output,
        &report,
        as_json,
        &mut io::stdout(),
        &mut io::stderr(),
    )?)
}

fn report_validation(
    file: &Path,
    errors: &[String],
    warnings: &[String],
    json_output: bool,
) -> Result<bool> {
    let printed = if json_output {
        validation_json(file, errors, warnings).and_then(|record| {
            let text = serde_json::to_string_pretty(&record).map_err(io::Error::other)?;
            writeln!(io::stdout(), "{text}")
        })
    } else {
        print_validation_report(file, errors, warnings)
    };
    match printed {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(errors.is_empty()),
    }
}

/// The `validate --json` record: the verdict, then the errors and the
/// warnings as the plain report lists them.
fn validation_json(file: &Path, errors: &[String], warnings: &[String]) -> io::Result<Value> {
    json_envelope(json!({
        "file": file.display().to_string(),
        "valid": errors.is_empty(),
        "errors": errors,
        "warnings": warnings,
    }))
    .map_err(io::Error::other)
}

fn print_validation_report(file: &Path, errors: &[String], warnings: &[String]) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    if errors.is_empty() && warnings.is_empty() {
        return writeln!(stdout, "OK — no issues found in {}", file.display());
    }

    if !errors.is_empty() {
        writeln!(stdout, "{} error(s) in {}:", errors.len(), file.display())?;
        for (i, issue) in errors.iter().enumerate() {
            writeln!(stdout, "  {}. {issue}", i + 1)?;
        }
    }
    if !warnings.is_empty() {
        writeln!(
            stdout,
            "{} warning(s) in {}:",
            warnings.len(),
            file.display()
        )?;
        for (i, issue) in warnings.iter().enumerate() {
            writeln!(stdout, "  {}. {issue}", i + 1)?;
        }
    }
    Ok(())
}

/// Parse a `NAME=VALUE` assignment, splitting at the first `=`.
pub fn parse_assignment(text: &str) -> std::result::Result<(String, String), String> {
    match text.split_once('=') {
        Some((name, value)) if !name.is_empty() => Ok((name.to_owned(), value.to_owned())),
        _ => Err(format!("expected NAME=VALUE, found {text:?}")),
    }
}

/// A date and time read from the command line, with the offset from UTC in
/// minutes that it names, if any.
struct ParsedDateTime {
    value: FieldDateTime,
    offset_minutes: Option<i32>,
}

/// Parse `YYYY-MM-DD`, optionally followed by `THH:MM`, `THH:MM:SS` or
/// `THH:MM:SS.fff`, and by `Z` or an offset such as `+02:00` or `-0500`.
fn parse_date_time(text: &str) -> std::result::Result<ParsedDateTime, String> {
    let invalid = || {
        format!(
            "expected a date such as 2026-10-10, 2026-10-10T08:30:00, \
             2026-10-10T08:30:00Z or 2026-10-10T08:30:00+02:00, found {text:?}"
        )
    };
    let digits = |part: &str, count: usize| {
        (part.len() == count && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
            .flatten()
    };
    let (rest, offset_minutes) = if let Some(rest) = text.strip_suffix('Z') {
        (rest, Some(0))
    } else {
        // An offset follows the date, or the time when there is one.
        let search_from = text.find('T').unwrap_or(text.len().min(10));
        if !text.is_char_boundary(search_from) {
            return Err(invalid());
        }
        match text[search_from..].rfind(['+', '-']) {
            Some(position) => {
                let (rest, offset) = text.split_at(search_from + position);
                let sign = if offset.starts_with('-') { -1 } else { 1 };
                let offset = offset[1..].replace(':', "");
                let (hours, minutes) = (
                    digits(offset.get(0..2).unwrap_or_default(), 2),
                    digits(offset.get(2..).unwrap_or_default(), 2),
                );
                let (Some(hours), Some(minutes)) = (hours, minutes) else {
                    return Err(invalid());
                };
                if hours > 23 || minutes > 59 {
                    return Err(invalid());
                }
                (rest, Some(sign * (hours * 60 + minutes) as i32))
            }
            None => (text, None),
        }
    };
    let (date, time) = rest.split_once('T').unwrap_or((rest, "00:00:00"));
    let time = time.split_once('.').map_or(time, |(whole, fraction)| {
        if fraction.bytes().all(|byte| byte.is_ascii_digit()) && !fraction.is_empty() {
            whole
        } else {
            ""
        }
    });
    let date = date.split('-').collect::<Vec<_>>();
    let time = time.split(':').collect::<Vec<_>>();
    let [year, month, day] = date.as_slice() else {
        return Err(invalid());
    };
    let (hour, minute, second) = match time.as_slice() {
        [hour, minute] => (*hour, *minute, "00"),
        [hour, minute, second] => (*hour, *minute, *second),
        _ => return Err(invalid()),
    };
    let year = digits(year, 4).ok_or_else(invalid)?;
    let month = digits(month, 2).filter(|month| (1..=12).contains(month));
    let month = month.ok_or_else(invalid)? as u8;
    let day = digits(day, 2).ok_or_else(invalid)? as u8;
    let year = i32::try_from(year).map_err(|_| invalid())?;
    if year == 0 {
        return Err(invalid());
    }
    if day == 0 || day > days_in_month(year, month) {
        return Err(invalid());
    }
    let hour = digits(hour, 2)
        .filter(|hour| *hour < 24)
        .ok_or_else(invalid)?;
    let minute = digits(minute, 2).filter(|minute| *minute < 60);
    let second = digits(second, 2).filter(|second| *second < 60);
    Ok(ParsedDateTime {
        value: FieldDateTime {
            year,
            month,
            day,
            hour: hour as u8,
            minute: minute.ok_or_else(invalid)? as u8,
            second: second.ok_or_else(invalid)? as u8,
        },
        offset_minutes,
    })
}

/// Parse the wall-clock `--now` of a DATE or TIME field, which names no
/// time zone.
pub fn parse_field_date_time(text: &str) -> std::result::Result<FieldDateTime, String> {
    let bytes = text.as_bytes();
    if bytes.len() != 19
        || !bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            10 => *byte == b'T',
            13 | 16 => *byte == b':',
            _ => byte.is_ascii_digit(),
        })
    {
        return Err(format!(
            "--now requires YYYY-MM-DDTHH:MM:SS civil time without fractions or offsets, found {text:?}"
        ));
    }
    let parsed = parse_date_time(text)?;
    if parsed.offset_minutes.is_some() {
        return Err(format!(
            "--now is the wall-clock time the fields show, give it without Z or an offset, \
             found {text:?}"
        ));
    }
    Ok(parsed.value)
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// List the fields of every story with their place.
pub fn fields_list(file: &Path, json_output: bool) -> Result<()> {
    let doc = open_document(file)?;
    let fields = doc.fields()?;
    let place = |position: &oxoffice_docx::StoryRunPosition| {
        let story = position.location.story();
        let path = position
            .location
            .index_path()
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(".");
        format!(
            "{}#{}/{}:{}",
            story_kind_name(story.kind()),
            story.owner_index(),
            path,
            position.run_index
        )
    };
    let mut stdout = io::stdout().lock();
    if json_output {
        let mut items = doc
            .story_item_snapshots()?
            .into_iter()
            .map(|item| (item.location().clone(), item))
            .collect::<HashMap<_, _>>();
        let records = fields
            .iter()
            .map(|field| -> Result<Value> {
                Ok(json!({
                    "index": field.index(), "kind": match field.kind() {
                        oxoffice_docx::FieldKind::Simple => "simple",
                        oxoffice_docx::FieldKind::Complex => "complex",
                    },
                    "story_kind": story_kind_name(field.story().kind()),
                    "instruction": field.instruction(), "result": field.result(),
                    "spans_paragraphs": field.spans_paragraphs(),
                    "dirty": field.dirty(), "locked": field.locked(),
                    "anchor": {
                        "start": comment_position_json(&doc, &field.anchor().start, &mut items)?,
                        "end": comment_position_json(&doc, &field.anchor().end, &mut items)?,
                    },
                }))
            })
            .collect::<Result<Vec<_>>>()?;
        drop(stdout);
        print_json(json!({"scope": "all_stories", "fields": records}))?;
    } else if fields.is_empty() {
        writeln!(stdout, "(no fields)")?;
    } else {
        for field in &fields {
            let anchor = field.anchor();
            let end = if field.spans_paragraphs() {
                format!(" -> {}", place(&anchor.end))
            } else {
                String::new()
            };
            let result: String = field.result().replace('\n', " ").chars().take(40).collect();
            writeln!(
                stdout,
                "{}\t{}\t{}{}\t{}\t{}",
                field.index(),
                match field.kind() {
                    oxoffice_docx::FieldKind::Simple => "simple",
                    oxoffice_docx::FieldKind::Complex => "complex",
                },
                place(&anchor.start),
                end,
                field.instruction(),
                result
            )?;
        }
    }
    Ok(())
}

/// Update supported caches through one native outer transaction.
pub fn fields_update(
    file: &Path,
    now: Option<FieldDateTime>,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let source_path = std::fs::canonicalize(file).map_err(oxoffice_cli_support::io_at(file))?;
    let file_name = source_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("field input filename must be valid Unicode")?
        .to_owned();
    let file_path = source_path
        .to_str()
        .ok_or("field input path must be valid Unicode")?
        .to_owned();
    let mut doc = open_document(file)?;
    let report = doc.update_all_fields(&FieldEvaluationContext {
        now,
        file_name: Some(file_name),
        file_path: Some(file_path),
        ..Default::default()
    })?;
    publish_document(&mut doc, output)?;
    mutation_record(
        json_output,
        "all-supported-stories",
        "update",
        json!({"ordinary_fields":report.ordinary_updated,"ordinary_updated":report.ordinary_updated,
        "now":now.map(|n| format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",n.year,n.month,n.day,n.hour,n.minute,n.second)),
        "page_fields":report.layout.page_fields,"num_pages_fields":report.layout.num_pages_fields,"page_reference_fields":report.layout.page_reference_fields,
        "section_fields":report.layout.section_fields,"section_pages_fields":report.layout.section_pages_fields,
        "layout":{"page_fields":report.layout.page_fields,"num_pages_fields":report.layout.num_pages_fields,
            "page_reference_fields":report.layout.page_reference_fields,"section_fields":report.layout.section_fields,
            "section_pages_fields":report.layout.section_pages_fields,"diagnostics":report.layout.diagnostics},
        "evaluations":report.evaluations.iter().map(oxoffice_docx::FieldEvaluation::to_json_value).collect::<Vec<_>>(),
        "diagnostics":report.diagnostics,"total_updated":report.total_updated,"saved_cache_scope":report.saved_cache_scope}),
        output,
    )
}

#[derive(Clone, PartialEq, Eq)]
struct FillControl {
    tag: Option<String>,
    alias: Option<String>,
    id: Option<i32>,
    kind: Option<oxoffice_docx_oxml::content_control::SdtType>,
}

fn fill_control_inventory(document: &Document) -> Vec<FillControl> {
    document
        .content_controls()
        .into_iter()
        .map(|control| FillControl {
            tag: control.tag().map(str::to_owned),
            alias: control.alias().map(str::to_owned),
            id: control.id(),
            kind: control.control_type(),
        })
        .collect()
}

enum FillTarget {
    Control {
        index: usize,
        by_tag: bool,
        value: String,
    },
    Legacy {
        index: usize,
        value: oxoffice_docx::LegacyFormFieldValue,
    },
}

fn parse_form_values(path: &Path) -> Result<Vec<(String, Value)>> {
    use std::io::Read;
    const MAX_BYTES: u64 = 1024 * 1024;
    const MAX_ASSIGNMENTS: usize = 4096;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(oxoffice_cli_support::io_at(path))?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("--values exceeds 1 MiB".into());
    }
    let text = std::str::from_utf8(&bytes)?;
    let mut rest = text
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .strip_prefix('{')
        .ok_or("--values requires a flat JSON object")?;
    let mut values = Vec::new();
    let mut keys = std::collections::HashSet::new();
    loop {
        rest = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        if let Some(tail) = rest.strip_prefix('}') {
            if !tail.trim_matches([' ', '\t', '\r', '\n']).is_empty() || values.is_empty() {
                return Err(
                    "--values requires a nonempty JSON object without trailing data".into(),
                );
            }
            return Ok(values);
        }
        if values.len() == MAX_ASSIGNMENTS {
            return Err("--values exceeds 4096 assignments".into());
        }
        let mut key_stream = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let key = key_stream.next().ok_or("missing form key")??;
        rest = rest[key_stream.byte_offset()..].trim_start_matches([' ', '\t', '\r', '\n']);
        rest = rest
            .strip_prefix(':')
            .ok_or("expected ':' after form key")?
            .trim_start_matches([' ', '\t', '\r', '\n']);
        if key.is_empty() || !keys.insert(key.clone()) {
            return Err(format!("empty or duplicate form key {key:?}").into());
        }
        if !matches!(
            rest.as_bytes().first(),
            Some(b'"' | b't' | b'f' | b'0'..=b'9')
        ) {
            return Err(format!(
                "form value for {key:?} must be a string, bool or nonnegative integer"
            )
            .into());
        }
        // Decode one scalar, never an object map that could discard duplicate keys.
        let mut scalar_stream = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
        let value = scalar_stream.next().ok_or("missing form value")??;
        match &value {
            Value::String(_) | Value::Bool(_) => {}
            Value::Number(number)
                if number
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .is_some() => {}
            _ => return Err(format!("invalid scalar form value for {key:?}").into()),
        }
        rest = rest[scalar_stream.byte_offset()..].trim_start_matches([' ', '\t', '\r', '\n']);
        values.push((key, value));
        if let Some(tail) = rest.strip_prefix(',') {
            rest = tail.trim_start_matches([' ', '\t', '\r', '\n']);
            if rest.starts_with('}') {
                return Err("trailing comma in form values".into());
            }
        } else if !rest.starts_with('}') {
            return Err("expected ',' or '}' after form value".into());
        }
    }
}

fn select_form_targets(
    values: &[(String, Value)],
    controls: &[FillControl],
    fields: &[oxoffice_docx::LegacyFormFieldInfo],
) -> Result<Vec<FillTarget>> {
    let mut targets = Vec::with_capacity(values.len());
    let mut selected = std::collections::HashSet::new();
    for (key, value) in values {
        let control_matches = controls
            .iter()
            .enumerate()
            .filter_map(|(index, control)| {
                (control.tag.as_deref() == Some(key) || control.alias.as_deref() == Some(key))
                    .then_some(index)
            })
            .collect::<Vec<_>>();
        let legacy_matches = fields
            .iter()
            .enumerate()
            .filter_map(|(index, field)| (field.name.as_deref() == Some(key)).then_some(index))
            .collect::<Vec<_>>();
        if control_matches.len() + legacy_matches.len() != 1 {
            let locations = legacy_matches
                .iter()
                .map(|index| format!("{}#{}", fields[*index].source_part, fields[*index].ordinal))
                .collect::<Vec<_>>();
            return Err(format!("form key {key:?} requires exactly one target, found SDT indices {control_matches:?} and legacy locations {locations:?}").into());
        }
        let target = if let Some(&index) = control_matches.first() {
            if !selected.insert((true, index)) {
                return Err(
                    format!("form key {key:?} assigns an already selected SDT target").into(),
                );
            }
            let control = &controls[index];
            let value = match value {
                Value::String(value) => value.clone(),
                Value::Bool(value)
                    if control.kind
                        == Some(oxoffice_docx_oxml::content_control::SdtType::CheckBox) =>
                {
                    value.to_string()
                }
                _ => {
                    return Err(format!(
                        "SDT form key {key:?} requires string, or bool for checkbox"
                    )
                    .into());
                }
            };
            FillTarget::Control {
                index,
                by_tag: control.tag.as_deref() == Some(key),
                value,
            }
        } else {
            let index = legacy_matches[0];
            if !selected.insert((false, index)) {
                return Err(
                    format!("form key {key:?} assigns an already selected legacy target").into(),
                );
            }
            let value = match (fields[index].kind, value) {
                (oxoffice_docx::LegacyFormFieldKind::TextInput, Value::String(value)) => {
                    oxoffice_docx::LegacyFormFieldValue::Text(value.clone())
                }
                (oxoffice_docx::LegacyFormFieldKind::CheckBox, Value::Bool(value)) => {
                    oxoffice_docx::LegacyFormFieldValue::Checked(*value)
                }
                (oxoffice_docx::LegacyFormFieldKind::DropDownList, Value::Number(value)) => {
                    oxoffice_docx::LegacyFormFieldValue::SelectedIndex(usize::try_from(
                        value.as_u64().ok_or("invalid dropdown integer")?,
                    )?)
                }
                _ => return Err(format!("legacy form key {key:?} has the wrong value kind").into()),
            };
            FillTarget::Legacy { index, value }
        };
        targets.push(target);
    }
    Ok(targets)
}

// Existing setters can remove typed legacy fields, but do not author new SDTs.
// Re-resolve only explicit selectors against their frozen unique metadata. A
// removed unrelated control must not turn a later vector index into authority.
fn selected_control_is_current(
    document: &Document,
    key: &str,
    by_tag: bool,
    expected: &FillControl,
) -> bool {
    let inventory = fill_control_inventory(document);
    let mut matches = inventory.iter().filter(|control| {
        if by_tag {
            control.tag.as_deref() == Some(key)
        } else {
            control.alias.as_deref() == Some(key)
        }
    });
    matches.next() == Some(expected) && matches.next().is_none()
}

/// The options of the fill commands: the language whose names a date control
/// in an unshipped language takes, when one is named.
pub fn value_options(date_names_fallback: Option<String>) -> ContentControlValueOptions {
    let mut options = ContentControlValueOptions::new();
    if let Some(language) = date_names_fallback {
        options = options.with_date_names_fallback(language);
    }
    options
}

pub fn fill_values(
    file: &Path,
    values_path: &Path,
    options: &ContentControlValueOptions,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    options.check()?;
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let values = parse_form_values(values_path)?;
    let document = open_document(file)?;
    let controls = fill_control_inventory(&document);
    let fields = document.legacy_form_fields()?;
    let targets = select_form_targets(&values, &controls, &fields)?;
    let mut candidate = document.clone_for_staging();
    let mut rows = vec![Value::Null; targets.len()];
    let has_legacy = targets
        .iter()
        .any(|target| matches!(target, FillTarget::Legacy { .. }));
    for (slot, target) in targets.iter().enumerate() {
        if let FillTarget::Control {
            index,
            by_tag,
            value,
        } = target
        {
            if !selected_control_is_current(&candidate, &values[slot].0, *by_tag, &controls[*index])
            {
                return Err(
                    format!("SDT identity drift before form key {:?}", values[slot].0).into(),
                );
            }
            let key = &values[slot].0;
            let count = if *by_tag {
                candidate.set_content_control_value_by_tag_with_options(key, value, options)?
            } else {
                candidate.set_content_control_value_by_alias_with_options(key, value, options)?
            };
            if count != 1
                || !selected_control_is_current(&candidate, key, *by_tag, &controls[*index])
            {
                return Err(format!(
                    "SDT overlap or identity drift for form key {key:?} at index {index}"
                )
                .into());
            }
            rows[slot] = json!({"key":key,"target_kind":"content_control","selector_route":if *by_tag {"tag"} else {"alias"},"count":1});
        }
    }
    for (slot, target) in targets.iter().enumerate() {
        if let FillTarget::Control { index, by_tag, .. } = target
            && !selected_control_is_current(&candidate, &values[slot].0, *by_tag, &controls[*index])
        {
            return Err("selected SDT target disappeared or changed during form fill".into());
        }
    }
    let mut expected_fields = fields;
    if has_legacy && candidate.legacy_form_fields()? != expected_fields {
        return Err(
            "mixed form fill refused: SDT edits changed the pre-edit legacy inventory".into(),
        );
    }
    for (slot, target) in targets.iter().enumerate() {
        if let FillTarget::Legacy { index, value } = target {
            if candidate.legacy_form_fields()? != expected_fields {
                return Err("legacy form identity or metadata drift before assignment".into());
            }
            let selected = &expected_fields[*index];
            let updated = candidate.set_legacy_form_field_value(
                &selected.source_part,
                selected.ordinal,
                value.clone(),
            )?;
            let mut expected = selected.clone();
            expected.value = value.clone();
            if updated != expected {
                return Err("legacy form identity or value did not survive assignment".into());
            }
            expected_fields[*index] = expected;
            if candidate.legacy_form_fields()? != expected_fields {
                return Err("legacy form inventory drift after assignment".into());
            }
            rows[slot] = json!({"key":values[slot].0,"target_kind":"legacy_form_field","selector_route":"name","source_part":updated.source_part,"ordinal":updated.ordinal,"count":1});
        }
    }
    // guard: allow, an in-memory check of the result, not a file read or written
    let bytes = candidate.to_bytes()?;
    // guard: allow, the same in-memory check
    let mut reopened = Document::from_bytes(&bytes)?;
    reopened.keep_password_of(&candidate);
    if has_legacy && reopened.legacy_form_fields()? != expected_fields {
        return Err("form inventory did not survive final reopen".into());
    }
    for (slot, target) in targets.iter().enumerate() {
        if let FillTarget::Control { index, by_tag, .. } = target
            && !selected_control_is_current(&reopened, &values[slot].0, *by_tag, &controls[*index])
        {
            return Err("selected SDT target did not survive final reopen".into());
        }
    }
    publish_document(&mut reopened, output)?;
    mutation_record(
        json_output,
        "all-supported-stories",
        "fill",
        json!({"assignments":rows,"count":values.len()}),
        output,
    )
}

pub fn fill(
    file: &Path,
    pairs: &[(String, String)],
    options: &ContentControlValueOptions,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    options.check()?;
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    if pairs.is_empty() {
        return Err("fill requires at least one --tag".into());
    }
    let borrowed = pairs
        .iter()
        .map(|(tag, value)| (tag.as_str(), value.as_str()))
        .collect::<Vec<_>>();
    let mut doc = open_document(file)?;
    let counts = doc.fill_content_control_tags_with_options(&borrowed, options)?;
    publish_document(&mut doc, output)?;
    mutation_record(
        json_output,
        "all-supported-stories",
        "fill",
        json!({"tags":pairs.iter().zip(counts).map(|((tag,value),count)|json!({"tag":tag,"value":value,"count":count})).collect::<Vec<_>>()}),
        output,
    )
}

fn core_properties_json(core: Option<&CoreProperties>) -> Value {
    let field = |value: fn(&CoreProperties) -> &Option<String>| {
        core.and_then(|core| value(core).as_deref())
    };
    json!({
        "title": field(|core| &core.title),
        "author": field(|core| &core.creator),
        "subject": field(|core| &core.subject),
        "keywords": field(|core| &core.keywords),
        "description": field(|core| &core.description),
        "category": field(|core| &core.category),
        "last_modified_by": field(|core| &core.last_modified_by),
        "created": field(|core| &core.created),
        "modified": field(|core| &core.modified),
        "content_status": field(|core| &core.content_status),
        "identifier": field(|core| &core.identifier),
        "language": field(|core| &core.language),
        "last_printed": field(|core| &core.last_printed),
        "revision": field(|core| &core.revision),
        "version": field(|core| &core.version),
    })
}

fn custom_property_json(property: &CustomProperty) -> Value {
    let (kind, value) = match &property.value {
        CustomPropertyValue::Lpstr(text) => ("lpstr", json!(text)),
        CustomPropertyValue::Lpwstr(text) => ("lpwstr", json!(text)),
        CustomPropertyValue::I4(value) => ("integer", json!(value)),
        CustomPropertyValue::R8(value) => ("number", json!(value)),
        CustomPropertyValue::Bool(value) => ("boolean", json!(value)),
        CustomPropertyValue::FileTime(value) => ("date", json!(value)),
        CustomPropertyValue::Empty => ("empty", Value::Null),
        CustomPropertyValue::Raw(_) => ("other", Value::Null),
    };
    json!({ "name": property.name, "type": kind, "value": value, "pid": property.pid, "fmtid":property.fmtid, "raw_xml":match &property.value { CustomPropertyValue::Raw(raw)=>Some(raw), _=>None } })
}

/// Print the core and custom properties.
pub fn meta_get(file: &Path, json_output: bool) -> Result<()> {
    let doc = open_document(file)?;
    let core = core_properties_json(doc.core_properties());
    let custom = doc
        .custom_properties()
        .iter()
        .map(custom_property_json)
        .collect::<Vec<_>>();
    if json_output {
        return print_json(json!({ "core": core, "custom": custom }));
    }
    let mut stdout = io::stdout().lock();
    if let Value::Object(fields) = &core {
        for (name, value) in fields {
            if let Some(value) = value.as_str() {
                writeln!(stdout, "{name}: {value}")?;
            }
        }
    }
    for property in &custom {
        writeln!(
            stdout,
            "custom {} ({}): {}",
            property["name"].as_str().unwrap_or_default(),
            property["type"].as_str().unwrap_or_default(),
            match &property["value"] {
                Value::String(text) => text.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            }
        )?;
    }
    Ok(())
}

/// The property changes of one `meta set` command.
pub struct MetaChanges {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub custom: Vec<(String, String)>,
    pub remove_custom: Vec<String>,
}

pub fn meta_set(
    file: &Path,
    changes: &MetaChanges,
    output: &Path,
    json_output: bool,
) -> Result<()> {
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let values = [
        &changes.title,
        &changes.author,
        &changes.subject,
        &changes.keywords,
        &changes.description,
        &changes.category,
    ];
    if values.iter().all(|v| v.is_none())
        && changes.custom.is_empty()
        && changes.remove_custom.is_empty()
    {
        return Err("meta set requires an assignment".into());
    }
    let mut named = std::collections::HashSet::new();
    for name in changes
        .custom
        .iter()
        .map(|(name, _)| name)
        .chain(&changes.remove_custom)
    {
        if !named.insert(name) {
            return Err(format!("custom property {name:?} is named twice").into());
        }
    }
    let parsed = changes
        .custom
        .iter()
        .map(|(name, text)| Ok((name, parse_custom_value(text)?)))
        .collect::<Result<Vec<_>>>()?;
    let mut doc = open_document(file)?;
    if values.iter().any(|v| v.is_some()) {
        let mut core = doc.core_properties().cloned().unwrap_or_default();
        let slots = [
            &mut core.title,
            &mut core.creator,
            &mut core.subject,
            &mut core.keywords,
            &mut core.description,
            &mut core.category,
        ];
        for (value, slot) in values.into_iter().zip(slots) {
            if let Some(value) = value {
                *slot = (!value.is_empty()).then(|| value.clone());
            }
        }
        doc.set_core_properties(core)?;
    }
    for (name, mut value) in parsed {
        let existing = doc.custom_property(name);
        let (pid, fmtid) = if let Some(property) = existing {
            if matches!(property.value, CustomPropertyValue::Lpstr(_))
                && let CustomPropertyValue::Lpwstr(text) = value
            {
                value = CustomPropertyValue::Lpstr(text);
            }
            (property.pid, property.fmtid.clone())
        } else {
            let pid = doc
                .custom_properties()
                .iter()
                .map(|p| p.pid)
                .max()
                .unwrap_or(1)
                .max(1)
                .checked_add(1)
                .ok_or("custom property PID overflow")?;
            (pid, "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}".to_owned())
        };
        doc.set_custom_property(CustomProperty {
            pid,
            fmtid,
            name: Some(name.clone()),
            value,
        })?;
    }
    for name in &changes.remove_custom {
        doc.remove_custom_property(name)?;
    }
    publish_document(&mut doc, output)?;
    mutation_record(
        json_output,
        "document",
        "set",
        json!({"core":core_properties_json(doc.core_properties()),"custom":doc.custom_properties().iter().map(custom_property_json).collect::<Vec<_>>()}),
        output,
    )
}

fn parse_custom_value(text: &str) -> Result<CustomPropertyValue> {
    let (kind, value) = text
        .split_once(':')
        .ok_or("custom value requires TYPE:VALUE")?;
    Ok(match kind {
        "str" => CustomPropertyValue::Lpwstr(value.to_owned()),
        "int" => CustomPropertyValue::I4(value.parse()?),
        "float" => {
            let number = value.parse::<f64>()?;
            if !number.is_finite() {
                return Err("custom float must be finite".into());
            }
            CustomPropertyValue::R8(number)
        }
        "bool" => CustomPropertyValue::Bool(match value {
            "true" => true,
            "false" => false,
            _ => return Err("custom bool requires true or false".into()),
        }),
        "filetime" if valid_custom_filetime(value) => {
            CustomPropertyValue::FileTime(value.to_owned())
        }
        "empty" if value.is_empty() => CustomPropertyValue::Empty,
        _ => return Err(format!("invalid custom property type or value {kind:?}").into()),
    })
}

fn valid_custom_filetime(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() < 20
        || !b.is_ascii()
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return false;
    }
    let number = |start: usize, end: usize| -> Option<u32> {
        b[start..end]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| value[start..end].parse().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        number(0, 4),
        number(5, 7),
        number(8, 10),
        number(11, 13),
        number(14, 16),
        number(17, 19),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    if year == 0 || day == 0 || day > days || hour > 23 || minute > 59 || second > 59 {
        return false;
    }
    let mut at = 19;
    if b.get(at) == Some(&b'.') {
        at += 1;
        let start = at;
        while b.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if at == start {
            return false;
        }
    }
    if b.get(at) == Some(&b'Z') {
        return at + 1 == b.len();
    }
    if !matches!(b.get(at), Some(b'+') | Some(b'-')) || at + 6 != b.len() || b[at + 3] != b':' {
        return false;
    }
    number(at + 1, at + 3).is_some_and(|n| n <= 23)
        && number(at + 4, at + 6).is_some_and(|n| n <= 59)
}

fn picture_json(picture: &PictureOccurrence, file: Option<&str>) -> Value {
    json!({"story":story_json(picture.location.story()),"index_path":picture.location.index_path(),
        "ordinal":picture.ordinal,"relationship_id":picture.relationship_id,"media_part_name":picture.media_part_name,
        "content_type":picture.content_type,"width_emu":picture.width,"height_emu":picture.height,"description":picture.description,
        "title":picture.title,"name":picture.name,"decorative":picture.decorative,"anchored":picture.anchored,
        "status":if picture.external_url.is_some(){"external"}else{"internal"},"url":picture.external_url,"file":file})
}

/// Extract each internal media part once using generated safe names and rollback-capable publication.
pub fn images_extract(file: &Path, dir: &Path, json_output: bool) -> Result<()> {
    let doc = open_document(file)?;
    let pictures = doc.pictures()?;
    let mut outputs = Vec::new();
    let mut names = HashMap::new();
    let mut listing = Vec::new();
    for picture in &pictures {
        let name = if let Some(part) = &picture.media_part_name {
            if !names.contains_key(part) {
                let ext = match picture.content_type.as_str() {
                    "image/png" => "png",
                    "image/jpeg" => "jpg",
                    "image/gif" => "gif",
                    "image/tiff" => "tiff",
                    "image/bmp" => "bmp",
                    "image/svg+xml" => "svg",
                    "image/x-emf" => "emf",
                    "image/x-wmf" => "wmf",
                    _ => "bin",
                };
                let name = format!("image-{:06}.{ext}", names.len() + 1);
                outputs.push((dir.join(&name), picture.bytes.clone()));
                names.insert(part.clone(), name);
            }
            names.get(part).map(String::as_str)
        } else {
            None
        };
        listing.push(picture_json(picture, name));
    }
    let destinations = outputs
        .iter()
        .map(|(path, _)| path.clone())
        .collect::<Vec<_>>();
    ensure_output_paths_allowed_without_force(&destinations, file)?;
    ensure_output_paths_available(&destinations)?;
    let existed = match std::fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err("image destination must be a real directory".into());
        }
        Ok(_) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    if !outputs.is_empty() {
        if !existed {
            std::fs::create_dir(dir)?;
        }
        if let Err(error) = stage_and_publish(&outputs, false) {
            if !existed {
                let _ = std::fs::remove_dir(dir);
            }
            return Err(error);
        }
    }
    if json_output {
        print_json(
            json!({"operation":"images-extract","pictures":listing,"extracted_parts":outputs.len(),"directory":dir.display().to_string()}),
        )
    } else {
        writeln!(
            io::stdout(),
            "Extracted {} media part(s), {} picture occurrence(s)",
            outputs.len(),
            pictures.len()
        )?;
        Ok(())
    }
}

/// A font record named by the caller: its name, or its index in `font list`
/// when several records share a name.
#[derive(Clone, Copy)]
pub enum FontRecordRef<'a> {
    Name(&'a str),
    Index(usize),
}

/// The record `--name` or `--index` names (clap requires exactly one).
pub fn font_record(name: Option<&str>, index: Option<usize>) -> FontRecordRef<'_> {
    match (name, index) {
        (_, Some(index)) => FontRecordRef::Index(index),
        (name, None) => FontRecordRef::Name(name.unwrap_or_default()),
    }
}

impl FontRecordRef<'_> {
    /// The record as JSON: its name or its index.
    fn json(self) -> (serde_json::Value, serde_json::Value) {
        match self {
            Self::Name(name) => (json!(name), serde_json::Value::Null),
            Self::Index(index) => (serde_json::Value::Null, json!(index)),
        }
    }
}

impl std::fmt::Display for FontRecordRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Name(name) => f.write_str(name),
            Self::Index(index) => write!(f, "record {index}"),
        }
    }
}

/// Inputs for one explicitly licensed embedded font face.
pub struct FontEmbedOptions<'a> {
    pub record: FontRecordRef<'a>,
    pub font: &'a Path,
    pub kind: &'a str,
    pub license_authorized: bool,
    pub license_overrides_font_restriction: bool,
    pub license_identity: &'a str,
    pub font_key: Option<&'a str>,
    pub subsetted: bool,
    pub output: &'a Path,
    pub json: bool,
}

fn font_kind(value: &str) -> Result<oxoffice_docx::EmbeddedFontKind> {
    match value {
        "regular" => Ok(oxoffice_docx::EmbeddedFontKind::Regular),
        "bold" => Ok(oxoffice_docx::EmbeddedFontKind::Bold),
        "italic" => Ok(oxoffice_docx::EmbeddedFontKind::Italic),
        "bold-italic" => Ok(oxoffice_docx::EmbeddedFontKind::BoldItalic),
        _ => Err("font kind must be regular, bold, italic or bold-italic".into()),
    }
}
fn font_kind_name(kind: oxoffice_docx::EmbeddedFontKind) -> &'static str {
    match kind {
        oxoffice_docx::EmbeddedFontKind::Regular => "regular",
        oxoffice_docx::EmbeddedFontKind::Bold => "bold",
        oxoffice_docx::EmbeddedFontKind::Italic => "italic",
        oxoffice_docx::EmbeddedFontKind::BoldItalic => "bold-italic",
    }
}
fn font_setting(value: Option<&str>) -> Result<Option<Option<bool>>> {
    value
        .map(|value| match value {
            "true" => Ok(Some(true)),
            "false" => Ok(Some(false)),
            "none" => Ok(None),
            _ => Err("font setting must be true, false or none".into()),
        })
        .transpose()
}
fn read_font_file(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    const LIMIT: usize = 64 * 1024 * 1024;
    if !std::fs::metadata(path)
        .map_err(oxoffice_cli_support::io_at(path))?
        .is_file()
    {
        return Err("font input must be a local regular file".into());
    }
    let mut file = std::fs::File::open(path).map_err(oxoffice_cli_support::io_at(path))?;
    if !file.metadata()?.is_file() {
        return Err("font input must be a local regular file".into());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let request = chunk.len().min(LIMIT - bytes.len() + 1);
        let count = file.read(&mut chunk[..request])?;
        if count == 0 {
            return Ok(bytes);
        }
        if count > LIMIT - bytes.len() {
            return Err("font input exceeds 64 MiB".into());
        }
        bytes.try_reserve(count)?;
        bytes.extend_from_slice(&chunk[..count]);
    }
}
/// The licence the options state.
fn license(options: &FontEmbedOptions<'_>) -> oxoffice_docx::FontEmbeddingLicense {
    oxoffice_docx::FontEmbeddingLicense::new(options.license_authorized, options.license_identity)
}
pub fn font_embed(file: &Path, options: &FontEmbedOptions<'_>) -> Result<()> {
    ensure_output_paths_allowed(&[options.output.to_path_buf()], file, true)?;
    ensure_output_paths_allowed(&[options.output.to_path_buf()], options.font, true)?;
    ensure_output_paths_available(&[options.output.to_path_buf()])?;
    if !options.license_authorized || options.license_identity.trim().is_empty() {
        return Err(
            "font embedding needs explicit authorization and a nonempty license identity".into(),
        );
    }
    let data = read_font_file(options.font)?;
    let kind = font_kind(options.kind)?;
    let mut document = open_document(file)?;
    let key = match options.font_key {
        Some(key) => key.to_owned(),
        None => oxoffice_docx::derive_font_key(&data)?,
    };
    let face = oxoffice_docx::EmbeddedFont {
        kind,
        data,
        font_key: key,
        subsetted: options.subsetted,
        license: license(options),
    };
    match (options.record, options.license_overrides_font_restriction) {
        (FontRecordRef::Name(name), false) => document.embed_font(name, face)?,
        (FontRecordRef::Name(name), true) => {
            document.embed_font_overriding_restriction(name, face)?
        }
        (FontRecordRef::Index(index), false) => document.embed_font_at(index, face)?,
        (FontRecordRef::Index(index), true) => {
            document.embed_font_at_overriding_restriction(index, face)?
        }
    }
    let bytes = output_bytes(&mut document, Some(options.output))?;
    stage_and_publish(&[(options.output.to_path_buf(), bytes)], false)?;
    font_mutation_record("embed", options.record, options.output, options.json)
}
pub fn font_remove(
    file: &Path,
    record: FontRecordRef<'_>,
    kind: Option<&str>,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    ensure_output_paths_allowed(&[output.to_path_buf()], file, true)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut document = open_document(file)?;
    let removed = match (record, kind) {
        (FontRecordRef::Name(name), Some(kind)) => document
            .remove_embedded_font(name, font_kind(kind)?)?
            .is_some(),
        (FontRecordRef::Index(index), Some(kind)) => document
            .remove_embedded_font_at(index, font_kind(kind)?)?
            .is_some(),
        (FontRecordRef::Name(name), None) => document.remove_font(name)?.is_some(),
        (FontRecordRef::Index(index), None) => {
            document.remove_font_at(index)?;
            true
        }
    };
    let bytes = output_bytes(&mut document, Some(output))?;
    stage_and_publish(&[(output.to_path_buf(), bytes)], false)?;
    if as_json {
        let (name, index) = record.json();
        print_json(
            json!({"scope": "font", "action": "remove", "name": name, "index": index,
        "kind": kind, "removed": removed, "output": output.display().to_string()}),
        )
    } else {
        writeln!(io::stdout(), "Removed: {removed}")?;
        Ok(())
    }
}
fn font_mutation_record(
    action: &str,
    record: FontRecordRef<'_>,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    if as_json {
        let (name, index) = record.json();
        print_json(
            json!({"scope": "font", "action": action, "name": name, "index": index,
        "output": output.display().to_string()}),
        )
    } else {
        writeln!(
            io::stdout(),
            "{action}: {record}\nWritten to {}",
            output.display()
        )?;
        Ok(())
    }
}
pub fn font_settings(
    file: &Path,
    embed: Option<&str>,
    system: Option<&str>,
    subset: Option<&str>,
    output: Option<&Path>,
    as_json: bool,
) -> Result<()> {
    let embed = font_setting(embed)?;
    let system = font_setting(system)?;
    let subset = font_setting(subset)?;
    let changed = embed.is_some() || system.is_some() || subset.is_some();
    if changed != output.is_some() {
        return Err(
            "font settings mutations require --output and at least one explicit setting".into(),
        );
    }
    if let Some(output) = output {
        ensure_output_paths_allowed(&[output.to_path_buf()], file, true)?;
        ensure_output_paths_available(&[output.to_path_buf()])?;
    }
    let mut document = open_document(file)?;
    if let Some(value) = embed {
        document.set_embed_true_type_fonts(value)?;
    }
    if let Some(value) = system {
        document.set_embed_system_fonts(value)?;
    }
    if let Some(value) = subset {
        document.set_save_subset_fonts(value)?;
    }
    let flags = json!({"embed_true_type_fonts": document.embed_true_type_fonts()?,
        "embed_system_fonts": document.embed_system_fonts()?,
        "save_subset_fonts": document.save_subset_fonts()?});
    if let Some(output) = output {
        let bytes = output_bytes(&mut document, Some(output))?;
        stage_and_publish(&[(output.to_path_buf(), bytes)], false)?;
    }
    if as_json {
        print_json(json!({"scope": "font", "settings": flags,
        "output": output.map(|path| path.display().to_string())}))
    } else {
        writeln!(io::stdout(), "{}", serde_json::to_string_pretty(&flags)?)?;
        Ok(())
    }
}

pub fn font_list(file: &Path, as_json: bool) -> Result<()> {
    let document = open_document(file)?;
    let fonts = document
        .try_fonts()?
        .iter()
        .enumerate()
        .map(|(record_index, font)| {
            let faces = font.embedded_fonts.iter().enumerate().map(|(face_index, face)| {
            let (part_name, stored_len) = document.font_part_metadata(record_index, face_index)?;
            Ok(json!({"kind": font_kind_name(face.kind), "format": "odttf", "part_name": part_name,
                "stored_len": stored_len, "decoded_len": face.data.len(), "font_key": face.font_key,
                "subsetted": face.subsetted}))
        }).collect::<Result<Vec<_>>>()?;
            Ok(
                json!({"index": record_index, "name": font.name, "alternate_name": font.alternate_name,
            "family": font.family, "pitch": font.pitch, "faces": faces}),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    if as_json {
        print_json(json!({"fonts": fonts}))
    } else {
        for font in fonts {
            writeln!(
                io::stdout(),
                "{}. {}: {} face(s)",
                font["index"],
                font["name"].as_str().unwrap_or(""),
                font["faces"].as_array().map_or(0, Vec::len)
            )?;
        }
        Ok(())
    }
}

// Bound file reads before allocation, independently of the native material parser.
fn signing_material_file(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    const LIMIT: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(oxoffice_cli_support::io_at(path))?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > LIMIT {
        return Err("signing material must contain between 1 byte and 1 MiB".into());
    }
    Ok(bytes)
}

/// Sign a private candidate, then publish one complete new output with no replacement.
pub fn sign(file: &Path, key: &Path, cert: &Path, output: &Path, as_json: bool) -> Result<()> {
    oxoffice_cli_support::ensure_output_paths_allowed_without_force(&[output.to_owned()], file)?;
    let key = signing_material_file(key)?;
    let cert = signing_material_file(cert)?;
    let mut candidate = open_document(file)?;
    let report = candidate.sign(&key, &cert)?;
    if !report.cryptographically_valid || !report.coverage_complete {
        return Err("new signature did not authenticate complete current content".into());
    }
    let record = oxoffice_cli_support::signature_report_json(&report);
    let bytes = output_bytes(&mut candidate, None)?;
    let mut staged = oxoffice_cli_support::StagedOutputSet::new();
    staged.stage_bytes(output, &bytes)?;
    staged.publish()?;
    if as_json {
        print_json(serde_json::json!({"signature": record}))?;
    } else {
        writeln!(
            io::stdout(),
            "Signed {} with complete package coverage (certificate trust not evaluated)",
            output.display()
        )?;
    }
    Ok(())
}

/// Return true only for at least one signature, all valid with complete coverage.
pub fn verify_signatures(file: &Path, as_json: bool) -> Result<bool> {
    // The signatures cover the bytes on disk: verify the package as opened.
    let reports = open_document(file)?.verify_signatures()?;
    Ok(oxoffice_cli_support::print_signature_verification(
        &reports,
        as_json,
        &mut io::stdout(),
    )?)
}
