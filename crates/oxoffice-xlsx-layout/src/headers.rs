//! Headers and footers: the `&` codes of `oddHeader` and its five kin,
//! parsed into three sections of lines of styled runs and drawn on every
//! page, over everything (a [`PageDecorator`]).
//!
//! What the export shows (`render-headers`): `&P` and `&N` count the pages of
//! the whole export, not of the sheet, and `firstPageNumber` does not move
//! them; the odd and even header follow that number, and the "first page" is
//! the export's first; the date is `M/D/YY` and the time `H:MM` (the short date and time of the
//! render's locale in another one); the text is
//! 14 points of line for Calibri 11 with its first baseline 10 below the
//! header margin, a footer's last baseline 4 above its margin. A header
//! taller than the margin sits on the body's top edge. What the PDFs leave
//! open is proposed, with its question (Q29).

use oxoffice_layout::{GlyphRun, Point, PositionedElement, Rect};
use oxoffice_numfmt::{DateSystem, DateTime, FormatOptions, Locale, NumberFormat};
use oxoffice_xlsx_oxml::page_setup::HeaderFooter;

use crate::items::Services;
use crate::paginate::{PageDecorator, PageInfo};

/// A date and time, as the header prints them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrintDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

/// Reads `2026-11-28`, `2026-11-28T15:27` or `2026-11-28T15:27:03Z`; a zone is
/// ignored (the date the file says).
pub fn parse_date(text: &str) -> Option<PrintDate> {
    let text = text.trim();
    let (date, time) = match text.split_once(['T', ' ']) {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (hour, minute) = match time {
        None => (0, 0),
        Some(time) => {
            let mut parts = time
                .trim_end_matches('Z')
                .split(['+', '-'])
                .next()?
                .split(':');
            let hour: u32 = parts.next()?.parse().ok()?;
            let minute: u32 = parts.next().unwrap_or("0").parse().ok()?;
            if hour > 23 || minute > 59 {
                return None;
            }
            (hour, minute)
        }
    };
    Some(PrintDate {
        year,
        month,
        day,
        hour,
        minute,
    })
}

/// What `&D` prints: `M/D/YY` in en-US, else the locale's short date.
fn short_date(date: PrintDate, locale: Locale) -> String {
    let en_us = || {
        format!(
            "{}/{}/{}",
            date.month,
            date.day,
            two((date.year.rem_euclid(100)) as u32)
        )
    };
    if locale == Locale::EnUs {
        return en_us();
    }
    let datetime = DateTime {
        year: date.year,
        month: date.month,
        day: date.day,
        hour: 0,
        minute: 0,
        second: 0,
        millisecond: 0,
    };
    let (Some(serial), Ok(format)) = (
        DateSystem::Date1900.to_serial(datetime),
        NumberFormat::parse(locale.short_date()),
    ) else {
        return en_us();
    };
    format
        .format_number(serial, &FormatOptions::default().with_locale(locale))
        .text
}

/// What `&T` prints: `H:MM`, with the hour on two digits where the locale's
/// short time has them.
fn short_time(date: PrintDate, locale: Locale) -> String {
    let hour = if locale.short_time().starts_with("hh") {
        two(date.hour)
    } else {
        date.hour.to_string()
    };
    format!("{hour}:{}", two(date.minute))
}

/// The style of a run of a header.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunStyle {
    pub font: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub underline: u8,
    pub strike: bool,
    pub superscript: bool,
    pub subscript: bool,
    pub size: Option<f64>,
    pub color: Option<String>,
}

/// A run of text of one style.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: RunStyle,
}

/// What a header or footer holds: left, centre and right, each a list of
/// lines of runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sections {
    pub left: Vec<Vec<Run>>,
    pub center: Vec<Vec<Run>>,
    pub right: Vec<Vec<Run>>,
}

/// What the codes of a page read.
pub struct PageFacts<'a> {
    pub page: usize,
    pub pages: usize,
    pub sheet: &'a str,
    pub date: Option<PrintDate>,
    pub file: Option<&'a str>,
    pub folder: Option<&'a str>,
    /// The locale `&D` and `&T` are printed in.
    pub locale: Locale,
}

/// What parsing found that cannot be drawn.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Unsupported {
    /// A style code (bold, a size, a colour...) is in the string: the export
    /// puts the baseline of such a header one point higher.
    pub styled: bool,
    pub picture: bool,
    pub date: bool,
    pub file: bool,
    pub folder: bool,
}

