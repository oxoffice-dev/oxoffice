//! The text of a part of the body (a range, a section, a search) and the
//! outline of its headings, by body index.

use super::*;

/// What a body index holds, as [`Document::text`] prints it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyLineKind {
    /// A body paragraph, with the paragraphs it joins (see [`BodyLine`]).
    Paragraph,
    /// A table: one line per row, every cell paragraph ending with a tab.
    Table,
    /// A block content control, as the paragraphs, rows and cells it wraps.
    ContentControl,
}

impl BodyLineKind {
    /// `paragraph`, `table` or `content-control`, as `layout --json` names
    /// the body items.
    pub fn name(self) -> &'static str {
        match self {
            Self::Paragraph => "paragraph",
            Self::Table => "table",
            Self::ContentControl => "content-control",
        }
    }
}

/// The text one body index prints in [`Document::text`], without its final
/// newline. A paragraph whose mark is deleted or moved away joins the next
/// one, as [`Document::text`] does: the two are one line, at the body index
/// of the last. A table or content control keeps one `\n` between its lines.
/// A body index that prints nothing (preserved XML, a table whose rows are
/// all deleted) has no line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyLine {
    /// The direct body index, as the rest of the facade counts them.
    pub body_index: usize,
    /// The first body index of the line: below `body_index` only for
    /// paragraphs that join, so a range naming any of them reads the line.
    pub first_index: usize,
    pub kind: BodyLineKind,
    /// The paragraph style id; `None` for a table, a content control or a
    /// paragraph with no style of its own.
    pub style: Option<String>,
    /// The accepted-view text.
    pub text: String,
}

/// Which body indexes to read. Every filter that is set applies: a search
/// inside a section inside a range.
#[derive(Debug, Clone, Default)]
pub struct TextSelect<'a> {
    /// First and last body index, inclusive; a last index past the end of
    /// the body is cut to it.
    pub range: Option<(usize, usize)>,
    /// The text of a heading: the heading and what it holds, down to the
    /// next heading of its level or higher. See [`Document::section_range`].
    pub section: Option<&'a str>,
    /// A literal text searched in the accepted text of each body index (the
    /// cells of a table included).
    pub grep: Option<&'a str>,
    /// Match [`Self::grep`] without regard to case.
    pub ignore_case: bool,
    /// Body indexes read around each match, merged when they touch.
    pub context: usize,
}

impl TextSelect<'_> {
    fn is_all(&self) -> bool {
        self.range.is_none() && self.section.is_none() && self.grep.is_none()
    }
}

/// The result of [`Document::select_text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSelection {
    /// The body indexes that range and section leave to search, inclusive;
    /// `None` for an empty body.
    pub region: Option<(usize, usize)>,
    /// The heading a section filter resolved to.
    pub section: Option<OutlineEntry>,
    /// The body indexes that match the search, in order.
    pub matches: Vec<usize>,
    /// The stretches of body indexes shown, inclusive, in order, apart from
    /// each other (touching ones are merged). The region itself without a
    /// search.
    pub groups: Vec<(usize, usize)>,
    /// The lines of those stretches.
    pub lines: Vec<BodyLine>,
}

/// One heading of the body, see [`Document::outline`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
    /// The direct body index of the paragraph, or of the block content
    /// control that wraps it.
    pub body_index: usize,
    /// The heading level, 1 to 9.
    pub level: u32,
    /// The paragraph style id.
    pub style: Option<String>,
    /// The accepted-view text, without any list number.
    pub text: String,
    /// The one-based physical page the heading starts on, when a layout was
    /// asked for and the heading takes room on a page; inside a block content
    /// control, the page of the heading's own paragraph.
    pub page: Option<usize>,
    /// The page number shown there, after section restarts.
    pub displayed_page: Option<usize>,
}

