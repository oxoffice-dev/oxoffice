//! A JPEG too large to decode whole, decoded strip by strip.
//!
//! zune-jpeg's raw output hands over the component planes one iMCU row (8 to
//! 32 lines) at a time. Each strip is upsampled (nearest), converted to RGB as
//! zune-jpeg's own full decode does, and added to the box average of the
//! output grid, so memory is the output grid plus one strip, whatever the
//! size of the picture. A progressive or multi-scan JPEG has to keep every DCT
//! coefficient before its first row can be emitted: those are bounded by
//! [`JpegLimits::coefficient_bytes`].

use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::{JpegDecoder, RawImcuRowStatus};

use crate::image::{MAX_JPEG_COEFFICIENT_BYTES, MAX_JPEG_PIXELS, RgbAverager};

/// The limits of the strip decode (a crate-private test hook lowers the first
/// so that a small JPEG takes the large path).
#[derive(Clone, Copy, Debug)]
pub(crate) struct JpegLimits {
    /// Above this many pixels a JPEG is decoded in strips.
    pub full_pixels: u64,
    /// The most coefficient bytes a progressive or multi-scan JPEG may hold.
    pub coefficient_bytes: u64,
}

impl JpegLimits {
    pub(crate) const DEFAULT: Self = Self {
        full_pixels: MAX_JPEG_PIXELS,
        coefficient_bytes: MAX_JPEG_COEFFICIENT_BYTES,
    };
}

// The fixed-point YCbCr to RGB of zune-jpeg's scalar converter.
const Y_CF: i32 = 16384;
const CR_CF: i32 = 22970;
const CB_CF: i32 = 29032;
const CR_G: i32 = -11700;
const CB_G: i32 = -5638;
const PREC: i32 = 14;

fn ycbcr(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let (cb, cr) = (i32::from(cb) - 128, i32::from(cr) - 128);
    let y0 = i32::from(y) * Y_CF + ((1 << (PREC - 1)) - 1);
    let clamp = |value: i32| (value >> PREC).clamp(0, 255) as u8;
    [
        clamp(y0 + cr * CR_CF),
        clamp(y0 + cr * CR_G + cb * CB_G),
        clamp(y0 + cb * CB_CF),
    ]
}

fn blinn(value: u8, k: u8) -> u8 {
    let t = i32::from(value) * i32::from(k) + 128;
    ((t + (t >> 8)) >> 8) as u8
}

#[derive(Clone, Copy, PartialEq)]
enum Model {
    Gray,
    Rgb,
    YCbCr,
    Cmyk,
    Ycck,
}

fn options() -> DecoderOptions {
    DecoderOptions::default()
        .set_max_width(usize::from(u16::MAX))
        .set_max_height(usize::from(u16::MAX))
}

/// A decoder with its headers read, the colour model and the exact bytes the
/// decode would keep besides the strip.
struct Opened<'a> {
    decoder: JpegDecoder<ZCursor<&'a [u8]>>,
    model: Model,
    width: usize,
    height: usize,
    coefficient_bytes: u64,
    holds_coefficients: bool,
    /// Whether the file is long enough for the blocks its header declares.
    plausible: bool,
}

fn open(data: &[u8]) -> Option<Opened<'_>> {
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options());
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    let model = match decoder.input_colorspace()? {
        ColorSpace::Luma => Model::Gray,
        ColorSpace::RGB => Model::Rgb,
        ColorSpace::YCbCr => Model::YCbCr,
        ColorSpace::CMYK => Model::Cmyk,
        ColorSpace::YCCK => Model::Ycck,
        _ => return None,
    };
    let layout = decoder.raw_output().layout()?;
    let count = decoder.raw_output().num_components()?;
    let samples: usize = layout[..count].iter().map(|plane| plane.byte_size).sum();
    // Every 8 x 8 block costs at least one bit of entropy-coded data (a
    // progressive DC scan; a baseline block takes two or more), so a file
    // shorter than blocks / 8 bytes cannot hold the picture it declares: a
    // header that lies would only make the decode spin over missing data.
    let blocks = samples as u64 / 64;
    let plausible = data.len() as u64 >= blocks / 8;
    Some(Opened {
        decoder,
        model,
        width,
        height,
        coefficient_bytes: samples as u64 * 2,
        holds_coefficients: holds_coefficients(data),
        plausible,
    })
}

/// Whether the decode keeps every coefficient: a progressive frame, or more
/// than one scan (not interleaved).
fn holds_coefficients(data: &[u8]) -> bool {
    let mut offset = 2;
    let mut scans = 0;
    while offset + 4 <= data.len() {
        if data[offset] != 0xFF {
            return true;
        }
        let marker = data[offset + 1];
        if marker == 0xFF {
            offset += 1;
            continue;
        }
        if matches!(marker, 0xC2 | 0xC6 | 0xCA | 0xCE) {
            return true;
        }
        let length = usize::from(u16::from_be_bytes([data[offset + 2], data[offset + 3]]));
        offset += 2 + length;
        if marker == 0xDA {
            scans += 1;
            if scans > 1 {
                return true;
            }
            // Skip the entropy-coded data up to the next real marker.
            while offset + 1 < data.len()
                && !(data[offset] == 0xFF
                    && data[offset + 1] != 0
                    && !(0xD0..=0xD7).contains(&data[offset + 1])
                    && data[offset + 1] != 0xFF)
            {
                offset += 1;
            }
        }
        if marker == 0xD9 {
            break;
        }
    }
    false
}

