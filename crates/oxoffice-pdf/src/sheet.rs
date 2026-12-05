//! Looking at many pages at once: the pages that differ between two layouts
//! and a contact sheet of numbered thumbnails.

use oxoffice_layout::LayoutResult;
use tiny_skia::{Color, Paint, Pixmap, PixmapPaint, Rect, Transform};

use crate::raster::{RasterError, render_page_to_pixmap_with_background};

/// The resolution pages are compared at: one pixel a point. A changed
/// letter, a comma, a bold or a colour moves at least one pixel at this size.
const COMPARE_DPI: f64 = 72.0;

/// The pages of a layout that differ from another layout of the same
/// document before an edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageChanges {
    /// Zero-based pages of the new layout that are not drawn the same as the
    /// page of the same position in the old layout, including every page the
    /// old layout has no page for.
    pub changed: Vec<usize>,
    /// Pages of the new layout.
    pub page_count: usize,
    /// Pages of the old layout.
    pub old_page_count: usize,
}

/// Compares two layouts page by page (page `k` against page `k`) by what
/// they draw: the pixels of each page at one pixel a point. That sees a text
/// or a formatting change alike and needs no knowledge of the format, and
/// the layout of either side is read once. A change that moves the text of
/// the following pages marks them too: they do differ. Pages of the new
/// layout past the old page count are changed; pages the new layout lost
/// show only in `old_page_count`.
pub fn changed_pages(old: &LayoutResult, new: &LayoutResult) -> PageChanges {
    let differs = |index: usize| {
        let Some(old_page) = old.pages.get(index) else {
            return true;
        };
        let new_page = &new.pages[index];
        if old_page.width != new_page.width || old_page.height != new_page.height {
            return true;
        }
        let draw = |layout: &LayoutResult, page| {
            render_page_to_pixmap_with_background(page, &layout.fonts, COMPARE_DPI, false)
                .map(Pixmap::take)
        };
        draw(old, old_page) != draw(new, new_page)
    };
    // Pages are drawn apart from each other: a few threads, each a stride.
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, 8)
        .min(new.pages.len().max(1));
    // (No thread where the platform has none, as in WebAssembly.)
    let mut changed: Vec<usize> = if threads <= 1 {
        (0..new.pages.len())
            .filter(|&index| differs(index))
            .collect()
    } else {
        std::thread::scope(|scope| {
            let workers = (0..threads)
                .map(|first| {
                    let differs = &differs;
                    scope.spawn(move || {
                        (first..new.pages.len())
                            .step_by(threads)
                            .filter(|&index| differs(index))
                            .collect::<Vec<_>>()
                    })
                })
                .collect::<Vec<_>>();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().expect("a page comparison thread panicked"))
                .collect::<Vec<_>>()
        })
    };
    changed.sort_unstable();
    PageChanges {
        changed,
        page_count: new.pages.len(),
        old_page_count: old.pages.len(),
    }
}

/// How a contact sheet is laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactSheetOptions {
    /// Resolution of the thumbnails, at most: the sheet is made smaller when
    /// it would pass the size cap. Default 150, which the size cap lowers for all but a few pages.
    pub dpi: f64,
    /// Thumbnails a row; 0 takes the number (up to 12) that leaves the
    /// largest thumbnails inside the size cap.
    pub columns: usize,
    /// The widest the image may be, in pixels. Default 1600, about what an image reader keeps.
    pub max_width: u32,
    /// The highest the image may be, in pixels. Default 1600.
    pub max_height: u32,
}

impl Default for ContactSheetOptions {
    fn default() -> Self {
        Self {
            dpi: 150.0,
            columns: 0,
            max_width: 1600,
            max_height: 1600,
        }
    }
}

/// A contact sheet: one PNG and how it was laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactSheet {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub columns: usize,
    pub rows: usize,
    /// Whether the thumbnails are smaller than `dpi` asked for, to keep the
    /// image inside the size cap.
    pub shrunk: bool,
}

const GAP: f64 = 10.0;
const DIGIT_SCALE: u32 = 3;
const LABEL_HEIGHT: f64 = (7 * DIGIT_SCALE + 8) as f64;