impl Document {
    /// The lines of the whole body, by body index: what [`Self::text`] prints
    /// for the main story, one entry per index that prints something.
    pub fn body_lines(&self) -> Vec<BodyLine> {
        let mut lines = Vec::new();
        let mut joined = String::new();
        let mut join_start = 0;
        let body = &self.document.body;
        for (index, content) in body.content.iter().enumerate() {
            let (kind, style, mut text) = match content {
                BodyContent::Paragraph(paragraph) => {
                    let text = ParagraphRef { inner: paragraph }.text();
                    if body.accepted_paragraph_joins_next(index) {
                        if joined.is_empty() {
                            join_start = index;
                        }
                        joined.push_str(&text);
                        continue;
                    }
                    let style = paragraph
                        .properties
                        .as_ref()
                        .and_then(|properties| properties.style_id.clone());
                    (BodyLineKind::Paragraph, style, text)
                }
                BodyContent::Table(table) => {
                    let mut text = String::new();
                    push_table_text(table, &mut text);
                    (BodyLineKind::Table, None, text)
                }
                BodyContent::ContentControl(control) => {
                    let mut text = String::new();
                    push_control_text(control, &mut text);
                    (BodyLineKind::ContentControl, None, text)
                }
                BodyContent::RawXml(_) => continue,
            };
            if kind != BodyLineKind::Paragraph {
                if !joined.is_empty() {
                    // A joined paragraph followed by a block: its own line.
                    lines.push(BodyLine {
                        body_index: index - 1,
                        first_index: join_start,
                        kind: BodyLineKind::Paragraph,
                        style: None,
                        text: std::mem::take(&mut joined),
                    });
                }
                // A table or control ends each of its lines with a newline.
                if text.is_empty() {
                    continue;
                }
                if text.ends_with('\n') {
                    text.pop();
                }
            }
            let first_index = if kind == BodyLineKind::Paragraph && !joined.is_empty() {
                text.insert_str(0, &std::mem::take(&mut joined));
                join_start
            } else {
                index
            };
            lines.push(BodyLine {
                body_index: index,
                first_index,
                kind,
                style,
                text,
            });
        }
        if !joined.is_empty() {
            // A joined paragraph at the very end of the body.
            lines.push(BodyLine {
                body_index: body.content.len() - 1,
                first_index: join_start,
                kind: BodyLineKind::Paragraph,
                style: None,
                text: joined,
            });
        }
        lines
    }

    /// The headings of the body, in order, with their body index, level and
    /// style, and no page; with, for a heading inside a block content
    /// control, the address of its paragraph.
    fn heading_entries(&self) -> Vec<(OutlineEntry, Option<*const u8>)> {
        let mut entries = Vec::new();
        let mut joined = String::new();
        for (index, content) in self.document.body.content.iter().enumerate() {
            let paragraphs = match content {
                BodyContent::Paragraph(paragraph) => vec![(
                    paragraph.as_ref(),
                    self.document.body.accepted_paragraph_joins_next(index),
                )],
                BodyContent::ContentControl(control) => {
                    let mut found = Vec::new();
                    joining_control_paragraphs(control, &mut found);
                    found
                }
                BodyContent::Table(_) | BodyContent::RawXml(_) => continue,
            };
            let in_control = matches!(content, BodyContent::ContentControl(_));
            for (paragraph, joins_next) in paragraphs {
                // Accepting a deleted mark joins the paragraph to the next
                // one, whose entry its text opens, as in the TOC.
                if joins_next {
                    joined.push_str(&paragraph.accepted_text());
                    continue;
                }
                let prefix = std::mem::take(&mut joined);
                let in_control =
                    in_control.then(|| super::nested_element_routes::address(paragraph));
                if let Some(level) = self.detect_heading_level_for_toc(paragraph) {
                    entries.push((
                        OutlineEntry {
                            body_index: index,
                            level,
                            style: paragraph
                                .properties
                                .as_ref()
                                .and_then(|properties| properties.style_id.clone()),
                            text: prefix + &paragraph.accepted_text(),
                            page: None,
                            displayed_page: None,
                        },
                        in_control,
                    ));
                }
            }
        }
        entries
    }