/// Whether [`decode_to_grid`] can read the JPEG within `limits`: a colour
/// model it converts, a file as long as its declared blocks need and, if the
/// decode keeps coefficients, within the ceiling.
pub(crate) fn can_decode_in_strips(data: &[u8], limits: JpegLimits) -> bool {
    open(data).is_some_and(|opened| {
        opened.plausible
            && (!opened.holds_coefficients || opened.coefficient_bytes <= limits.coefficient_bytes)
    })
}

/// Decodes the JPEG strip by strip and averages it down to `target` pixels
/// (clamped to the stored size): packed RGB and the grid's size.
pub(crate) fn decode_to_grid(
    data: &[u8],
    target: (usize, usize),
    limits: JpegLimits,
) -> Option<(Vec<u8>, usize, usize)> {
    let mut opened = open(data)?;
    if !opened.plausible
        || (opened.holds_coefficients && opened.coefficient_bytes > limits.coefficient_bytes)
    {
        return None;
    }
    let (width, height, model) = (opened.width, opened.height, opened.model);
    let target = (target.0.clamp(1, width), target.1.clamp(1, height));
    let mut raw = opened.decoder.raw_output();
    let layout = raw.layout()?;
    let count = raw.num_components()?;
    let h_max = layout[..count]
        .iter()
        .map(|p| p.horizontal_sampling_factor)
        .max()?;
    let v_max = layout[..count]
        .iter()
        .map(|p| p.vertical_sampling_factor)
        .max()?;
    let strides: Vec<usize> = layout[..count].iter().map(|plane| plane.width).collect();
    let mut storage: Vec<Vec<u8>> = layout[..count]
        .iter()
        .map(|plane| vec![0; plane.width * plane.vertical_sampling_factor * 8])
        .collect();
    // For each component the source column of every image column.
    let columns: Vec<Vec<usize>> = layout[..count]
        .iter()
        .map(|plane| {
            (0..width)
                .map(|x| (x * plane.horizontal_sampling_factor / h_max).min(plane.width - 1))
                .collect()
        })
        .collect();
    let strip_lines = v_max * 8;
    let mut averager = RgbAverager::new((width, height), target);
    let mut row = vec![0u8; width * 3];
    let mut wide = vec![vec![0u8; width]; count];
    let mut done = 0usize;
    while done < height {
        let status = {
            let mut planes: Vec<&mut [u8]> = storage.iter_mut().map(Vec::as_mut_slice).collect();
            raw.decode_next_imcu_row(&mut planes, &strides).ok()?
        };
        let RawImcuRowStatus::RowReady { rows_written } = status else {
            return None;
        };
        for line in 0..strip_lines.min(height - done) {
            // One full-width line of every component.
            for (component, wide) in wide.iter_mut().enumerate() {
                let plane = &layout[component];
                let local = (line * plane.vertical_sampling_factor / v_max)
                    .min(rows_written[component].saturating_sub(1));
                let source = &storage[component][local * plane.width..][..plane.width];
                if plane.horizontal_sampling_factor == h_max {
                    wide.copy_from_slice(source);
                } else {
                    for (out, &column) in wide.iter_mut().zip(&columns[component]) {
                        *out = source[column];
                    }
                }
            }
            match model {
                Model::Gray => {
                    for (pixel, &g) in row.chunks_exact_mut(3).zip(&wide[0]) {
                        pixel.copy_from_slice(&[g, g, g]);
                    }
                }
                Model::Rgb => {
                    for (x, pixel) in row.chunks_exact_mut(3).enumerate() {
                        pixel.copy_from_slice(&[wide[0][x], wide[1][x], wide[2][x]]);
                    }
                }
                Model::YCbCr => {
                    for (x, pixel) in row.chunks_exact_mut(3).enumerate() {
                        pixel.copy_from_slice(&ycbcr(wide[0][x], wide[1][x], wide[2][x]));
                    }
                }
                Model::Cmyk => {
                    for (x, pixel) in row.chunks_exact_mut(3).enumerate() {
                        let k = wide[3][x];
                        pixel.copy_from_slice(&[
                            blinn(wide[0][x], k),
                            blinn(wide[1][x], k),
                            blinn(wide[2][x], k),
                        ]);
                    }
                }
                Model::Ycck => {
                    for (x, pixel) in row.chunks_exact_mut(3).enumerate() {
                        let k = wide[3][x];
                        let rgb = ycbcr(wide[0][x], wide[1][x], wide[2][x]);
                        pixel.copy_from_slice(&[
                            blinn(255 - rgb[0], k),
                            blinn(255 - rgb[1], k),
                            blinn(255 - rgb[2], k),
                        ]);
                    }
                }
            }
            averager.push_row(&row);
        }
        done += strip_lines;
    }
    Some((averager.finish(), target.0, target.1))
}