fn two(number: u32) -> String {
    format!("{number:02}")
}

/// Parses a header or footer string for one page.
pub fn parse(text: &str, facts: &PageFacts<'_>, unsupported: &mut Unsupported) -> Sections {
    let chars: Vec<char> = text.chars().collect();
    let mut sections = Sections::default();
    let mut current = 'C';
    let mut style = RunStyle::default();
    let mut buffer = String::new();
    let mut lines: [Vec<Vec<Run>>; 3] = [vec![vec![]], vec![vec![]], vec![vec![]]];
    let index = |section: char| match section {
        'L' => 0,
        'R' => 2,
        _ => 1,
    };
    let flush =
        |buffer: &mut String, style: &RunStyle, lines: &mut [Vec<Vec<Run>>; 3], section: char| {
            if buffer.is_empty() {
                return;
            }
            let line = lines[index(section)]
                .last_mut()
                .expect("a section has a line");
            line.push(Run {
                text: std::mem::take(buffer),
                style: style.clone(),
            });
        };
    let mut at = 0;
    while at < chars.len() {
        let character = chars[at];
        at += 1;
        if character == '\n' || character == '\r' {
            if character == '\n' {
                flush(&mut buffer, &style, &mut lines, current);
                lines[index(current)].push(vec![]);
            }
            continue;
        }
        if character != '&' {
            buffer.push(character);
            continue;
        }
        let Some(&code) = chars.get(at) else {
            break;
        };
        at += 1;
        match code {
            '&' => buffer.push('&'),
            'L' | 'C' | 'R' => {
                flush(&mut buffer, &style, &mut lines, current);
                current = code;
            }
            'P' | 'N' => {
                let base = if code == 'P' { facts.page } else { facts.pages } as i64;
                let mut value = base;
                if code == 'P'
                    && let Some(&sign @ ('+' | '-')) = chars.get(at)
                {
                    let digits: String = chars[at + 1..]
                        .iter()
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    if let Ok(delta) = digits.parse::<i64>() {
                        value += if sign == '+' { delta } else { -delta };
                        at += 1 + digits.len();
                    }
                }
                buffer.push_str(&value.to_string());
            }
            'D' => match facts.date {
                Some(date) => buffer.push_str(&short_date(date, facts.locale)),
                None => unsupported.date = true,
            },
            'T' => match facts.date {
                Some(date) => buffer.push_str(&short_time(date, facts.locale)),
                None => unsupported.date = true,
            },
            'F' => match facts.file {
                Some(file) => buffer.push_str(file),
                None => unsupported.file = true,
            },
            'Z' => match facts.folder {
                Some(folder) => buffer.push_str(folder),
                None => unsupported.folder = true,
            },
            'A' => buffer.push_str(facts.sheet),
            'G' => unsupported.picture = true,
            'B' | 'I' | 'U' | 'E' | 'S' | 'X' | 'Y' => {
                unsupported.styled = true;
                flush(&mut buffer, &style, &mut lines, current);
                match code {
                    'B' => style.bold = !style.bold,
                    'I' => style.italic = !style.italic,
                    'U' => style.underline = if style.underline == 1 { 0 } else { 1 },
                    'E' => style.underline = if style.underline == 2 { 0 } else { 2 },
                    'S' => style.strike = !style.strike,
                    'X' => {
                        style.superscript = !style.superscript;
                        style.subscript = false;
                    }
                    _ => {
                        style.subscript = !style.subscript;
                        style.superscript = false;
                    }
                }
            }
            '"' => {
                flush(&mut buffer, &style, &mut lines, current);
                let mut spec = String::new();
                while at < chars.len() && chars[at] != '"' {
                    spec.push(chars[at]);
                    at += 1;
                }
                at += 1;
                let (family, face) = spec.split_once(',').unwrap_or((&spec, ""));
                if !family.is_empty() && family != "-" {
                    style.font = Some(family.trim().to_owned());
                }
                let face = face.to_ascii_lowercase();
                style.bold = face.contains("bold");
                style.italic = face.contains("italic");
            }
            'K' => {
                unsupported.styled = true;
                flush(&mut buffer, &style, &mut lines, current);
                let hex: String = chars[at..].iter().take(6).collect();
                if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    style.color = Some(hex.to_ascii_uppercase());
                    at += 6;
                }
            }
            digit if digit.is_ascii_digit() => {
                unsupported.styled = true;
                flush(&mut buffer, &style, &mut lines, current);
                let mut size = String::from(digit);
                if let Some(next) = chars.get(at).filter(|c| c.is_ascii_digit()) {
                    size.push(*next);
                    at += 1;
                }
                style.size = size.parse().ok().filter(|size| *size > 0.0);
            }
            _ => {}
        }
    }
    flush(&mut buffer, &style, &mut lines, current);
    let [left, center, right] = lines;
    sections.left = left;
    sections.center = center;
    sections.right = right;
    sections
}