    /// The body indexes of a section: the heading whose text is `heading`
    /// and what it holds, down to the next heading of its level or higher
    /// (a smaller or equal level number) on a later body index, else to the
    /// end of the body. The heading is the paragraph, or block content
    /// control wrapping it, that [`Self::headings`] lists; the text is
    /// compared as it reads, exactly first and, when nothing matches, without
    /// regard to case. A text that matches no heading, or several, is
    /// refused with the candidate headings.
    pub fn section_range(&self, heading: &str) -> Result<(OutlineEntry, (usize, usize))> {
        let entries = self
            .heading_entries()
            .into_iter()
            .map(|(entry, _)| entry)
            .collect::<Vec<_>>();
        let exact: Vec<_> = entries.iter().filter(|e| e.text == heading).collect();
        let lower = heading.to_lowercase();
        let found: Vec<&OutlineEntry> = if exact.is_empty() {
            entries
                .iter()
                .filter(|e| e.text.to_lowercase() == lower)
                .collect()
        } else {
            exact
        };
        let list = |entries: &[&OutlineEntry]| {
            let mut shown = entries
                .iter()
                .take(20)
                .map(|e| format!("  [{} L{}] {}", e.body_index, e.level, e.text))
                .collect::<Vec<_>>()
                .join("\n");
            if entries.len() > 20 {
                shown.push_str(&format!("\n  ... and {} more", entries.len() - 20));
            }
            shown
        };
        let chosen = match found.as_slice() {
            [one] => *one,
            [] => {
                let near: Vec<&OutlineEntry> = entries
                    .iter()
                    .filter(|e| e.text.to_lowercase().contains(&lower))
                    .collect();
                let (what, candidates) = if near.is_empty() {
                    ("headings", entries.iter().collect::<Vec<_>>())
                } else {
                    ("headings that contain it", near)
                };
                return Err(Error::Other(format!(
                    "no heading is \"{heading}\"; {what}:\n{}",
                    list(&candidates)
                )));
            }
            several => {
                return Err(Error::Other(format!(
                    "{} headings are \"{heading}\", name one by --range:\n{}",
                    several.len(),
                    list(several)
                )));
            }
        };
        let end = entries
            .iter()
            .find(|e| e.body_index > chosen.body_index && e.level <= chosen.level)
            .map_or(self.document.body.content.len() - 1, |e| e.body_index - 1);
        Ok((chosen.clone(), (chosen.body_index, end)))
    }

    /// Select the lines of a part of the body, see [`TextSelect`].
    pub fn select_text(&self, select: &TextSelect<'_>) -> Result<TextSelection> {
        let count = self.document.body.content.len();
        let mut selection = TextSelection {
            region: None,
            section: None,
            matches: Vec::new(),
            groups: Vec::new(),
            lines: Vec::new(),
        };
        if count == 0 {
            return Ok(selection);
        }
        let last = count - 1;
        let (mut first, mut end) = (0, last);
        if let Some((from, to)) = select.range {
            if from > last {
                return Err(Error::Other(format!(
                    "range starts at body index {from}, the last body index is {last}"
                )));
            }
            if from > to {
                return Err(Error::Other(format!(
                    "range {from}-{to} ends before it starts"
                )));
            }
            (first, end) = (from, to.min(last));
        }
        if let Some(heading) = select.section {
            let (entry, (from, to)) = self.section_range(heading)?;
            first = first.max(from);
            end = end.min(to);
            selection.section = Some(entry);
        }
        if first > end {
            // The range and the section do not meet.
            return Ok(selection);
        }
        selection.region = Some((first, end));
        let mut lines = self.body_lines();
        lines.retain(|line| line.body_index >= first && line.first_index <= end);
        match select.grep {
            None => {
                selection.groups = vec![(first, end)];
                selection.lines = lines;
            }
            Some("") => return Err(Error::Other("the text to search is empty".to_owned())),
            Some(needle) => {
                let needle = if select.ignore_case {
                    needle.to_lowercase()
                } else {
                    needle.to_owned()
                };
                selection.matches = lines
                    .iter()
                    .filter(|line| {
                        if select.ignore_case {
                            line.text.to_lowercase().contains(&needle)
                        } else {
                            line.text.contains(&needle)
                        }
                    })
                    .map(|line| line.body_index)
                    .collect();
                for &hit in &selection.matches {
                    let from = hit.saturating_sub(select.context).max(first);
                    let to = hit.saturating_add(select.context).min(end);
                    match selection.groups.last_mut() {
                        Some((_, last_to)) if from <= last_to.saturating_add(1) => {
                            *last_to = (*last_to).max(to);
                        }
                        _ => selection.groups.push((from, to)),
                    }
                }
                lines.retain(|line| {
                    selection
                        .groups
                        .iter()
                        .any(|(from, to)| line.body_index >= *from && line.first_index <= *to)
                });
                selection.lines = lines;
            }
        }
        Ok(selection)
    }