/// Draws the selected zero-based pages of a layout as thumbnails in a grid,
/// each labelled below with its one-based page number, as one PNG. All the
/// thumbnails share one scale, so a landscape page is wider than a portrait
/// one; the whole image stays inside the size cap, the thumbnails shrinking
/// to fit it.
pub fn render_contact_sheet(
    layout: &LayoutResult,
    page_indices: &[usize],
    options: ContactSheetOptions,
) -> Result<ContactSheet, RasterError> {
    if !options.dpi.is_finite() || options.dpi <= 0.0 {
        return Err(RasterError::InvalidDpi);
    }
    if page_indices.is_empty() {
        return Err(RasterError::EmptyPageSelection);
    }
    let mut max_width = 0.0f64;
    let mut max_height = 0.0f64;
    for &index in page_indices {
        let page = layout.pages.get(index).ok_or(RasterError::PageOutOfRange {
            page_index: index,
            page_count: layout.pages.len(),
        })?;
        max_width = max_width.max(page.width);
        max_height = max_height.max(page.height);
    }
    let count = page_indices.len();
    let wanted = options.dpi / 72.0;
    let scale_for = |columns: usize| {
        let rows = count.div_ceil(columns);
        let (cols_f, rows_f) = (columns as f64, rows as f64);
        let fit_width =
            (f64::from(options.max_width) - (cols_f + 1.0) * GAP - cols_f) / (cols_f * max_width);
        let fit_height =
            (f64::from(options.max_height) - (rows_f + 1.0) * GAP - rows_f * (LABEL_HEIGHT + 1.0))
                / (rows_f * max_height);
        wanted.min(fit_width).min(fit_height)
    };
    // The number of columns that leaves the largest thumbnails, the fewest
    // when equal.
    let columns = if options.columns == 0 {
        (1..=count.min(12)).fold(1, |best, columns| {
            if scale_for(columns) > scale_for(best) {
                columns
            } else {
                best
            }
        })
    } else {
        options.columns.min(count)
    };
    let rows = count.div_ceil(columns);
    let (cols_f, rows_f) = (columns as f64, rows as f64);
    let scale = scale_for(columns);
    // Under about a 15-pixel thumbnail nothing can be read: ask for fewer pages.
    if !scale.is_finite() || scale * max_width < 15.0 {
        return Err(RasterError::ContactSheetTooSmall {
            pages: count,
            max_size: options.max_width.min(options.max_height),
        });
    }
    let cell_width = (max_width * scale).ceil();
    let cell_height = (max_height * scale).ceil() + LABEL_HEIGHT;
    let width = (cols_f * cell_width + (cols_f + 1.0) * GAP).ceil() as u32;
    let height = (rows_f * cell_height + (rows_f + 1.0) * GAP).ceil() as u32;
    let mut sheet = Pixmap::new(width, height).ok_or(RasterError::InvalidDimensions)?;
    sheet.fill(Color::from_rgba8(0xd8, 0xd8, 0xd8, 0xff));
    let dark = {
        let mut paint = Paint::default();
        paint.set_color_rgba8(0x40, 0x40, 0x40, 0xff);
        paint
    };
    for (position, &index) in page_indices.iter().enumerate() {
        let page = &layout.pages[index];
        let thumbnail =
            render_page_to_pixmap_with_background(page, &layout.fonts, scale * 72.0, false)
                .ok_or(RasterError::InvalidDimensions)?;
        let cell_x = GAP + (position % columns) as f64 * (cell_width + GAP);
        let cell_y = GAP + (position / columns) as f64 * (cell_height + GAP);
        let x = (cell_x + ((cell_width - f64::from(thumbnail.width())) / 2.0).floor()) as i32;
        let y = cell_y as i32;
        sheet.draw_pixmap(
            x,
            y,
            thumbnail.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        // A one-pixel frame so a white page can be told from the background.
        let (tw, th) = (thumbnail.width() as f32, thumbnail.height() as f32);
        let (fx, fy) = (x as f32, y as f32);
        for (rx, ry, rw, rh) in [
            (fx - 1.0, fy - 1.0, tw + 2.0, 1.0),
            (fx - 1.0, fy + th, tw + 2.0, 1.0),
            (fx - 1.0, fy, 1.0, th),
            (fx + tw, fy, 1.0, th),
        ] {
            if let Some(rect) = Rect::from_xywh(rx, ry, rw, rh) {
                sheet.fill_rect(rect, &dark, Transform::identity(), None);
            }
        }
        let label = label_text(index);
        let label_width = (label.len() as u32 * 6 - 1) * DIGIT_SCALE;
        let label_x = x as f32 + (tw - label_width as f32) / 2.0;
        draw_number(&mut sheet, &label, label_x.max(0.0), fy + th + 5.0, &dark);
    }
    let png = sheet
        .encode_png()
        .map_err(|_| RasterError::EncodeFailed { format: "PNG" })?;
    Ok(ContactSheet {
        png,
        width,
        height,
        columns,
        rows,
        shrunk: scale < wanted,
    })
}

/// The label of a zero-based page: its one-based number.
fn label_text(index: usize) -> String {
    (index + 1).to_string()
}

/// 5x7 digits, one row a byte, the five low bits from the left.
const DIGITS: [[u8; 7]; 10] = [
    [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
    [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
    [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
    [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
    [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
    [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
    [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
    [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
    [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
];

fn draw_number(sheet: &mut Pixmap, text: &str, x: f32, y: f32, paint: &Paint) {
    let step = (6 * DIGIT_SCALE) as f32;
    let dot = DIGIT_SCALE as f32;
    for (position, digit) in text.bytes().enumerate() {
        let rows = &DIGITS[usize::from(digit - b'0')];
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..5 {
                if bits & (0x10 >> column) != 0
                    && let Some(rect) = Rect::from_xywh(
                        x + position as f32 * step + column as f32 * dot,
                        y + row as f32 * dot,
                        dot,
                        dot,
                    )
                {
                    sheet.fill_rect(rect, paint, Transform::identity(), None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_one_based_page_numbers() {
        assert_eq!(
            [0, 8, 11, 122].map(label_text),
            ["1", "9", "12", "123"].map(String::from)
        );
    }
}
