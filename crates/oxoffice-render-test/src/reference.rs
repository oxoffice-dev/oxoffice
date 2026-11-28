//! A workbook's PDF against the PDF Excel exported from the same file
//! (`tests/render/references/excel/<producer>/<name>.pdf`, listed by
//! `tests/render/references.toml`): the pages and their sizes, the grid of
//! rules and fills, and the words, page by page.

use std::path::PathBuf;

use lopdf::Object;
use lopdf::content::Content;

use crate::checks::{Check, Finding, render_root};
use crate::pdf::{IDENTITY, Pdf, matrix, multiply};

/// How far two edges of the grid may be apart, in points.
pub const GRID_TOLERANCE: f64 = 0.5;

/// The reference PDF of a corpus workbook (`authored/review.xlsx`).
pub fn reference_path(corpus_path: &str) -> PathBuf {
    render_root()
        .join("references/excel")
        .join(format!("{}.pdf", corpus_path.trim_end_matches(".xlsx")))
}

/// The edges of everything a page fills or strokes, as the sorted distinct x
/// and y, in points from the top-left corner. A border is a filled rectangle
/// in Excel's export and the fill of a cell another: the grid is every edge
/// of those rectangles, so widths, heights, merges, breaks and the scale of a
/// page show in it without a glyph being compared.
pub fn grid(pdf: &Pdf, page: usize) -> (Vec<f64>, Vec<f64>) {
    let height = pdf.page_size(page).1;
    let content = pdf.doc.get_page_content(pdf.page_ids()[page]);
    let operations = Content::decode(&content)
        .expect("content stream decodes")
        .operations;
    let number = |object: &Object| f64::from(object.as_float().expect("a number"));
    let apply =
        |m: [f64; 6], (x, y): (f64, f64)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    let mut ctm = IDENTITY;
    let mut saved = Vec::new();
    // The clip a shading or a page-sized fill is cut to: Excel paints a
    // pattern or a gradient over the cell's clip, not over a cell-sized path.
    let mut clip: Option<[f64; 4]> = None;
    let width = pdf.page_size(page).0;
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    let mut rects: Vec<[f64; 4]> = Vec::new();
    let mut segments: Vec<((f64, f64), (f64, f64))> = Vec::new();
    // The points of each subpath being built: Excel fills a border as a
    // closed polygon of four, not as a rectangle.
    let mut subpaths: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut point = (0.0, 0.0);
    let mut line_width = 1.0;
    let mut edge = |x0: f64, y0: f64, x1: f64, y1: f64| {
        xs.extend([x0, x1]);
        ys.extend([height - y0, height - y1]);
    };
    for operation in &operations {
        let operands = &operation.operands;
        match operation.operator.as_str() {
            "q" => saved.push((ctm, line_width, clip)),
            "Q" => (ctm, line_width, clip) = saved.pop().unwrap_or((ctm, line_width, clip)),
            "W" | "W*" => {
                clip = rects.last().copied();
            }
            "sh" => {
                if let Some([x0, y0, x1, y1]) = clip {
                    edge(x0, y0, x1, y1);
                }
            }
            "cm" => ctm = multiply(matrix(operands), ctm),
            "w" => line_width = number(&operands[0]) * ctm[0].abs(),
            "m" => {
                point = apply(ctm, (number(&operands[0]), number(&operands[1])));
                subpaths.push(vec![point]);
            }
            "l" => {
                let next = apply(ctm, (number(&operands[0]), number(&operands[1])));
                segments.push((point, next));
                if let Some(subpath) = subpaths.last_mut() {
                    subpath.push(next);
                }
                point = next;
            }
            "re" => {
                let [x, y, w, h] = [0, 1, 2, 3].map(|index| number(&operands[index]));
                let (a, b) = (apply(ctm, (x, y)), apply(ctm, (x + w, y + h)));
                rects.push([a.0, a.1, b.0, b.1]);
            }
            "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                for [x0, y0, x1, y1] in rects.drain(..) {
                    let page_sized =
                        (x1 - x0).abs() >= width - 1.0 && (y1 - y0).abs() >= height - 1.0;
                    match clip {
                        Some([cx0, cy0, cx1, cy1]) if page_sized => edge(cx0, cy0, cx1, cy1),
                        _ => edge(x0, y0, x1, y1),
                    }
                }
                for subpath in subpaths.drain(..).filter(|subpath| subpath.len() >= 3) {
                    let xs = subpath.iter().map(|point| point.0);
                    let ys = subpath.iter().map(|point| point.1);
                    edge(
                        xs.clone().fold(f64::INFINITY, f64::min),
                        ys.clone().fold(f64::INFINITY, f64::min),
                        xs.fold(f64::NEG_INFINITY, f64::max),
                        ys.fold(f64::NEG_INFINITY, f64::max),
                    );
                }
                segments.clear();
            }
            "S" | "s" => {
                for (a, b) in segments.drain(..) {
                    // A line is the rectangle of its width around it.
                    let half = line_width / 2.0;
                    let (horizontal, vertical) = (a.1 == b.1, a.0 == b.0);
                    edge(
                        a.0.min(b.0) - if vertical { half } else { 0.0 },
                        a.1.min(b.1) - if horizontal { half } else { 0.0 },
                        a.0.max(b.0) + if vertical { half } else { 0.0 },
                        a.1.max(b.1) + if horizontal { half } else { 0.0 },
                    );
                }
                rects.clear();
                subpaths.clear();
            }
            "n" => {
                rects.clear();
                segments.clear();
                subpaths.clear();
            }
            _ => {}
        }
    }
    (distinct(xs), distinct(ys))
}

