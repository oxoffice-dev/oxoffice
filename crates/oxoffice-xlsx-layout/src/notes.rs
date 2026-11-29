//! The notes of a sheet on pages of their own, after the sheet's:
//! `pageSetup cellComments="atEnd"`.
//!
//! Each note is a block, `Cell: A1`, then `Comment: <author>:` and its text
//! (`Comment: ` alone when the file names no author), then one `Reply:` line
//! with the same shape for each reply of a thread; a blank line sits between
//! blocks. The text is in the workbook's Normal font, wrapped to the
//! printable width, on the sheet's own paper and margins, with its headers
//! and footers. Proposed from what Excel and LibreOffice print: no Excel
//! export with notes at the end has been read (the render spec lists it).

use oxoffice_layout::{GlyphRun, Point, PositionedElement};
use oxoffice_xlsx_oxml::CellRef;
use oxoffice_xlsx_oxml::resolved_style::{Font, ResolvedStyle};

use crate::cell_text::{Line, line_of, lines, shape};
use crate::input::NoteInput;
use crate::items::Diagnostics;
use crate::metrics::Metrics;
use crate::paginate::PageBox;

/// What a page of notes is made of.
enum Row {
    Blank,
    Text(Line),
}

/// The lines a comment prints: its label and author, then its text. Excel
/// writes the author's name as the first line of a note it makes, which is
/// not said twice.
fn comment_lines(label: &str, author: Option<&str>, text: &str) -> Vec<String> {
    let text = text
        .replace("\r\n", "\n")
        .replace(['\r', '\t'], " ")
        .trim_end_matches('\n')
        .to_owned();
    let mut body: Vec<String> = if text.trim().is_empty() {
        Vec::new()
    } else {
        text.split('\n').map(str::to_owned).collect()
    };
    let author = author.filter(|name| !name.is_empty());
    let head = match author {
        Some(name) => {
            if body
                .first()
                .is_some_and(|first| first.trim().trim_end_matches(':').trim_end() == name)
            {
                body.remove(0);
            }
            format!("{label}: {name}:")
        }
        None => format!("{label}:"),
    };
    std::iter::once(head).chain(body).collect()
}

/// The lines of one note, its cell first.
fn note_lines(note: &NoteInput) -> Vec<String> {
    let mut all = vec![format!("Cell: {}", CellRef::new(note.row, note.column))];
    all.extend(comment_lines("Comment", note.author.as_deref(), &note.text));
    for (author, text) in &note.replies {
        all.extend(comment_lines("Reply", author.as_deref(), text));
    }
    all
}

/// The pages that list `notes`, as the elements of each in paper
/// coordinates; at most `room` pages are made (the caller refuses a render
/// with more).
pub(crate) fn pages(
    notes: &[&NoteInput],
    page: &PageBox,
    normal: &ResolvedStyle,
    metrics: &mut Metrics<'_>,
    diagnostics: &mut Diagnostics,
    room: usize,
) -> Vec<Vec<PositionedElement>> {
    let font = Font::default();
    let pitch = line_of(metrics, normal, &font);
    let mut rows: Vec<Row> = Vec::new();
    for (index, note) in notes.iter().enumerate() {
        if index > 0 {
            rows.push(Row::Blank);
        }
        for text in note_lines(note) {
            if text.is_empty() {
                rows.push(Row::Blank);
                continue;
            }
            let Some(piece) = shape(metrics, normal, &font, None, &text, diagnostics) else {
                continue;
            };
            rows.extend(
                lines(&[piece], page.printable_width, true)
                    .into_iter()
                    .map(Row::Text),
            );
        }
    }
    let bottom = page.top + page.printable_height;
    let mut pages: Vec<Vec<PositionedElement>> = Vec::new();
    let mut elements: Vec<PositionedElement> = Vec::new();
    let mut y = page.top;
    for row in rows {
        let height = match &row {
            Row::Blank => pitch,
            Row::Text(line) => line.height,
        };
        if y + height > bottom && y > page.top {
            pages.push(std::mem::take(&mut elements));
            if pages.len() > room {
                return pages;
            }
            y = page.top;
            // A blank line does not start a page.
            if matches!(row, Row::Blank) {
                continue;
            }
        }
        if let Row::Text(line) = row {
            let baseline = y + line.height - line.descent;
            let mut x = page.left;
            for piece in &line.pieces {
                if piece.chars.is_empty() {
                    continue;
                }
                elements.push(PositionedElement::Text(GlyphRun {
                    origin: Point { x, y: baseline },
                    font_id: piece.font_id,
                    font_size: piece.size,
                    glyph_ids: piece.glyphs.clone(),
                    advances: piece.advances.clone(),
                    text: piece.text(),
                    source: None,
                    color: piece.color,
                    bold: piece.bold,
                    italic: piece.italic,
                    field_kind: None,
                    field_source: None,
                    note: None,
                    note_reference_source: None,
                    tab_aligned: None,
                }));
                x += piece.width();
            }
        }
        y += height;
    }
    if !elements.is_empty() {
        pages.push(elements);
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_prints_its_label_and_author_then_its_text() {
        let cases: [(&str, Option<&str>, &str, &[&str]); 6] = [
            (
                "Comment",
                Some("Ana"),
                "one\ntwo",
                &["Comment: Ana:", "one", "two"],
            ),
            ("Comment", None, "one", &["Comment:", "one"]),
            ("Comment", Some(""), "one", &["Comment:", "one"]),
            // Excel's own notes start with the author's name: said once.
            (
                "Comment",
                Some("Ana"),
                "Ana:\nchecked",
                &["Comment: Ana:", "checked"],
            ),
            (
                "Reply",
                Some("Bo"),
                "ok\r\n\r\nthanks\n",
                &["Reply: Bo:", "ok", "", "thanks"],
            ),
            ("Comment", Some("Ana"), "", &["Comment: Ana:"]),
        ];
        for (label, author, text, expected) in cases {
            assert_eq!(comment_lines(label, author, text), expected, "{text:?}");
        }
    }
}