/// The string a page prints for its header or footer, by the settings of the
/// sheet and the page's number in the export.
fn pick(setup: &HeaderFooter, number: usize, header: bool) -> Option<&str> {
    let (odd, even, first) = if header {
        (&setup.odd_header, &setup.even_header, &setup.first_header)
    } else {
        (&setup.odd_footer, &setup.even_footer, &setup.first_footer)
    };
    let chosen = if setup.different_first && number == 1 {
        first
    } else if setup.different_odd_even && number.is_multiple_of(2) {
        even
    } else {
        odd
    };
    chosen.as_deref().filter(|text| !text.is_empty())
}

struct Laid {
    run: Run,
    family: String,
    /// The size drawn, and the size before the document's scale.
    size: f64,
    base: f64,
    width: f64,
    font_id: oxoffice_layout::FontId,
    shaped: oxoffice_layout::ShapedText,
}

/// The header and footer of every page.
pub struct HeaderFooterDecorator;

impl HeaderFooterDecorator {
    #[allow(clippy::too_many_arguments)]
    fn draw(
        info: &PageInfo<'_>,
        services: &mut Services<'_, '_>,
        sections: &Sections,
        header: bool,
        styled: bool,
        out: &mut Vec<PositionedElement>,
    ) {
        let setup = &info.view.input.page_setup;
        let scale = if setup.header_footer.scale_with_doc {
            info.plan.scale
        } else {
            1.0
        };
        let (left_edge, right_edge) = if setup.header_footer.align_with_margins {
            (info.page.left, info.page.left + info.page.printable_width)
        } else {
            (50.0, info.page.width - 50.0)
        };
        let margins = setup.margins;
        let margin = if header {
            margins.map_or(0.3, |m| m.header)
        } else {
            margins.map_or(0.3, |m| m.footer)
        };
        let edge = (margin * 72.0).round();
        let normal = &info.view.normal.font;
        let default_family = normal.name.clone().unwrap_or_else(|| "Calibri".into());
        let default_size = normal.size.unwrap_or(11.0);
        let placed = [
            (&sections.left, 'L'),
            (&sections.center, 'C'),
            (&sections.right, 'R'),
        ];
        for (lines, side) in placed {
            let multi = lines.len() > 1;
            // Shape every run of every line.
            let mut laid_lines: Vec<(Vec<Laid>, f64, f64, f64)> = Vec::new();
            for line in lines {
                let mut laid: Vec<Laid> = Vec::new();
                for run in line {
                    let family = run
                        .style
                        .font
                        .clone()
                        .unwrap_or_else(|| default_family.clone());
                    let mut size = run.style.size.unwrap_or(default_size);
                    if run.style.superscript || run.style.subscript {
                        size = (size * 0.64).round();
                    }
                    // Excel puts the glyphs of a text at whole points of the size
                    // the text has before the document's scale, and the scale
                    // then shrinks the page (`render-headers`: Calibri 6.6 at
                    // 60 % advances by multiples of 0.6): the advances are
                    // rounded at that size, never at the scaled one, where a
                    // whole point is the width of a letter or of a space.
                    let drawn_size = (size * scale * 100.0).round() / 100.0;
                    let fonts = services.metrics.fonts();
                    let Ok(font_id) = fonts.resolve_font_for_text(
                        Some(&family),
                        run.style.bold,
                        run.style.italic,
                        &run.text,
                    ) else {
                        services
                            .diagnostics
                            .push(format!("no font could be found for {family}"));
                        continue;
                    };
                    let Ok(mut shaped) =
                        fonts.shape_text_with_kerning(font_id, &run.text, size, false)
                    else {
                        continue;
                    };
                    for advance in &mut shaped.advances {
                        *advance = advance.round() * scale;
                    }
                    shaped.width = shaped.advances.iter().sum();
                    laid.push(Laid {
                        run: run.clone(),
                        family,
                        size: drawn_size,
                        base: size,
                        width: shaped.width,
                        font_id,
                        shaped,
                    });
                }
                let width: f64 = laid.iter().map(|l| l.width).sum();
                let tallest = laid
                    .iter()
                    .max_by(|a, b| a.size.total_cmp(&b.size))
                    .map(|l| {
                        (
                            l.family.clone(),
                            l.base,
                            l.run.style.bold,
                            l.run.style.italic,
                        )
                    });
                // A line's height and the rise of its baseline are those of the
                // size the text has before the scale, scaled with it: a size
                // the document's scale makes (Calibri 2.2) is in no table.
                let (family, size, bold, italic) =
                    tallest.unwrap_or((default_family.clone(), default_size, false, false));
                let pitch = services.metrics.line_height(&family, size, bold, italic) * scale;
                let rise =
                    (services.metrics.baseline_rise(&family, size, bold, italic) + 1.0) * scale;
                laid_lines.push((laid, width, pitch, rise));
            }
            if laid_lines.iter().all(|(laid, ..)| laid.is_empty()) {
                continue;
            }
            let count = laid_lines.len() as f64;
            let total: f64 = laid_lines.iter().map(|(_, _, pitch, _)| pitch).sum();
            let mut top = if header {
                edge
            } else {
                info.page.height - edge - total
            };
            let mut baselines = Vec::new();
            for (_, _, pitch, rise) in &laid_lines {
                // A line's baseline sits `rise` above its bottom; the export
                // draws the lines of a section one point off a single line's.
                let nudge = scale
                    * if multi {
                        if header { -1.0 } else { 1.0 }
                    } else if header && styled {
                        -1.0
                    } else {
                        0.0
                    };
                baselines.push(top + pitch - rise + nudge);
                top += pitch;
            }
            if header && count == 1.0 {
                // A header taller than the margin sits on the body's top edge.
                let bottom = edge + total;
                if bottom >= info.page.top {
                    baselines[0] = info.page.top;
                }
            }
            for ((laid, width, _, _), baseline) in laid_lines.into_iter().zip(baselines) {
                // Where a section starts is worked out in whole points before the
                // scale, as the glyphs are (`render-headers`: Left at 60 % starts at
                // 108.6 = 181 * 0.6 from a margin of 108, Right at 489.0 = 815 * 0.6,
                // Centre at 297.0 = 495 * 0.6; unscaled, Left starts at 51 from 50.4).
                // A whole point that the division leaves a hair short is that point.
                let whole = |points: f64| (points + 1e-9).floor();
                let units = (width / scale).round();
                // A plain line starts one point in; one with a style code or a line
                // feed (several lines) starts on the whole point (`render-headers`).
                let plain = if multi || styled { 0.0 } else { 1.0 };
                let start = match side {
                    'L' => (whole(left_edge / scale) + plain) * scale,
                    'R' => whole(right_edge / scale - 1.0 - units) * scale,
                    _ => ((left_edge + right_edge) / 2.0 / scale - units / 2.0).round() * scale,
                };
                let mut x = start;
                for part in laid {
                    let size = part.size;
                    let color = part.run.style.color.as_deref().map_or(
                        oxoffice_layout::Color::BLACK,
                        oxoffice_layout::Color::from_hex,
                    );
                    let rise = scale
                        * if part.run.style.superscript {
                            -(part.base * 0.43).round()
                        } else if part.run.style.subscript {
                            (part.base * 0.57).round()
                        } else {
                            0.0
                        };
                    let y = baseline + rise;
                    out.push(PositionedElement::Text(GlyphRun {
                        origin: Point { x, y },
                        font_id: part.font_id,
                        font_size: size,
                        glyph_ids: part.shaped.glyph_ids.clone(),
                        advances: part.shaped.advances.clone(),
                        text: part.run.text.clone(),
                        source: None,
                        color,
                        bold: part.run.style.bold,
                        italic: part.run.style.italic,
                        field_kind: None,
                        field_source: None,
                        note: None,
                        note_reference_source: None,
                        tab_aligned: None,
                    }));
                    // A line runs under the text without its spaces at the ends.
                    let text = &part.run.text;
                    let lead = text.len() - text.trim_start().len();
                    let trail = text.len() - text.trim_end().len();
                    let advance = |range: std::ops::Range<usize>| -> f64 {
                        part.shaped
                            .advances
                            .get(range)
                            .map_or(0.0, |a| a.iter().sum())
                    };
                    let count = part.shaped.advances.len();
                    let from = advance(0..lead.min(count));
                    let upto = part.width - advance(count.saturating_sub(trail)..count);
                    let mut line = |dy: f64| {
                        out.push(PositionedElement::FilledRect {
                            rect: Rect {
                                x: x + from,
                                y: y + dy,
                                width: (upto - from).max(0.0) + 1.0,
                                height: 1.0,
                            },
                            color,
                        });
                    };
                    match part.run.style.underline {
                        1 => line(1.0),
                        2 => {
                            line(0.0);
                            line(2.0);
                        }
                        _ => {}
                    }
                    if part.run.style.strike {
                        line(-(part.base * 0.3).round() * scale);
                    }
                    x += part.width;
                }
            }
        }
    }
}