    /// The headings of the body, each with its body index, level, style and,
    /// with `pages`, the page it starts on. The headings are those of
    /// [`Self::headings`] (a style named `heading N`, or an id `HeadingN`,
    /// in a body paragraph or a block content control; not in table cells).
    ///
    /// `select` keeps the headings inside a range or a section, or whose
    /// text contains a search (`context` is not used). `pages` lays the
    /// document out (deterministic bundled fonts, as [`Self::page_count`]
    /// and `inspect` do, the layout cache shared) and reads the first
    /// fragment of each heading's body index, or, inside a block content
    /// control, of the heading's own paragraph ([`Self::paragraph_pages`]);
    /// without it, no layout is made.
    pub fn outline(&self, select: &TextSelect<'_>, pages: bool) -> Result<Vec<OutlineEntry>> {
        let mut entries = self.heading_entries();
        if !select.is_all() {
            // The range and the section decide where; a search is then read
            // in the heading's own text, not in what else its index holds.
            let kept = self.select_text(&TextSelect {
                grep: None,
                context: 0,
                ..select.clone()
            })?;
            let needle = select.grep.map(|text| {
                if select.ignore_case {
                    text.to_lowercase()
                } else {
                    text.to_owned()
                }
            });
            entries.retain(|(entry, _)| {
                kept.groups
                    .iter()
                    .any(|(from, to)| (*from..=*to).contains(&entry.body_index))
                    && needle.as_ref().is_none_or(|needle| {
                        if select.ignore_case {
                            entry.text.to_lowercase().contains(needle)
                        } else {
                            entry.text.contains(needle)
                        }
                    })
            });
        }
        if select.grep == Some("") {
            return Err(Error::Other("the text to search is empty".to_owned()));
        }
        if pages && !entries.is_empty() {
            let layout = self.layout_deterministic()?;
            for (entry, in_control) in &mut entries {
                // A block control spans pages: its heading has the fragments
                // of its own paragraph, not the control's first one.
                let fragment = match in_control {
                    Some(paragraph) => self
                        .block_pages(&layout, *paragraph)
                        .and_then(|pages| pages.fragments.first().copied()),
                    None => layout
                        .body_layout_fragments(entry.body_index)
                        .and_then(|fragments| fragments.first())
                        .copied(),
                };
                entry.page = fragment.map(|fragment| fragment.physical_page);
                entry.displayed_page = fragment.map(|fragment| fragment.displayed_page);
            }
        }
        Ok(entries.into_iter().map(|(entry, _)| entry).collect())
    }
}

/// The paragraphs a block content control wraps, nested controls included,
/// each with whether accepting joins it to the next one.
fn joining_control_paragraphs<'a>(control: &'a CT_Sdt, found: &mut Vec<(&'a CT_P, bool)>) {
    for (index, item) in control.content.iter().enumerate() {
        match item {
            SdtContent::Paragraph(paragraph) => {
                found.push((paragraph, control.accepted_paragraph_joins_next(index)));
            }
            SdtContent::ContentControl(nested) => joining_control_paragraphs(nested, found),
            _ => {}
        }
    }
}