fn distinct(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::new();
    for value in values {
        if out.last().is_none_or(|last| (value - last).abs() > 0.25) {
            out.push(value);
        }
    }
    out
}

fn same_edges(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| (a - b).abs() <= GRID_TOLERANCE)
}

fn edges_only_in(a: &[f64], b: &[f64]) -> Vec<String> {
    a.iter()
        .filter(|value| {
            !b.iter()
                .any(|other| (*value - other).abs() <= GRID_TOLERANCE)
        })
        .take(6)
        .map(|value| format!("{value:.1}"))
        .collect()
}

/// The words a page draws, sorted.
pub fn words(pdf: &Pdf, page: usize) -> Vec<String> {
    let mut words: Vec<String> = pdf
        .drawn(page)
        .iter()
        .flat_map(|piece| {
            piece
                .text
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    words.sort();
    words
}

/// What `ours` differs in from Excel's `reference`: the page count (when it
/// differs nothing else is compared), the page sizes (their orientation
/// only when `same_paper` is false: Excel gives every page of a workbook
/// that declares several papers the first sheet's), and per page the grid
/// and, when `words` is set, the words.
pub fn compare(
    ours: &Pdf,
    reference: &Pdf,
    same_paper: bool,
    compare_words: bool,
) -> Vec<(Check, Finding)> {
    let mut findings = Vec::new();
    let (a, b) = (ours.page_count(), reference.page_count());
    if a != b {
        findings.push((
            Check::ReferencePages,
            (0, format!("{a} pages, Excel has {b}")),
        ));
        return findings;
    }
    for page in 0..a {
        let (ours_size, reference_size) = (ours.page_size(page), reference.page_size(page));
        let same_size = if same_paper {
            (ours_size.0 - reference_size.0).abs() <= 0.5
                && (ours_size.1 - reference_size.1).abs() <= 0.5
        } else {
            (ours_size.0 > ours_size.1) == (reference_size.0 > reference_size.1)
        };
        if !same_size {
            findings.push((
                Check::ReferencePages,
                (
                    page + 1,
                    format!(
                        "size {:.0} x {:.0}, Excel {:.0} x {:.0}",
                        ours_size.0, ours_size.1, reference_size.0, reference_size.1
                    ),
                ),
            ));
        }
        let ((ours_x, ours_y), (reference_x, reference_y)) =
            (grid(ours, page), grid(reference, page));
        if !same_edges(&ours_x, &reference_x) || !same_edges(&ours_y, &reference_y) {
            findings.push((
                Check::ReferenceGrid,
                (
                    page + 1,
                    format!(
                        "x {}/{} y {}/{} edges (only ours x {:?} y {:?}, only Excel's x {:?} y {:?})",
                        ours_x.len(),
                        reference_x.len(),
                        ours_y.len(),
                        reference_y.len(),
                        edges_only_in(&ours_x, &reference_x),
                        edges_only_in(&ours_y, &reference_y),
                        edges_only_in(&reference_x, &ours_x),
                        edges_only_in(&reference_y, &ours_y),
                    ),
                ),
            ));
        }
        if compare_words {
            let (ours_words, reference_words) = (words(ours, page), words(reference, page));
            if ours_words != reference_words {
                findings.push((
                    Check::ReferenceWords,
                    (
                        page + 1,
                        format!(
                            "{} words, Excel has {}",
                            ours_words.len(),
                            reference_words.len()
                        ),
                    ),
                ));
            }
        }
    }
    findings
}