impl PageDecorator for HeaderFooterDecorator {
    fn decorate(
        &mut self,
        info: &PageInfo<'_>,
        services: &mut Services<'_, '_>,
        out: &mut Vec<PositionedElement>,
    ) {
        let setup = &info.view.input.page_setup.header_footer;
        let date = info.workbook.date.as_deref().and_then(parse_date);
        let facts = PageFacts {
            page: info.number,
            pages: info.total_pages,
            sheet: info.sheet_name,
            date,
            file: info.workbook.file_name.as_deref(),
            folder: info.workbook.file_folder.as_deref(),
            locale: info.workbook.locale,
        };
        let mut unsupported = Unsupported::default();
        for header in [true, false] {
            let Some(text) = pick(setup, info.number, header) else {
                continue;
            };
            let mut found = Unsupported::default();
            let sections = parse(text, &facts, &mut found);
            Self::draw(info, services, &sections, header, found.styled, out);
            unsupported.picture |= found.picture;
            unsupported.date |= found.date;
            unsupported.file |= found.file;
            unsupported.folder |= found.folder;
        }
        let sheet = info.sheet_name;
        if unsupported.picture {
            services.diagnostics.push(format!(
                "sheet {sheet}: a picture in a header or footer (&G) is not drawn"
            ));
        }
        if unsupported.date {
            services.diagnostics.push(
                "header and footer: &D and &T print nothing, the workbook has no modified date and no date was given (CLI --date, Python date=)",
            );
        }
        if unsupported.file {
            services.diagnostics.push(
                "header and footer: &F prints nothing, the workbook was not opened from a path",
            );
        }
        if unsupported.folder {
            services.diagnostics.push(
                "header and footer: &Z prints nothing, the workbook was not opened from a path",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(date: Option<PrintDate>) -> PageFacts<'static> {
        PageFacts {
            page: 3,
            pages: 33,
            sheet: "Codes",
            date,
            file: Some("book.xlsx"),
            folder: Some("/data/"),
            locale: Locale::default(),
        }
    }

    fn text(lines: &[Vec<Run>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| line.iter().map(|run| run.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn the_codes_become_text_in_their_sections() {
        let date = parse_date("2026-11-28T15:27:03Z");
        let mut unsupported = Unsupported::default();
        let sections = parse("&L&F &Z&C&A&R&D &T", &facts(date), &mut unsupported);
        assert_eq!(text(&sections.left), ["book.xlsx /data/"]);
        assert_eq!(text(&sections.center), ["Codes"]);
        assert_eq!(text(&sections.right), ["11/28/26 15:27"]);
        let sections = parse(
            "&LPage &P of &N&C&P+1 &P-1&R&&literal",
            &facts(None),
            &mut unsupported,
        );
        assert_eq!(text(&sections.left), ["Page 3 of 33"]);
        assert_eq!(text(&sections.center), ["4 2"]);
        assert_eq!(text(&sections.right), ["&literal"]);
        assert!(!unsupported.date);
    }

    #[test]
    fn toggles_fonts_sizes_colours_and_line_feeds_split_runs() {
        let mut unsupported = Unsupported::default();
        let sections = parse(
            "&L&BBold&B &IItalic&C&\"Arial,Bold Italic\"&14&KFF0000Big\nnext&R&G&XUp",
            &facts(None),
            &mut unsupported,
        );
        let left = &sections.left[0];
        assert!(left[0].style.bold && !left[1].style.bold && left[2].style.italic);
        let center = &sections.center;
        assert_eq!(text(center), ["Big", "next"]);
        let big = &center[0][0].style;
        assert_eq!(big.font.as_deref(), Some("Arial"));
        assert!(big.bold && big.italic);
        assert_eq!(big.size, Some(14.0));
        assert_eq!(big.color.as_deref(), Some("FF0000"));
        assert!(sections.right[0][0].style.superscript);
        assert!(unsupported.picture);
    }

    #[test]
    fn the_first_page_odd_and_even_follow_the_number_in_the_export() {
        let setup = HeaderFooter {
            odd_header: Some("odd".into()),
            even_header: Some("even".into()),
            first_header: Some("first".into()),
            different_odd_even: true,
            different_first: true,
            ..HeaderFooter::default()
        };
        assert_eq!(pick(&setup, 1, true), Some("first"));
        assert_eq!(pick(&setup, 2, true), Some("even"));
        assert_eq!(pick(&setup, 25, true), Some("odd"));
        assert_eq!(pick(&setup, 2, false), None);
    }

    #[test]
    fn a_date_reads_iso_forms_and_refuses_others() {
        assert_eq!(parse_date("2026-11-28").unwrap().day, 28);
        assert_eq!(parse_date("2026-11-28T09:05:00+01:00").unwrap().minute, 5);
        assert!(parse_date("28/11/2026").is_none());
        assert!(parse_date("2026-13-01").is_none());
    }

    use crate::input::{CellInput, SheetInput, ValueKind, WorkbookInput};
    use oxoffice_layout::PositionedElement;
    use oxoffice_xlsx_oxml::page_setup::{PageMargins, PageSetup};
    use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;
    use std::sync::Arc;

    /// A one-cell sheet with `header` for its odd header and `footer`.
    fn laid(
        header: &str,
        footer: &str,
        margins: Option<PageMargins>,
        date: Option<&str>,
    ) -> oxoffice_layout::LayoutResult {
        let setup = PageSetup {
            margins,
            ..PageSetup::default()
        };
        laid_on(setup, header, footer, date)
    }

    fn laid_on(
        mut setup: PageSetup,
        header: &str,
        footer: &str,
        date: Option<&str>,
    ) -> oxoffice_layout::LayoutResult {
        let mut style = ResolvedStyle::default();
        style.font.name = Some("Calibri".into());
        style.font.size = Some(11.0);
        let style = Arc::new(style);
        setup.header_footer.odd_header = Some(header.to_owned());
        setup.header_footer.odd_footer = Some(footer.to_owned());
        let sheet = SheetInput {
            name: "S".into(),
            page_setup: setup,
            cells: vec![CellInput {
                row: 0,
                column: 0,
                text: "x".into(),
                kind: ValueKind::Text,
                style: Arc::clone(&style),
                stale: false,
                ..CellInput::default()
            }],
            ..SheetInput::default()
        };
        let input = WorkbookInput {
            sheets: vec![sheet],
            normal: style,
            date: date.map(str::to_owned),
            ..WorkbookInput::default()
        };
        let mut fonts = oxoffice_layout::FontManager::new_deterministic().unwrap();
        crate::layout(&input, &mut fonts).unwrap()
    }

    fn baselines(layout: &oxoffice_layout::LayoutResult, text: &str) -> Vec<f64> {
        layout.pages[0]
            .elements
            .iter()
            .filter_map(|element| match element {
                PositionedElement::Text(run) if run.text == text => Some(run.origin.y),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_header_taller_than_its_margin_sits_on_the_top_edge_of_the_body() {
        // A 24-point line from a header margin of 0.1 inch does not fit over a
        // body that starts at 0.5 inch: its baseline is the body's top, 36.
        let margins = |header: f64| {
            Some(PageMargins {
                left: 0.7,
                right: 0.7,
                top: 0.5,
                bottom: 0.5,
                header,
                footer: 0.3,
            })
        };
        let tall = laid("&24Big", "", margins(0.1), None);
        assert_eq!(baselines(&tall, "Big"), [36.0]);
        // A line that fits over the body is on its own baseline.
        let small = laid("&11Small", "", margins(0.1), None);
        let at = baselines(&small, "Small")[0];
        assert!(at < 36.0, "{at}");
    }

    #[test]
    fn a_date_code_with_no_date_prints_nothing_and_says_so() {
        let messages = |layout: &oxoffice_layout::LayoutResult| -> Vec<String> {
            layout
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect()
        };
        for code in ["&D", "&T"] {
            let layout = laid(&format!("&L{code}"), "", None, None);
            assert!(
                messages(&layout)
                    .iter()
                    .any(|m| m.contains("&D and &T print nothing")),
                "{code}"
            );
            let dated = laid(&format!("&L{code}"), "", None, Some("2027-03-04T08:09"));
            assert!(!messages(&dated).iter().any(|m| m.contains("print nothing")));
        }
        let dated = laid("&L&D &T", "", None, Some("2027-03-04T08:09"));
        assert_eq!(baselines(&dated, "3/4/27 8:09").len(), 1);
    }

    /// A header or footer that the document's scale shrinks keeps the advances of the size
    /// it has before the scale (whole points, then scaled: Excel's export of Calibri 6.6 at
    /// 60 % moves by multiples of 0.6), so its spaces keep their width, and no line height
    /// is looked up for a size the scale made.
    #[test]
    fn a_scaled_header_keeps_its_spaces_and_asks_for_no_line_height() {
        for percent in [100, 60, 20, 10] {
            let scale = f64::from(percent) / 100.0;
            let setup = PageSetup {
                scale: percent,
                ..PageSetup::default()
            };
            let layout = laid_on(setup, "&LQuarterly budget report", "&CPage &P", None);
            let run = layout.pages[0]
                .elements
                .iter()
                .find_map(|element| match element {
                    PositionedElement::Text(run) if run.text == "Quarterly budget report" => {
                        Some(run)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{percent} %: the header is drawn"));
            assert_eq!(run.font_size, (11.0 * scale * 100.0_f64).round() / 100.0);
            for (character, advance) in run.text.chars().zip(&run.advances) {
                let points = advance / scale;
                assert!(
                    (points - points.round()).abs() < 1e-6,
                    "{percent} %: {character:?} advances {advance}"
                );
                assert!(
                    character != ' ' || points >= 2.0,
                    "{percent} %: a space advances {advance}"
                );
            }
            assert!(
                !layout
                    .diagnostics
                    .iter()
                    .any(|d| d.message.contains("line height")),
                "{percent} %: {:?}",
                layout.diagnostics
            );
        }
    }

    /// A header or footer is placed on whole points before the scale, then scaled (Excel's
    /// export of `render-headers`: Right at 60 % starts at 815 * 0.6): the start of each
    /// section, the line pitch, the baseline rise, the one point nudge of a section of
    /// several lines and the lift of a superscript all shrink with it.
    #[test]
    fn a_scaled_header_is_placed_on_whole_points_before_the_scale() {
        // Per cent, then: Left, Centre and Right of a plain header, its baseline; the two
        // lines of a footer on the left (start, first baseline, pitch); the lift of a
        // superscript.
        let rows = [
            (100, [51.0, 291.0, 537.0, 32.0], [50.0, 753.0, 14.0], -3.0),
            (60, [50.4, 297.0, 546.6, 28.0], [49.8, 759.8, 8.4], -1.8),
            (20, [50.2, 303.0, 557.0, 24.0], [50.0, 766.6, 2.8], -0.6),
        ];
        for (percent, header, footer, lift) in rows {
            let setup = PageSetup {
                scale: percent,
                ..PageSetup::default()
            };
            let layout = laid_on(setup, "&LLeft&CCentre&RRight", "&LTwo\nlines&CA&X2&X", None);
            let at = |text: &str| -> (f64, f64) {
                layout.pages[0]
                    .elements
                    .iter()
                    .find_map(|element| match element {
                        PositionedElement::Text(run) if run.text == text => {
                            Some((run.origin.x, run.origin.y))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{percent} %: {text:?} is drawn"))
            };
            let close = |name: &str, got: f64, want: f64| {
                assert!(
                    (got - want).abs() < 1e-6,
                    "{percent} %: {name} {got}, not {want}"
                );
            };
            close("Left", at("Left").0, header[0]);
            close("Centre", at("Centre").0, header[1]);
            close("Right", at("Right").0, header[2]);
            close("header baseline", at("Left").1, header[3]);
            close("footer start", at("Two").0, footer[0]);
            close("footer baseline", at("Two").1, footer[1]);
            close("footer pitch", at("lines").1 - at("Two").1, footer[2]);
            close("superscript", at("2").1 - at("A").1, lift);
        }
    }
}
