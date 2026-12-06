//! Image embedding for PDF output (JPEG pass-through, PNG decompression).

use oxoffice_media::{ImageFormat, probe};

/// Decoded image data ready for PDF embedding.
pub(crate) struct DecodedImage {
    /// Raw pixel data (RGB or grayscale) or JPEG bytes for pass-through.
    pub data: Vec<u8>,
    /// Alpha channel data (if present), for a soft mask.
    pub alpha: Option<Vec<u8>>,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Color space: "DeviceRGB", "DeviceGray".
    pub color_space: &'static str,
    /// Whether data is raw JPEG (pass through with DCTDecode).
    pub is_jpeg: bool,
}

/// The most decoded pixel bytes (RGBA) one picture may take whole: a PNG
/// above it is drawn averaged down to the size it is shown at.
pub const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;

/// The most pixels of a JPEG a raster page decodes at full size (RGB, three
/// bytes each, 192 MiB). Above it the JPEG is decoded at a reduced scale
/// (see [`ScaledJpeg`]). A PDF carries a JPEG as it is and decodes nothing.
pub const MAX_JPEG_PIXELS: u64 = 64 * 1024 * 1024;

/// The most bytes the reduced decode of a large JPEG may hold: the RGB bytes of
/// the scaled image. At 1/8 scale this is a JPEG up to about 1.4 gigapixels.
pub const MAX_JPEG_SCALED_BYTES: u64 = MAX_DECODED_BYTES as u64;

/// The most bytes of DCT coefficients a progressive JPEG is allowed to hold
/// while it is decoded (the decoder keeps them all, two bytes a sample; the
/// estimate is the worst case, no chroma subsampling).
pub const MAX_JPEG_PROGRESSIVE_BYTES: u64 = 512 * 1024 * 1024;

/// The limits of the reduced JPEG decode (a crate-private test hook lowers
/// them so that a small JPEG takes the large path).
#[derive(Clone, Copy, Debug)]
pub(crate) struct JpegLimits {
    pub full_pixels: u64,
    pub scaled_bytes: u64,
    pub progressive_bytes: u64,
}

impl JpegLimits {
    pub(crate) const DEFAULT: Self = Self {
        full_pixels: MAX_JPEG_PIXELS,
        scaled_bytes: MAX_JPEG_SCALED_BYTES,
        progressive_bytes: MAX_JPEG_PROGRESSIVE_BYTES,
    };
}

/// How a JPEG over the full-decode limit is decoded: the IDCT is scaled to
/// `eighths / 8` of the stored size (1/8, 1/4, 1/2, 1), so the decoder only
/// ever holds `width` x `height` samples a channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ScaledJpeg {
    /// The IDCT size: 1, 2, 4 or 8 (8 is the full size).
    pub eighths: u8,
    pub width: u32,
    pub height: u32,
}

/// The reduced decode of a JPEG of `width` x `height` with `components`
/// channels: the most reduced scale that still gives at least the `target`
/// pixels on both axes, made more reduced if the result would not fit the
/// ceiling. `None` when the JPEG is not decodable within the limits (a
/// four-channel JPEG, a progressive one whose coefficients exceed the
/// ceiling, or one whose 1/8 scale still exceeds it).
pub(crate) fn plan_scaled_jpeg(
    (width, height): (u32, u32),
    components: u8,
    progressive: bool,
    target: ImageTarget,
    limits: JpegLimits,
) -> Option<ScaledJpeg> {
    if components != 1 && components != 3 {
        return None;
    }
    if progressive
        && u64::from(width) * u64::from(height) * u64::from(components) * 2
            > limits.progressive_bytes
    {
        return None;
    }
    let scaled =
        |len: u32, eighths: u32| ((u64::from(len) * u64::from(eighths) - 1) / 8 + 1) as u32;
    let covers = |eighths: u32| {
        scaled(width, eighths) >= target.width_px && scaled(height, eighths) >= target.height_px
    };
    let fits = |eighths: u32| {
        u64::from(scaled(width, eighths)) * u64::from(scaled(height, eighths)) * 3
            <= limits.scaled_bytes
    };
    let mut chosen = [1u32, 2, 4, 8]
        .into_iter()
        .find(|&eighths| covers(eighths))
        .unwrap_or(8);
    while !fits(chosen) {
        chosen = match chosen {
            8 => 4,
            4 => 2,
            2 => 1,
            _ => return None,
        };
    }
    Some(ScaledJpeg {
        eighths: chosen as u8,
        width: scaled(width, chosen),
        height: scaled(height, chosen),
    })
}

/// The reduced-decode plan of JPEG bytes over `limits.full_pixels`, read from
/// the headers alone.
pub(crate) fn plan_scaled_jpeg_bytes(
    data: &[u8],
    target: ImageTarget,
    limits: JpegLimits,
) -> Option<ScaledJpeg> {
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(data));
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let components = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => 1,
        jpeg_decoder::PixelFormat::RGB24 => 3,
        _ => return None,
    };
    plan_scaled_jpeg(
        (u32::from(info.width), u32::from(info.height)),
        components,
        info.coding_process == jpeg_decoder::CodingProcess::DctProgressive,
        target,
        limits,
    )
}

/// Decodes a JPEG at the reduced scale of `plan` into packed RGB.
pub(crate) fn decode_scaled_jpeg(data: &[u8], plan: ScaledJpeg) -> Option<Vec<u8>> {
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(data));
    decoder.read_info().ok()?;
    // `scale` picks the first scale that reaches the request on one axis:
    // asking for the plan's own size gives the plan's scale.
    let size = decoder
        .scale(
            u16::try_from(plan.width).ok()?,
            u16::try_from(plan.height).ok()?,
        )
        .ok()?;
    if (u32::from(size.0), u32::from(size.1)) != (plan.width, plan.height) {
        return None;
    }
    let pixels = decoder.decode().ok()?;
    match decoder.info()?.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => Some(pixels),
        jpeg_decoder::PixelFormat::L8 => {
            Some(pixels.iter().flat_map(|&gray| [gray, gray, gray]).collect())
        }
        _ => None,
    }
}

/// Why image bytes no decoder here draws are left out: the format named when
/// it is one that is known.
pub fn not_drawn_reason(data: &[u8]) -> String {
    match ImageFormat::sniff(data) {
        Some(ImageFormat::Svg) => "is an SVG with no PNG fallback, which is not drawn".to_owned(),
        Some(format) => format!("uses unsupported image format {}", format.extension()),
        None => "uses an unrecognised image format".to_owned(),
    }
}

/// The pixel size a picture is shown at.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImageTarget {
    pub width_px: u32,
    pub height_px: u32,
}

/// The shared decoder's paint eligibility. Classification may allocate a checked raster.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageDrawClass {
    Drawn,
    UnsupportedFormat { kind: &'static str },
    CouldNotDecode,
    NotThisDecoder,
}

/// Classify actual image bytes before considering a declared metafile MIME type.
pub fn classify_image_draw(data: &[u8], content_type: &str) -> ImageDrawClass {
    use ImageDrawClass::*;
    match ImageFormat::sniff(data) {
        Some(ImageFormat::Png | ImageFormat::Jpeg) => {
            // An oversized PNG is averaged down to one pixel: the whole stream
            // is read and checked, one row in memory.
            let target = Some(ImageTarget {
                width_px: 1,
                height_px: 1,
            });
            if decode_image(data, content_type, target).is_some() {
                Drawn
            } else {
                CouldNotDecode
            }
        }
        Some(ImageFormat::Emf) => {
            if decode_emf(data).is_some() {
                Drawn
            } else {
                UnsupportedFormat { kind: "emf" }
            }
        }
        Some(ImageFormat::Wmf) => UnsupportedFormat { kind: "wmf" },
        Some(_) => NotThisDecoder,
        None => match content_type {
            "image/emf" | "image/x-emf" => UnsupportedFormat { kind: "emf" },
            "image/wmf" | "image/x-wmf" => UnsupportedFormat { kind: "wmf" },
            _ => NotThisDecoder,
        },
    }
}

/// Decode image bytes into a format suitable for PDF embedding.
///
/// JPEG images are passed through directly (the PDF viewer decodes them).
/// PNG images are decoded to raw RGB/RGBA pixels.
///
/// `target` is the pixel size the picture is shown at. An image whose decoded
/// pixels fit [`MAX_DECODED_BYTES`] is decoded whole, as it is stored; a
/// larger PNG is decoded row by row and averaged down to `target`, so its
/// memory stays bounded by the target and not by the file.
pub(crate) fn decode_image(
    data: &[u8],
    content_type: &str,
    target: Option<ImageTarget>,
) -> Option<DecodedImage> {
    match ImageFormat::sniff(data) {
        Some(ImageFormat::Png) => decode_png(data, target),
        Some(ImageFormat::Jpeg) => decode_jpeg(data),
        Some(ImageFormat::Emf) => decode_emf(data),
        _ if content_type.contains("jpeg") || content_type.contains("jpg") => decode_jpeg(data),
        _ => decode_png_or_other(data, target),
    }
}

fn decode_jpeg(data: &[u8]) -> Option<DecodedImage> {
    let info = probe(data)?;
    if info.format != ImageFormat::Jpeg {
        return None;
    }

    Some(DecodedImage {
        data: data.to_vec(),
        alpha: None,
        width: info.width_px,
        height: info.height_px,
        color_space: "DeviceRGB",
        is_jpeg: true,
    })
}

fn decode_png_or_other(data: &[u8], target: Option<ImageTarget>) -> Option<DecodedImage> {
    // Use a minimal PNG decoder. We need to decode to raw pixels.
    // For simplicity, we'll parse the PNG ourselves for common cases,
    // or fall back to a basic RGBA decode.
    decode_png(data, target)
}

/// Minimal PNG decoding to raw RGB + optional alpha.
fn decode_png(data: &[u8], target: Option<ImageTarget>) -> Option<DecodedImage> {
    // Validate PNG signature
    if data.len() < 8 || &data[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }

    let mut pos = 8;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut idat_chunks: Vec<&[u8]> = Vec::new();
    // Palette entries as RGB triples, for indexed images.
    let mut palette: Vec<u8> = Vec::new();
    // Per-palette-entry alpha. Only meaningful for indexed images, where tRNS
    // is a list of alpha bytes indexed the same way as PLTE.
    let mut palette_alpha: Vec<u8> = Vec::new();

    while pos + 8 <= data.len() {
        let chunk_len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let chunk_type = &data[pos + 4..pos + 8];
        let chunk_data_start = pos + 8;
        let chunk_data_end = chunk_data_start.checked_add(chunk_len)?;
        let chunk_end = chunk_data_end.checked_add(4)?;
        if chunk_end > data.len() {
            return None;
        }

        match chunk_type {
            b"IHDR" => {
                if chunk_len >= 13 {
                    let d = &data[chunk_data_start..];
                    width = u32::from_be_bytes([d[0], d[1], d[2], d[3]]);
                    height = u32::from_be_bytes([d[4], d[5], d[6], d[7]]);
                    bit_depth = d[8];
                    color_type = d[9];
                    interlace = d[12];
                }
            }
            b"IDAT" => {
                idat_chunks.push(&data[chunk_data_start..chunk_data_end]);
            }
            b"PLTE" => {
                palette.clear();
                palette.extend_from_slice(&data[chunk_data_start..chunk_data_end]);
            }
            b"tRNS" => {
                palette_alpha.clear();
                palette_alpha.extend_from_slice(&data[chunk_data_start..chunk_data_end]);
            }
            b"IEND" => break,
            _ => {}
        }

        pos = chunk_end;
    }

    if width == 0
        || height == 0
        || idat_chunks.iter().all(|chunk| chunk.is_empty())
        || interlace > 1
    {
        return None;
    }
    // 16-bit and 1, 2 and 4-bit images are read by the `png` crate, which
    // scales them to 8 bits.
    if bit_depth != 8 {
        return decode_png_expanded(data, target);
    }

    // Unfilter the scanlines
    let channels: usize = match color_type {
        0 => 1, // Grayscale
        2 => 3, // RGB
        3 => 1, // Indexed: one palette index per pixel
        4 => 2, // Grayscale + Alpha
        6 => 4, // RGBA
        _ => return None,
    };

    let width_usize = usize::try_from(width).ok()?;
    let height_usize = usize::try_from(height).ok()?;
    let stride = width_usize.checked_mul(channels)?;
    let output_bytes = stride.checked_mul(height_usize)?;
    let passes: &[(usize, usize, usize, usize)] = if interlace == 1 {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    } else {
        &[(0, 0, 1, 1)]
    };
    let mut expected = 0usize;
    for &(x0, y0, dx, dy) in passes {
        if x0 >= width_usize || y0 >= height_usize {
            continue;
        }
        let pass_width = (width_usize - 1 - x0) / dx + 1;
        let pass_height = (height_usize - 1 - y0) / dy + 1;
        expected = expected.checked_add(
            pass_width
                .checked_mul(channels)?
                .checked_add(1)?
                .checked_mul(pass_height)?,
        )?;
    }
    // Decompress the IDAT data (zlib deflate), never past what the header
    // allows: a stream that inflates further is not read further.
    if width_usize.checked_mul(height_usize)?.checked_mul(4)? > MAX_DECODED_BYTES {
        if interlace != 0 {
            return decode_png_expanded(data, target);
        }
        return decode_png_downsampled(
            &idat_chunks,
            (width_usize, height_usize),
            (channels, color_type),
            (&palette, &palette_alpha),
            target.unwrap_or(ImageTarget {
                width_px: 1,
                height_px: 1,
            }),
        );
    }
    let idat_data = idat_chunks.concat();
    let decompressed =
        match miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat_data, expected) {
            Ok(decoded) => decoded,
            Err(error) if error.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
                error.output
            }
            Err(_) => return None,
        };
    if decompressed.len() < expected {
        return None;
    }
    let mut unfiltered = vec![0u8; output_bytes];
    let mut cursor = 0usize;
    for &(x0, y0, dx, dy) in passes {
        if x0 >= width_usize || y0 >= height_usize {
            continue;
        }
        let pass_width = (width_usize - 1 - x0) / dx + 1;
        let pass_stride = pass_width.checked_mul(channels)?;
        let mut previous = vec![0u8; pass_stride];
        let mut row = vec![0u8; pass_stride];
        for y in (y0..height_usize).step_by(dy) {
            let filter = *decompressed.get(cursor)?;
            cursor = cursor.checked_add(1)?;
            let end = cursor.checked_add(pass_stride)?;
            let raw = decompressed.get(cursor..end)?;
            // Keep the established noninterlaced unknown-filter passthrough.
            // Adam7 has no such legacy representation and rejects bad filters.
            let filter = if interlace == 0 && filter > 4 {
                0
            } else {
                filter
            };
            unfilter_png_row(raw, &previous, &mut row, channels, filter)?;
            for (column, x) in (x0..width_usize).step_by(dx).enumerate() {
                let destination = y * stride + x * channels;
                unfiltered[destination..destination + channels]
                    .copy_from_slice(&row[column * channels..(column + 1) * channels]);
            }
            std::mem::swap(&mut row, &mut previous);
            cursor = end;
        }
    }

    // Separate color and alpha channels
    match color_type {
        0 => {
            // Grayscale
            Some(DecodedImage {
                data: unfiltered,
                alpha: None,
                width,
                height,
                color_space: "DeviceGray",
                is_jpeg: false,
            })
        }
        2 => {
            // RGB
            Some(DecodedImage {
                data: unfiltered,
                alpha: None,
                width,
                height,
                color_space: "DeviceRGB",
                is_jpeg: false,
            })
        }
        3 => {
            // Indexed colour: every byte is an index into the palette.
            // Word embeds these routinely, because most tools default to a
            // palette when an image has few colours.
            if palette.len() < 3 {
                return None;
            }
            let entries = palette.len() / 3;
            let pixel_count = unfiltered.len() / channels;
            let mut rgb = Vec::with_capacity(pixel_count * 3);
            let mut alpha = Vec::with_capacity(pixel_count);
            let mut all_opaque = true;
            for &index in unfiltered.iter().take(pixel_count) {
                let i = index as usize;
                if i < entries {
                    rgb.extend_from_slice(&palette[i * 3..i * 3 + 3]);
                } else {
                    // An index past the end of the palette is malformed. Emit
                    // black rather than dropping the whole image.
                    rgb.extend_from_slice(&[0, 0, 0]);
                }
                // tRNS may cover only the first few entries. Anything it does
                // not mention is opaque.
                let a = palette_alpha.get(i).copied().unwrap_or(255);
                if a != 255 {
                    all_opaque = false;
                }
                alpha.push(a);
            }
            Some(DecodedImage {
                data: rgb,
                // Match the RGBA path: no SMask when nothing is transparent.
                alpha: if all_opaque { None } else { Some(alpha) },
                width,
                height,
                color_space: "DeviceRGB",
                is_jpeg: false,
            })
        }
        4 => {
            // Grayscale + Alpha
            let pixel_count = unfiltered.len() / channels;
            let mut gray = Vec::with_capacity(pixel_count);
            let mut alpha = Vec::with_capacity(pixel_count);
            for i in 0..pixel_count {
                gray.push(unfiltered[i * 2]);
                alpha.push(unfiltered[i * 2 + 1]);
            }
            Some(DecodedImage {
                data: gray,
                alpha: Some(alpha),
                width,
                height,
                color_space: "DeviceGray",
                is_jpeg: false,
            })
        }
        6 => {
            // RGBA
            let pixel_count = unfiltered.len() / channels;
            let mut rgb = Vec::with_capacity(pixel_count * 3);
            let mut alpha = Vec::with_capacity(pixel_count);
            let mut all_opaque = true;
            for i in 0..pixel_count {
                rgb.push(unfiltered[i * 4]);
                rgb.push(unfiltered[i * 4 + 1]);
                rgb.push(unfiltered[i * 4 + 2]);
                let a = unfiltered[i * 4 + 3];
                alpha.push(a);
                if a != 255 {
                    all_opaque = false;
                }
            }
            // Skip alpha channel if fully opaque — avoids unnecessary SMask
            // that can cause subtle color rendering differences in PDF viewers
            Some(DecodedImage {
                data: rgb,
                alpha: if all_opaque { None } else { Some(alpha) },
                width,
                height,
                color_space: "DeviceRGB",
                is_jpeg: false,
            })
        }
        _ => None,
    }
}

fn unfilter_png_row(
    raw: &[u8],
    previous: &[u8],
    out: &mut [u8],
    channels: usize,
    filter: u8,
) -> Option<()> {
    for (i, &value) in raw.iter().enumerate() {
        let left = if i >= channels { out[i - channels] } else { 0 };
        let up = previous[i];
        let upper_left = if i >= channels {
            previous[i - channels]
        } else {
            0
        };
        let predictor = match filter {
            0 => 0,
            1 => left,
            2 => up,
            3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
            4 => paeth_predictor(i32::from(left), i32::from(up), i32::from(upper_left)),
            _ => return None,
        };
        out[i] = value.wrapping_add(predictor);
    }
    Some(())
}

// The player uses deterministic raster approximations, not exact native GDI coverage.
fn emf_rgba_bytes(width: u32, height: u32) -> Option<usize> {
    let bytes = u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(4)?;
    if bytes == 0 || bytes > 64 * 1024 * 1024 {
        return None;
    }
    usize::try_from(bytes).ok()
}
#[derive(Clone, Copy)]
struct EmfPen {
    color: tiny_skia::Color,
    width: f64,
    geometric: bool,
    style: u32,
}
impl EmfPen {
    fn cosmetic(color: tiny_skia::Color) -> Self {
        Self {
            color,
            width: 0.0,
            geometric: false,
            style: 0,
        }
    }
}
fn decode_emf(data: &[u8]) -> Option<DecodedImage> {
    let info = probe(data)?;
    if info.format != ImageFormat::Emf {
        return None;
    }
    let declared = usize::try_from(emf_u32(data, 48)?).ok()?;
    let data = data.get(..declared)?;
    let scale = (1024 / info.width_px.max(info.height_px)).clamp(1, 8);
    let (out_w, out_h) = (
        info.width_px.checked_mul(scale)?,
        info.height_px.checked_mul(scale)?,
    );
    emf_rgba_bytes(out_w, out_h)?;
    let bounds = (emf_i32(data, 8)?, emf_i32(data, 12)?);
    let positive_bounds = i64::from(emf_i32(data, 16)?) - i64::from(bounds.0) + 1 > 0
        && i64::from(emf_i32(data, 20)?) - i64::from(bounds.1) + 1 > 0;
    let origin = if positive_bounds {
        (f64::from(bounds.0), f64::from(bounds.1))
    } else {
        (
            f64::from(emf_i32(data, 24)?) * 96.0 / 2540.0,
            f64::from(emf_i32(data, 28)?) * 96.0 / 2540.0,
        )
    };
    // Invalid reference-device metrics use an explicit96dpi mapping approximation.
    let dpi = |pixels, mm| {
        if pixels > 0 && mm > 0 {
            f64::from(pixels) * 25.4 / f64::from(mm)
        } else {
            96.0
        }
    };
    let dpi = (
        dpi(emf_i32(data, 72)?, emf_i32(data, 80)?),
        dpi(emf_i32(data, 76)?, emf_i32(data, 84)?),
    );
    let mut pixmap = tiny_skia::Pixmap::new(out_w, out_h)?;
    let mut player = EmfPlayer {
        state: EmfState::default(),
        saved: Vec::new(),
        objects: std::collections::HashMap::new(),
        path: None,
        closed_path: None,
        origin,
        scale: f64::from(scale),
        dpi,
        drew: false,
    };
    let mut offset = usize::try_from(emf_u32(data, 4)?).ok()?;
    while offset + 8 <= data.len() {
        let kind = emf_u32(data, offset)?;
        let size = usize::try_from(emf_u32(data, offset + 4)?).ok()?;
        if size < 8 || size % 4 != 0 {
            return None;
        }
        let record = data.get(offset..offset.checked_add(size)?)?;
        if kind == 14 {
            break; // EMR_EOF
        }
        player.play(kind, record, &mut pixmap);
        offset += size;
    }
    if !player.drew || !pixmap.pixels().iter().any(|pixel| pixel.alpha() != 0) {
        return None;
    }

    let pixel_count = pixmap.width() as usize * pixmap.height() as usize;
    let mut rgb = Vec::with_capacity(pixel_count * 3);
    let mut alpha = Vec::with_capacity(pixel_count);
    for pixel in pixmap.pixels() {
        let colour = pixel.demultiply();
        rgb.extend_from_slice(&[colour.red(), colour.green(), colour.blue()]);
        alpha.push(colour.alpha());
    }
    let opaque = alpha.iter().all(|&value| value == 255);
    Some(DecodedImage {
        data: rgb,
        alpha: (!opaque).then_some(alpha),
        width: pixmap.width(),
        height: pixmap.height(),
        color_space: "DeviceRGB",
        is_jpeg: false,
    })
}

fn emf_u32(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn emf_i32(data: &[u8], offset: usize) -> Option<i32> {
    emf_u32(data, offset).map(|value| value as i32)
}

fn emf_i16(data: &[u8], offset: usize) -> Option<i16> {
    Some(i16::from_le_bytes(
        data.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn emf_f32(data: &[u8], offset: usize) -> Option<f32> {
    emf_u32(data, offset).map(f32::from_bits)
}

/// A COLORREF is 0x00BBGGRR.
fn emf_colour(value: u32) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(
        (value & 0xff) as u8,
        ((value >> 8) & 0xff) as u8,
        ((value >> 16) & 0xff) as u8,
        255,
    )
}

#[derive(Clone, Copy)]
enum EmfObject {
    /// A pen colour and logical width, or the null pen.
    Pen(Option<EmfPen>),
    /// A solid brush colour, or the null brush.
    Brush(Option<tiny_skia::Color>),
    Other,
}

#[derive(Clone)]
struct EmfState {
    world: [f64; 6],
    window_origin: (f64, f64),
    window_extent: (f64, f64),
    viewport_origin: (f64, f64),
    viewport_extent: (f64, f64),
    map_mode: u32,
    pen: Option<EmfPen>,
    brush: Option<tiny_skia::Color>,
    fill_rule: tiny_skia::FillRule,
    current: (f64, f64),
}

impl Default for EmfState {
    fn default() -> Self {
        Self {
            world: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            window_origin: (0.0, 0.0),
            window_extent: (1.0, 1.0),
            viewport_origin: (0.0, 0.0),
            viewport_extent: (1.0, 1.0),
            map_mode: 1,
            pen: Some(EmfPen::cosmetic(tiny_skia::Color::BLACK)),
            brush: Some(tiny_skia::Color::WHITE),
            fill_rule: tiny_skia::FillRule::EvenOdd,
            current: (0.0, 0.0),
        }
    }
}

struct EmfPlayer {
    state: EmfState,
    saved: Vec<EmfState>,
    objects: std::collections::HashMap<u32, EmfObject>,
    /// The figure being built inside BEGINPATH and ENDPATH.
    path: Option<tiny_skia::PathBuilder>,
    /// The path ENDPATH closed, for FILLPATH and STROKEPATH.
    closed_path: Option<tiny_skia::Path>,
    /// The picture frame's top-left corner in device pixels.
    origin: (f64, f64),
    scale: f64,
    dpi: (f64, f64),
    drew: bool,
}

impl EmfPlayer {
    /// Logical coordinates to raster pixels: world transform, then the
    /// window-to-viewport mapping, then the frame.
    fn map(&self, (x, y): (f64, f64)) -> (f32, f32) {
        let [m11, m12, m21, m22, dx, dy] = self.state.world;
        let page = (m11 * x + m21 * y + dx, m12 * x + m22 * y + dy);
        let state = &self.state;
        let (sx, sy) = match state.map_mode {
            2..=6 => {
                let divisor = [254.0, 2540.0, 100.0, 1000.0, 1440.0][(state.map_mode - 2) as usize];
                (self.dpi.0 / divisor, -self.dpi.1 / divisor)
            }
            7 | 8 => {
                let (sx, sy) = (
                    state.viewport_extent.0 / state.window_extent.0,
                    state.viewport_extent.1 / state.window_extent.1,
                );
                if state.map_mode == 7 {
                    let physical = (sx.abs() / self.dpi.0).min(sy.abs() / self.dpi.1);
                    (
                        sx.signum() * physical * self.dpi.0,
                        sy.signum() * physical * self.dpi.1,
                    )
                } else {
                    (sx, sy)
                }
            }
            _ => (1.0, 1.0),
        };
        let device = (
            (page.0 - state.window_origin.0) * sx + state.viewport_origin.0,
            (page.1 - state.window_origin.1) * sy + state.viewport_origin.1,
        );
        (
            ((device.0 - self.origin.0) * self.scale) as f32,
            ((device.1 - self.origin.1) * self.scale) as f32,
        )
    }

    /// How many raster pixels one logical unit spans, averaged over x and y.
    fn length_scale(&self) -> f64 {
        let zero = self.map((0.0, 0.0));
        let x = self.map((1.0, 0.0));
        let y = self.map((0.0, 1.0));
        let distance = |a: (f32, f32), b: (f32, f32)| f64::from((a.0 - b.0).hypot(a.1 - b.1));
        (distance(zero, x) + distance(zero, y)) / 2.0
    }

    fn play(&mut self, kind: u32, record: &[u8], pixmap: &mut tiny_skia::Pixmap) {
        let _ = self.play_record(kind, record, pixmap);
    }

    fn play_record(
        &mut self,
        kind: u32,
        record: &[u8],
        pixmap: &mut tiny_skia::Pixmap,
    ) -> Option<()> {
        let pair = |offset: usize| -> Option<(f64, f64)> {
            Some((
                f64::from(emf_i32(record, offset)?),
                f64::from(emf_i32(record, offset + 4)?),
            ))
        };
        match kind {
            9 => {
                let extent = pair(8)?;
                if matches!(self.state.map_mode, 7 | 8) && extent.0 != 0.0 && extent.1 != 0.0 {
                    self.state.window_extent = extent;
                }
            }
            10 => self.state.window_origin = pair(8)?,
            11 => {
                let extent = pair(8)?;
                if matches!(self.state.map_mode, 7 | 8) && extent.0 != 0.0 && extent.1 != 0.0 {
                    self.state.viewport_extent = extent;
                }
            }
            12 => self.state.viewport_origin = pair(8)?,
            17 => {
                let mode = emf_u32(record, 8)?;
                if (1..=8).contains(&mode) {
                    self.state.map_mode = mode;
                }
            }
            19 => {
                self.state.fill_rule = if emf_u32(record, 8)? == 2 {
                    tiny_skia::FillRule::Winding
                } else {
                    tiny_skia::FillRule::EvenOdd
                }
            }
            31 | 32 => {
                if matches!(self.state.map_mode, 7 | 8) {
                    let (xn, xd, yn, yd) = (
                        emf_i32(record, 8)?,
                        emf_i32(record, 12)?,
                        emf_i32(record, 16)?,
                        emf_i32(record, 20)?,
                    );
                    if xn == 0 || xd == 0 || yn == 0 || yd == 0 {
                        return None;
                    }
                    let old = if kind == 31 {
                        self.state.viewport_extent
                    } else {
                        self.state.window_extent
                    };
                    let extent = (
                        old.0 * f64::from(xn) / f64::from(xd),
                        old.1 * f64::from(yn) / f64::from(yd),
                    );
                    if !extent.0.is_finite() || !extent.1.is_finite() {
                        return None;
                    }
                    if kind == 31 {
                        self.state.viewport_extent = extent;
                    } else {
                        self.state.window_extent = extent;
                    }
                }
            }
            33 => self.saved.push(self.state.clone()),
            34 => {
                let relative = emf_i32(record, 8)?;
                if relative >= 0 {
                    return None;
                }
                let depth = usize::try_from(relative.unsigned_abs()).ok()?;
                let index = self.saved.len().checked_sub(depth)?;
                self.state = self.saved[index].clone();
                self.saved.truncate(index);
            }
            35 | 36 => {
                let mut xform = [0.0; 6];
                for (index, value) in xform.iter_mut().enumerate() {
                    *value = f64::from(emf_f32(record, 8 + index * 4)?);
                }
                let mode = if kind == 35 { 4 } else { emf_u32(record, 32)? };
                if !xform.iter().all(|value| value.is_finite()) || !(1..=4).contains(&mode) {
                    return None;
                }
                self.state.world = match mode {
                    1 => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                    2 => emf_multiply(xform, self.state.world),
                    3 => emf_multiply(self.state.world, xform),
                    _ => xform,
                };
            }
            37 => {
                let handle = emf_u32(record, 8)?;
                let object = if handle & 0x8000_0000 != 0 {
                    emf_stock_object(handle & 0x7fff_ffff)
                } else {
                    *self.objects.get(&handle)?
                };
                match object {
                    EmfObject::Pen(pen) => self.state.pen = pen,
                    EmfObject::Brush(brush) => self.state.brush = brush,
                    EmfObject::Other => {}
                }
            }
            38 | 95 => {
                let extended = kind == 95;
                let offset = if extended { 28 } else { 12 };
                let style = emf_u32(record, offset)?;
                if extended {
                    let count = usize::try_from(emf_u32(record, 48)?).ok()?;
                    record.get(52..52usize.checked_add(count.checked_mul(4)?)?)?;
                }
                let brush = if extended { emf_u32(record, 36)? } else { 0 };
                let color = emf_colour(emf_u32(record, if extended { 40 } else { 24 })?);
                let width = if extended {
                    f64::from(emf_u32(record, 32)?)
                } else {
                    f64::from(emf_i32(record, 16)?).abs()
                };
                let pen = (style & 0xf == 0 && brush == 0).then_some(EmfPen {
                    color,
                    width,
                    geometric: style & 0x10000 != 0,
                    style,
                });
                self.objects
                    .insert(emf_u32(record, 8)?, EmfObject::Pen(pen));
            }
            39 => {
                let style = emf_u32(record, 12)?;
                let color = emf_colour(emf_u32(record, 16)?);
                self.objects.insert(
                    emf_u32(record, 8)?,
                    EmfObject::Brush((style == 0).then_some(color)),
                );
            }
            40 => {
                self.objects.remove(&emf_u32(record, 8)?);
            }
            // Any other object creation still takes its handle slot.
            82 | 93 | 94 => {
                self.objects.insert(emf_u32(record, 8)?, EmfObject::Other);
            }
            27 => {
                self.state.current = pair(8)?;
                let (x, y) = self.map(self.state.current);
                if let Some(path) = &mut self.path {
                    path.move_to(x, y);
                }
            }
            54 => {
                let to = pair(8)?;
                self.figure(&[self.state.current, to], false, false, true, pixmap);
                self.state.current = to;
            }
            42..=44 => {
                let (left, top) = pair(8)?;
                let (right, bottom) = pair(16)?;
                let corner = if kind == 44 { pair(24)? } else { (0.0, 0.0) };
                let points = emf_box_outline(kind, left, top, right, bottom, corner);
                self.bezier_figure(&points, pixmap);
            }
            2..=6 | 85..=89 => {
                let wide = kind < 80;
                let count = usize::try_from(emf_u32(record, 24)?).ok()?;
                let points = emf_points(record, 28, count, wide)?;
                let base = if wide { kind } else { kind - 83 };
                if base == 2 && points.len() % 3 != 1 || base == 5 && points.len() % 3 != 0 {
                    return None;
                }
                match base {
                    // POLYBEZIER, POLYBEZIERTO
                    2 | 5 => {
                        let mut all = Vec::with_capacity(points.len() + 1);
                        if base == 5 {
                            all.push(self.state.current);
                        }
                        all.extend(points);
                        if base == 5
                            && let Some(last) = all.last()
                        {
                            self.state.current = *last;
                        }
                        if base == 2 && !all.is_empty() {
                            let point = self.map(all[0]);
                            if let Some(path) = &mut self.path {
                                path.move_to(point.0, point.1);
                            }
                        }
                        self.curve(&all, pixmap);
                    }
                    // POLYGON, POLYLINE, POLYLINETO
                    _ => {
                        let mut all = Vec::with_capacity(points.len() + 1);
                        if base == 6 {
                            all.push(self.state.current);
                        }
                        all.extend(points);
                        if base == 6
                            && let Some(last) = all.last()
                        {
                            self.state.current = *last;
                        }
                        self.figure(&all, base == 3, base == 3, base == 6, pixmap);
                    }
                }
            }
            7 | 8 | 90 | 91 => {
                let wide = kind < 80;
                let polygons = usize::try_from(emf_u32(record, 24)?).ok()?;
                let total = usize::try_from(emf_u32(record, 28)?).ok()?;
                record.get(32..32usize.checked_add(polygons.checked_mul(4)?)?)?;
                let counts = (0..polygons)
                    .map(|index| usize::try_from(emf_u32(record, 32 + index * 4)?).ok())
                    .collect::<Option<Vec<_>>>()?;
                let points = emf_points(record, 32 + polygons * 4, total, wide)?;
                let closed = matches!(kind, 8 | 91);
                let mut builder = tiny_skia::PathBuilder::new();
                let mut start = 0usize;
                for count in counts {
                    let figure = points.get(start..start.checked_add(count)?)?;
                    start += count;
                    self.add_polyline(&mut builder, figure, closed);
                }
                if let Some(path) = self.path.take() {
                    let mut combined = path;
                    if let Some(built) = builder.finish() {
                        combined.push_path(&built);
                    }
                    self.path = Some(combined);
                } else {
                    self.finish(builder, closed, pixmap);
                }
            }
            68 => {
                self.path = None;
                self.closed_path = None;
            }
            59 => {
                self.path = Some(tiny_skia::PathBuilder::new());
                self.closed_path = None;
            }
            60 => {
                self.closed_path = self.path.take().and_then(tiny_skia::PathBuilder::finish);
            }
            61 => {
                if let Some(path) = &mut self.path {
                    path.close();
                }
            }
            62..=64 => {
                let path = self
                    .closed_path
                    .take()
                    .or_else(|| self.path.take().and_then(tiny_skia::PathBuilder::finish))?;
                let state = self.state.clone();
                if kind != 64 {
                    self.fill(&path, state.brush, pixmap);
                }
                if kind != 62 {
                    self.stroke(&path, state.pen, pixmap);
                }
            }
            81 => self.stretch_dib(record, pixmap)?,
            _ => {}
        }
        Some(())
    }

    fn add_polyline(
        &self,
        builder: &mut tiny_skia::PathBuilder,
        points: &[(f64, f64)],
        closed: bool,
    ) {
        for (index, point) in points.iter().enumerate() {
            let (x, y) = self.map(*point);
            if index == 0 {
                builder.move_to(x, y);
            } else {
                builder.line_to(x, y);
            }
        }
        if closed && points.len() > 2 {
            builder.close();
        }
    }

    /// Draws or, inside a path bracket, adds a poly line or polygon.
    fn figure(
        &mut self,
        points: &[(f64, f64)],
        closed: bool,
        filled: bool,
        continue_path: bool,
        pixmap: &mut tiny_skia::Pixmap,
    ) {
        if points.len() < 2 {
            return;
        }
        if let Some(mut path) = self.path.take() {
            for (index, point) in points.iter().enumerate() {
                let (x, y) = self.map(*point);
                if index == 0 && (!continue_path || path.last_point().is_none()) {
                    path.move_to(x, y);
                } else if index > 0 {
                    path.line_to(x, y);
                }
            }
            if closed {
                path.close();
            }
            self.path = Some(path);
            return;
        }
        let mut builder = tiny_skia::PathBuilder::new();
        self.add_polyline(&mut builder, points, closed);
        self.finish(builder, filled, pixmap);
    }

    /// Draws or adds a run of cubic Bezier segments: a start point, then
    /// three points per segment.
    fn curve(&mut self, points: &[(f64, f64)], pixmap: &mut tiny_skia::Pixmap) {
        let Some(first) = points.first() else {
            return;
        };
        let in_path = self.path.is_some();
        let mut builder = self.path.take().unwrap_or_default();
        let (x, y) = self.map(*first);
        if !in_path || builder.last_point().is_none() {
            builder.move_to(x, y);
        }
        for segment in points[1..].chunks_exact(3) {
            let [a, b, c] = [segment[0], segment[1], segment[2]].map(|point| self.map(point));
            builder.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1);
        }
        if in_path {
            self.path = Some(builder);
        } else {
            self.finish(builder, false, pixmap);
        }
    }

    /// A closed outline of Bezier segments (rectangle, ellipse, rounded
    /// rectangle), drawn with the brush and the pen.
    fn bezier_figure(&mut self, points: &[(f64, f64)], pixmap: &mut tiny_skia::Pixmap) {
        let in_path = self.path.is_some();
        let mut builder = self.path.take().unwrap_or_default();
        let (x, y) = self.map(points[0]);
        builder.move_to(x, y);
        for segment in points[1..].chunks_exact(3) {
            let [a, b, c] = [segment[0], segment[1], segment[2]].map(|point| self.map(point));
            builder.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1);
        }
        builder.close();
        if in_path {
            self.path = Some(builder);
        } else {
            self.finish(builder, true, pixmap);
        }
    }

    fn finish(
        &mut self,
        builder: tiny_skia::PathBuilder,
        filled: bool,
        pixmap: &mut tiny_skia::Pixmap,
    ) {
        let Some(path) = builder.finish() else {
            return;
        };
        let state = self.state.clone();
        if filled {
            self.fill(&path, state.brush, pixmap);
        }
        self.stroke(&path, state.pen, pixmap);
    }

    fn fill(
        &mut self,
        path: &tiny_skia::Path,
        brush: Option<tiny_skia::Color>,
        pixmap: &mut tiny_skia::Pixmap,
    ) {
        let Some(colour) = brush else {
            return;
        };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(colour);
        paint.anti_alias = true;
        pixmap.fill_path(
            path,
            &paint,
            self.state.fill_rule,
            tiny_skia::Transform::identity(),
            None,
        );
        self.drew = true;
    }

    fn stroke(
        &mut self,
        path: &tiny_skia::Path,
        pen: Option<EmfPen>,
        pixmap: &mut tiny_skia::Pixmap,
    ) {
        let Some(pen) = pen else {
            return;
        };
        // A zero width is one device pixel wide, whatever the transform.
        let width = if pen.width <= 0.0 {
            self.scale
        } else {
            (pen.width
                * if pen.geometric {
                    self.length_scale()
                } else {
                    self.scale
                })
            .max(1.0)
        };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(pen.color);
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke {
            width: width as f32,
            line_cap: match pen.style & 0xf00 {
                0x100 => tiny_skia::LineCap::Square,
                0x200 => tiny_skia::LineCap::Butt,
                _ => tiny_skia::LineCap::Round,
            },
            line_join: match pen.style & 0xf000 {
                0x1000 => tiny_skia::LineJoin::Bevel,
                0x2000 => tiny_skia::LineJoin::Miter,
                _ => tiny_skia::LineJoin::Round,
            },
            ..tiny_skia::Stroke::default()
        };
        pixmap.stroke_path(
            path,
            &paint,
            &stroke,
            tiny_skia::Transform::identity(),
            None,
        );
        self.drew = true;
    }

    /// RGB ternary raster operations use the actual destination and solid pattern.
    /// Pixel-center nearest sampling preserves source crop, signs and affine basis.
    fn stretch_dib(&mut self, record: &[u8], pixmap: &mut tiny_skia::Pixmap) -> Option<()> {
        if record.len() < 80 {
            return None;
        }
        let rop = (emf_u32(record, 68)? >> 16) as u8;
        // D is an identity operation even without a source bitmap.
        if rop == 0xaa {
            return Some(());
        }
        let needs_source = ((rop ^ (rop >> 2)) & 0x33) != 0;
        let (bitmap, bottom_up) = if needs_source {
            if emf_u32(record, 64)? != 0 {
                return None;
            }
            let section = |offset, length| {
                let at = usize::try_from(emf_u32(record, offset)?).ok()?;
                let len = usize::try_from(emf_u32(record, length)?).ok()?;
                if at < 80 {
                    return None;
                }
                record.get(at..at.checked_add(len)?)
            };
            let info = section(48, 52)?;
            let bits = section(56, 60)?;
            (Some(emf_dib_pixmap(info, bits)?), emf_i32(info, 8)? > 0)
        } else {
            (None, false)
        };
        let pattern = if (rop & 15) != (rop >> 4) {
            self.state.brush?
        } else {
            tiny_skia::Color::BLACK
        }
        .to_color_u8();
        let p = [pattern.red(), pattern.green(), pattern.blue()];
        let dest = (
            f64::from(emf_i32(record, 24)?),
            f64::from(emf_i32(record, 28)?),
        );
        let size = (
            f64::from(emf_i32(record, 72)?),
            f64::from(emf_i32(record, 76)?),
        );
        let source = (
            f64::from(emf_i32(record, 32)?),
            f64::from(emf_i32(record, 36)?),
        );
        let span = (
            f64::from(emf_i32(record, 40)?),
            f64::from(emf_i32(record, 44)?),
        );
        if needs_source && (span.0 == 0.0 || span.1 == 0.0) || size.0 == 0.0 || size.1 == 0.0 {
            return None;
        }
        let a = self.map(dest);
        let b = self.map((dest.0 + size.0, dest.1));
        let c = self.map((dest.0, dest.1 + size.1));
        let (a, b, c) = (
            (f64::from(a.0), f64::from(a.1)),
            (f64::from(b.0), f64::from(b.1)),
            (f64::from(c.0), f64::from(c.1)),
        );
        let (bx, by, cx, cy) = (b.0 - a.0, b.1 - a.1, c.0 - a.0, c.1 - a.1);
        let determinant = bx * cy - by * cx;
        if ![a.0, a.1, bx, by, cx, cy, determinant]
            .iter()
            .all(|x| x.is_finite())
            || determinant == 0.0
        {
            return None;
        }
        let corners = [a, b, c, (a.0 + bx + cx, a.1 + by + cy)];
        let min_x = corners
            .iter()
            .map(|v| v.0)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as u32;
        let min_y = corners
            .iter()
            .map(|v| v.1)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as u32;
        let max_x = (corners
            .iter()
            .map(|v| v.0)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .max(0.0) as u32)
            .min(pixmap.width());
        let max_y = (corners
            .iter()
            .map(|v| v.1)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .max(0.0) as u32)
            .min(pixmap.height());
        let width = pixmap.width() as usize;
        for y in min_y..max_y {
            for x in min_x..max_x {
                let (dx, dy) = (f64::from(x) + 0.5 - a.0, f64::from(y) + 0.5 - a.1);
                let (u, v) = (
                    (dx * cy - dy * cx) / determinant,
                    (dy * bx - dx * by) / determinant,
                );
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let s = if let Some(bitmap) = &bitmap {
                    let sx = (source.0 + u * span.0).floor();
                    let sy = if bottom_up {
                        f64::from(bitmap.height()) - source.1 - span.1 + v * span.1
                    } else {
                        source.1 + v * span.1
                    }
                    .floor();
                    if sx < 0.0
                        || sy < 0.0
                        || sx >= f64::from(bitmap.width())
                        || sy >= f64::from(bitmap.height())
                    {
                        continue;
                    }
                    let color = bitmap.pixel(sx as u32, sy as u32)?.demultiply();
                    [color.red(), color.green(), color.blue()]
                } else {
                    [0; 3]
                };
                let at = (y as usize * width + x as usize) * 4;
                let d = pixmap.pixels()[at / 4].demultiply();
                let d = [d.red(), d.green(), d.blue()];
                let pixel = &mut pixmap.data_mut()[at..at + 4];
                for channel in 0..3 {
                    pixel[channel] = emf_rop(rop, p[channel], s[channel], d[channel]);
                }
                pixel[3] = 255;
                self.drew = true;
            }
        }
        Some(())
    }
}

/// `a` then `b`, as GDI XFORMs (eM11, eM12, eM21, eM22, eDx, eDy).
fn emf_multiply(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn emf_stock_object(index: u32) -> EmfObject {
    let grey = |level: u8| tiny_skia::Color::from_rgba8(level, level, level, 255);
    match index {
        0 => EmfObject::Brush(Some(tiny_skia::Color::WHITE)),
        1 => EmfObject::Brush(Some(grey(0xc0))),
        2 => EmfObject::Brush(Some(grey(0x80))),
        3 => EmfObject::Brush(Some(grey(0x40))),
        4 => EmfObject::Brush(Some(tiny_skia::Color::BLACK)),
        5 => EmfObject::Brush(None),
        6 => EmfObject::Pen(Some(EmfPen::cosmetic(tiny_skia::Color::WHITE))),
        7 => EmfObject::Pen(Some(EmfPen::cosmetic(tiny_skia::Color::BLACK))),
        8 => EmfObject::Pen(None),
        _ => EmfObject::Other,
    }
}

fn emf_points(record: &[u8], offset: usize, count: usize, wide: bool) -> Option<Vec<(f64, f64)>> {
    let step = if wide { 8 } else { 4 };
    record.get(offset..offset.checked_add(count.checked_mul(step)?)?)?;
    (0..count)
        .map(|index| {
            let at = offset + index * step;
            Some(if wide {
                (
                    f64::from(emf_i32(record, at)?),
                    f64::from(emf_i32(record, at + 4)?),
                )
            } else {
                (
                    f64::from(emf_i16(record, at)?),
                    f64::from(emf_i16(record, at + 2)?),
                )
            })
        })
        .collect()
}

/// The outline of EMR_ELLIPSE (42), EMR_RECTANGLE (43) or EMR_ROUNDRECT (44)
/// as a start point and cubic Bezier segments, in logical coordinates, so a
/// rotating world transform keeps its shape.
fn emf_box_outline(
    kind: u32,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    corner: (f64, f64),
) -> Vec<(f64, f64)> {
    const KAPPA: f64 = 0.552_284_749_830_793_4;
    let line = |from: (f64, f64), to: (f64, f64)| {
        [
            (
                from.0 + (to.0 - from.0) / 3.0,
                from.1 + (to.1 - from.1) / 3.0,
            ),
            (
                from.0 + (to.0 - from.0) * 2.0 / 3.0,
                from.1 + (to.1 - from.1) * 2.0 / 3.0,
            ),
            to,
        ]
    };
    let (rx, ry) = match kind {
        42 => ((right - left) / 2.0, (bottom - top) / 2.0),
        44 => (
            (corner.0 / 2.0).min((right - left) / 2.0),
            (corner.1 / 2.0).min((bottom - top) / 2.0),
        ),
        _ => (0.0, 0.0),
    };
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    let mut points = vec![(left + rx, top)];
    let push_line = |points: &mut Vec<(f64, f64)>, to: (f64, f64)| {
        let from = *points.last().expect("outline has a start");
        points.extend(line(from, to));
    };
    push_line(&mut points, (right - rx, top));
    points.extend([
        (right - rx + kx, top),
        (right, top + ry - ky),
        (right, top + ry),
    ]);
    push_line(&mut points, (right, bottom - ry));
    points.extend([
        (right, bottom - ry + ky),
        (right - rx + kx, bottom),
        (right - rx, bottom),
    ]);
    push_line(&mut points, (left + rx, bottom));
    points.extend([
        (left + rx - kx, bottom),
        (left, bottom - ry + ky),
        (left, bottom - ry),
    ]);
    push_line(&mut points, (left, top + ry));
    points.extend([
        (left, top + ry - ky),
        (left + rx - kx, top),
        (left + rx, top),
    ]);
    points
}

/// Every standard ternary ROP is an eight-entry Boolean table indexed P,S,D.
fn emf_rop(rop: u8, p: u8, s: u8, d: u8) -> u8 {
    let mut result = 0;
    for index in 0..8 {
        if rop & (1 << index) != 0 {
            result |= (if index & 4 != 0 { p } else { !p })
                & (if index & 2 != 0 { s } else { !s })
                & (if index & 1 != 0 { d } else { !d });
        }
    }
    result
}
fn emf_dib_pixmap(info: &[u8], bits: &[u8]) -> Option<tiny_skia::Pixmap> {
    let header = usize::try_from(emf_u32(info, 0)?).ok()?;
    if header < 40 {
        return None;
    }
    info.get(..header)?;
    let (width, height) = (emf_i32(info, 4)?, emf_i32(info, 8)?);
    if width <= 0 || height == 0 || info.get(12..14)? != 1u16.to_le_bytes() {
        return None;
    }
    let (width, rows) = (width as u32, height.unsigned_abs());
    let bytes = emf_rgba_bytes(width, rows)?;
    let depth = u16::from_le_bytes(info.get(14..16)?.try_into().ok()?);
    let compression = emf_u32(info, 16)?;
    if !matches!(depth, 1 | 4 | 8 | 24 | 32)
        || !(compression == 0 || compression == 3 && depth == 32)
    {
        return None;
    }
    let mut masks = [0x00ff0000u32, 0x0000ff00, 0x000000ff];
    if compression == 3 {
        for (i, mask) in masks.iter_mut().enumerate() {
            *mask = emf_u32(info, 40 + i * 4)?;
            if *mask == 0
                || (*mask >> mask.trailing_zeros()).count_ones()
                    != (*mask >> mask.trailing_zeros()).ilog2() + 1
            {
                return None;
            }
        }
        if masks[0] & masks[1] != 0 || masks[0] & masks[2] != 0 || masks[1] & masks[2] != 0 {
            return None;
        }
    }
    let colors = emf_u32(info, 32)?;
    let palette_count = if depth <= 8 {
        let limit = 1u32 << depth;
        if colors > limit {
            return None;
        }
        if colors == 0 { limit } else { colors }
    } else {
        0
    };
    let palette = info.get(header..header.checked_add(palette_count as usize * 4)?)?;
    let stride = (width as usize)
        .checked_mul(usize::from(depth))?
        .checked_add(31)?
        .checked_div(32)?
        .checked_mul(4)?;
    bits.get(..stride.checked_mul(rows as usize)?)?;
    let mut rgba = Vec::with_capacity(bytes);
    for y in 0..rows as usize {
        let row = if height > 0 { rows as usize - 1 - y } else { y };
        let line = &bits[row * stride..(row + 1) * stride];
        for x in 0..width as usize {
            let rgb = match depth {
                24 => [line[x * 3 + 2], line[x * 3 + 1], line[x * 3]],
                32 => {
                    let value = emf_u32(line, x * 4)?;
                    masks.map(|mask| {
                        let shift = mask.trailing_zeros();
                        let max = mask >> shift;
                        (((u64::from((value & mask) >> shift) * 255) + u64::from(max) / 2)
                            / u64::from(max)) as u8
                    })
                }
                _ => {
                    let bit = x * usize::from(depth);
                    let index = (line[bit / 8] >> (8 - usize::from(depth) - bit % 8))
                        & ((1u16 << depth) - 1) as u8;
                    let at = usize::from(index) * 4;
                    let color = palette.get(at..at + 3)?;
                    [color[2], color[1], color[0]]
                }
            };
            rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(width, rows)?)
}

fn paeth_predictor(a: i32, b: i32, c: i32) -> u8 {
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

/// The size an oversized image is averaged down to: the shown size, never
/// above the stored one, and within [`MAX_DECODED_BYTES`] as RGBA.
fn bounded_target(target: ImageTarget, width: usize, height: usize) -> (usize, usize) {
    let mut target_width = (target.width_px as usize).clamp(1, width);
    let mut target_height = (target.height_px as usize).clamp(1, height);
    let bytes = target_width * target_height * 4;
    if bytes > MAX_DECODED_BYTES {
        let shrink = (MAX_DECODED_BYTES as f64 / bytes as f64).sqrt();
        target_width = ((target_width as f64 * shrink) as usize).max(1);
        target_height = ((target_height as f64 * shrink) as usize).max(1);
    }
    (target_width, target_height)
}

/// Decodes a non-interlaced 8-bit PNG too large to hold whole: the zlib
/// stream is inflated in chunks, each scanline is unfiltered against the one
/// before and added to the output pixel it falls in, and the averages are
/// written a row of output at a time. Memory is the output plus a few rows.
fn decode_png_downsampled(
    idat_chunks: &[&[u8]],
    (width, height): (usize, usize),
    (channels, color_type): (usize, u8),
    (palette, palette_alpha): (&[u8], &[u8]),
    target: ImageTarget,
) -> Option<DecodedImage> {
    use miniz_oxide::DataFormat;
    use miniz_oxide::MZFlush;
    use miniz_oxide::MZStatus;
    use miniz_oxide::inflate::stream::{InflateState, inflate};

    if color_type == 3 && palette.len() < 3 {
        return None;
    }
    let (target_width, target_height) = bounded_target(target, width, height);
    let stride = width.checked_mul(channels)?;
    let gray = matches!(color_type, 0 | 4);
    let bytes_per_pixel = if gray { 1 } else { 3 };
    // The output pixel of each source column.
    let column_cell: Vec<u32> = (0..width)
        .map(|x| ((x as u64 * target_width as u64) / width as u64) as u32)
        .collect();

    let mut colour = Vec::with_capacity(target_width * target_height * bytes_per_pixel);
    let mut alpha = Vec::with_capacity(target_width * target_height);
    let mut transparent = false;
    // Sums of premultiplied channels and of alpha per output column, for the
    // source rows that fall in the output row being built.
    let mut sums = vec![[0u64; 4]; target_width];
    let mut counts = vec![0u32; target_width];
    let mut current_row = 0usize;
    let mut flush = |sums: &mut [[u64; 4]], counts: &mut [u32]| {
        for (sum, count) in sums.iter_mut().zip(counts.iter_mut()) {
            let weight = sum[3];
            let pixels = u64::from(*count).max(1);
            let mean = |total: u64| {
                if weight == 0 {
                    0
                } else {
                    ((total * 2 + weight) / (weight * 2)).min(255) as u8
                }
            };
            if gray {
                colour.push(mean(sum[0]));
            } else {
                colour.extend_from_slice(&[mean(sum[0]), mean(sum[1]), mean(sum[2])]);
            }
            let coverage = ((weight * 2 + pixels) / (pixels * 2)).min(255) as u8;
            transparent |= coverage != 255;
            alpha.push(coverage);
            *sum = [0; 4];
            *count = 0;
        }
    };

    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let mut output = vec![0u8; 64 * 1024];
    let mut line: Vec<u8> = Vec::with_capacity(stride + 1);
    let mut previous = vec![0u8; stride];
    let mut row = vec![0u8; stride];
    let mut y = 0usize;
    'chunks: for chunk in idat_chunks {
        let mut input: &[u8] = chunk;
        loop {
            let result = inflate(&mut state, input, &mut output, MZFlush::None);
            input = &input[result.bytes_consumed..];
            let mut produced = &output[..result.bytes_written];
            while !produced.is_empty() && y < height {
                let take = (stride + 1 - line.len()).min(produced.len());
                line.extend_from_slice(&produced[..take]);
                produced = &produced[take..];
                if line.len() < stride + 1 {
                    continue;
                }
                // A filter byte past 4 reads as none, as in a whole decode.
                let filter = if line[0] > 4 { 0 } else { line[0] };
                unfilter_png_row(&line[1..], &previous, &mut row, channels, filter)?;
                line.clear();
                let output_row = ((y as u64 * target_height as u64) / height as u64) as usize;
                while current_row < output_row {
                    flush(&mut sums, &mut counts);
                    current_row += 1;
                }
                for (x, &cell) in column_cell.iter().enumerate() {
                    let pixel = &row[x * channels..(x + 1) * channels];
                    let (r, g, b, a) = match color_type {
                        0 => (pixel[0], pixel[0], pixel[0], 255),
                        2 => (pixel[0], pixel[1], pixel[2], 255),
                        3 => {
                            let index = usize::from(pixel[0]);
                            let rgb = palette.get(index * 3..index * 3 + 3).unwrap_or(&[0, 0, 0]);
                            let a = palette_alpha.get(index).copied().unwrap_or(255);
                            (rgb[0], rgb[1], rgb[2], a)
                        }
                        4 => (pixel[0], pixel[0], pixel[0], pixel[1]),
                        _ => (pixel[0], pixel[1], pixel[2], pixel[3]),
                    };
                    let weight = u64::from(a);
                    let sum = &mut sums[cell as usize];
                    sum[0] += u64::from(r) * weight;
                    sum[1] += u64::from(g) * weight;
                    sum[2] += u64::from(b) * weight;
                    sum[3] += weight;
                    counts[cell as usize] += 1;
                }
                std::mem::swap(&mut row, &mut previous);
                y += 1;
            }
            if y >= height || matches!(result.status, Ok(MZStatus::StreamEnd)) {
                break 'chunks;
            }
            match result.status {
                Ok(_) if result.bytes_consumed > 0 || result.bytes_written > 0 => {}
                // The chunk is spent: the stream goes on in the next one.
                Ok(_) | Err(miniz_oxide::MZError::Buf) => continue 'chunks,
                Err(_) => return None,
            }
        }
    }
    if y < height {
        return None;
    }
    while current_row < target_height {
        flush(&mut sums, &mut counts);
        current_row += 1;
    }
    Some(DecodedImage {
        data: colour,
        alpha: transparent.then_some(alpha),
        width: target_width as u32,
        height: target_height as u32,
        color_space: if gray { "DeviceGray" } else { "DeviceRGB" },
        is_jpeg: false,
    })
}

/// The most output pixels of an oversized PNG read by [`decode_png_expanded`],
/// whose accumulator holds a sum per output pixel because the rows of an
/// interlaced image arrive in passes, not in order.
const MAX_EXPANDED_TARGET_PIXELS: usize = 2 * 1024 * 1024;

/// Decodes a PNG the streaming decoder above does not take: 16-bit and
/// 1, 2 and 4-bit images (scaled to 8 bits and expanded to colour), and an
/// interlaced image over [`MAX_DECODED_BYTES`]. What fits is decoded whole.
/// A larger image is read row by row (each Adam7 row at its pass and line)
/// and every pixel is added to the output pixel it falls in, so memory is
/// the output plus a row.
fn decode_png_expanded(data: &[u8], target: Option<ImageTarget>) -> Option<DecodedImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = {
        let info = reader.info();
        (info.width as usize, info.height as usize)
    };
    let interlaced = reader.info().interlaced;
    let (color, depth) = reader.output_color_type();
    if depth != png::BitDepth::Eight || width == 0 || height == 0 {
        return None;
    }
    let channels = color.samples();
    let gray = matches!(
        color,
        png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha
    );
    let has_alpha = matches!(color, png::ColorType::GrayscaleAlpha | png::ColorType::Rgba);
    // (red, green, blue, alpha) of one output sample.
    let rgba = |pixel: &[u8]| match color {
        png::ColorType::Grayscale => (pixel[0], pixel[0], pixel[0], 255),
        png::ColorType::GrayscaleAlpha => (pixel[0], pixel[0], pixel[0], pixel[1]),
        png::ColorType::Rgb => (pixel[0], pixel[1], pixel[2], 255),
        _ => (pixel[0], pixel[1], pixel[2], pixel[3]),
    };
    let pixels = width.checked_mul(height)?;
    if pixels.checked_mul(4)? <= MAX_DECODED_BYTES {
        let mut buffer = vec![0u8; reader.output_buffer_size()?];
        reader.next_frame(&mut buffer).ok()?;
        let mut colour = Vec::with_capacity(pixels * if gray { 1 } else { 3 });
        let mut alpha = Vec::with_capacity(if has_alpha { pixels } else { 0 });
        for pixel in buffer.chunks_exact(channels).take(pixels) {
            let (r, g, b, a) = rgba(pixel);
            if gray {
                colour.push(r);
            } else {
                colour.extend_from_slice(&[r, g, b]);
            }
            if has_alpha {
                alpha.push(a);
            }
        }
        let transparent = has_alpha && alpha.iter().any(|&a| a != 255);
        return Some(DecodedImage {
            data: colour,
            alpha: transparent.then_some(alpha),
            width: width as u32,
            height: height as u32,
            color_space: if gray { "DeviceGray" } else { "DeviceRGB" },
            is_jpeg: false,
        });
    }

    let (mut target_width, mut target_height) = bounded_target(
        target.unwrap_or(ImageTarget {
            width_px: 1,
            height_px: 1,
        }),
        width,
        height,
    );
    if target_width * target_height > MAX_EXPANDED_TARGET_PIXELS {
        let shrink =
            (MAX_EXPANDED_TARGET_PIXELS as f64 / (target_width * target_height) as f64).sqrt();
        target_width = ((target_width as f64 * shrink) as usize).max(1);
        target_height = ((target_height as f64 * shrink) as usize).max(1);
    }
    // Sums of premultiplied channels and of alpha, and a count, per output pixel.
    let mut sums = vec![[0u64; 4]; target_width * target_height];
    let mut counts = vec![0u32; target_width * target_height];
    let column_cell: Vec<usize> = (0..width)
        .map(|x| ((x as u64 * target_width as u64) / width as u64) as usize)
        .collect();
    let mut add = |x: usize, y: usize, pixel: &[u8]| {
        let row = ((y as u64 * target_height as u64) / height as u64) as usize;
        let cell = row * target_width + column_cell[x];
        let (r, g, b, a) = rgba(pixel);
        let weight = u64::from(a);
        let sum = &mut sums[cell];
        sum[0] += u64::from(r) * weight;
        sum[1] += u64::from(g) * weight;
        sum[2] += u64::from(b) * weight;
        sum[3] += weight;
        counts[cell] += 1;
    };
    if interlaced {
        // The Adam7 passes in the order the rows come: first column and
        // row, then the step of each.
        const PASSES: [(usize, usize, usize, usize); 7] = [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];
        for (x0, y0, dx, dy) in PASSES {
            if x0 >= width || y0 >= height {
                continue;
            }
            let pass_width = (width - 1 - x0) / dx + 1;
            for y in (y0..height).step_by(dy) {
                let row = reader.next_interlaced_row().ok()??;
                let row = row.data();
                if row.len() != pass_width * channels {
                    return None;
                }
                for (column, pixel) in row.chunks_exact(channels).enumerate() {
                    add(x0 + column * dx, y, pixel);
                }
            }
        }
    } else {
        for y in 0..height {
            let row = reader.next_row().ok()??;
            if row.data().len() != width * channels {
                return None;
            }
            for (x, pixel) in row.data().chunks_exact(channels).enumerate() {
                add(x, y, pixel);
            }
        }
    }
    let mut colour = Vec::with_capacity(sums.len() * if gray { 1 } else { 3 });
    let mut alpha = Vec::with_capacity(sums.len());
    let mut transparent = false;
    for (sum, &count) in sums.iter().zip(&counts) {
        let weight = sum[3];
        let pixels = u64::from(count).max(1);
        let mean = |total: u64| {
            if weight == 0 {
                0
            } else {
                ((total * 2 + weight) / (weight * 2)).min(255) as u8
            }
        };
        if gray {
            colour.push(mean(sum[0]));
        } else {
            colour.extend_from_slice(&[mean(sum[0]), mean(sum[1]), mean(sum[2])]);
        }
        let coverage = ((weight * 2 + pixels) / (pixels * 2)).min(255) as u8;
        transparent |= coverage != 255;
        alpha.push(coverage);
    }
    Some(DecodedImage {
        data: colour,
        alpha: transparent.then_some(alpha),
        width: target_width as u32,
        height: target_height as u32,
        color_space: if gray { "DeviceGray" } else { "DeviceRGB" },
        is_jpeg: false,
    })
}

/// Averages packed 8-bit RGB down to `target_width` by `target_height`.
pub(crate) fn downsample_rgb(
    rgb: &[u8],
    (width, height): (usize, usize),
    (target_width, target_height): (usize, usize),
) -> Vec<u8> {
    let mut output = Vec::with_capacity(target_width * target_height * 3);
    let mut sums = vec![[0u64; 3]; target_width];
    let mut counts = vec![0u64; target_width];
    let mut current_row = 0usize;
    let mut flush = |sums: &mut [[u64; 3]], counts: &mut [u64]| {
        for (sum, count) in sums.iter_mut().zip(counts.iter_mut()) {
            let pixels = (*count).max(1);
            for total in *sum {
                output.push(((total * 2 + pixels) / (pixels * 2)).min(255) as u8);
            }
            *sum = [0; 3];
            *count = 0;
        }
    };
    for (y, source_row) in rgb.chunks_exact(width * 3).take(height).enumerate() {
        let output_row = ((y as u64 * target_height as u64) / height as u64) as usize;
        while current_row < output_row {
            flush(&mut sums, &mut counts);
            current_row += 1;
        }
        for (x, pixel) in source_row.chunks_exact(3).enumerate() {
            let cell = ((x as u64 * target_width as u64) / width as u64) as usize;
            for channel in 0..3 {
                sums[cell][channel] += u64::from(pixel[channel]);
            }
            counts[cell] += 1;
        }
    }
    while current_row < target_height {
        flush(&mut sums, &mut counts);
        current_row += 1;
    }
    output
}

/// The pixel size an image shown `width_pt` by `height_pt` points needs at
/// `dpi` dots per inch.
pub(crate) fn target_at(width_pt: f64, height_pt: f64, dpi: f64) -> ImageTarget {
    let pixels = |points: f64| {
        (points.abs() / 72.0 * dpi)
            .ceil()
            .clamp(1.0, u32::MAX as f64) as u32
    };
    ImageTarget {
        width_px: pixels(width_pt),
        height_px: pixels(height_pt),
    }
}

/// Says, for each picture of `layout` no decoder here draws, which page shows
/// it and why it is left out: `page 2: picture left out of the render: ...`.
/// Each picture is named once a page.
pub fn undrawn_image_diagnostics(
    layout: &oxoffice_layout::LayoutResult,
) -> Vec<oxoffice_layout::Diagnostic> {
    undrawn_image_diagnostics_named(layout, &|_| None)
}

/// [`undrawn_image_diagnostics`] naming each picture with `name_of`, which
/// gives the name its owner knows it by from the identity of its bytes.
pub fn undrawn_image_diagnostics_named(
    layout: &oxoffice_layout::LayoutResult,
    name_of: &dyn Fn(oxoffice_layout::MediaId) -> Option<String>,
) -> Vec<oxoffice_layout::Diagnostic> {
    use std::collections::HashMap;
    let mut verdicts: HashMap<oxoffice_layout::MediaId, Option<String>> = HashMap::new();
    let mut diagnostics = Vec::new();
    for page in &layout.pages {
        let mut named = Vec::new();
        oxoffice_layout::walk(&page.elements, &mut |element, _| {
            let oxoffice_layout::PositionedElement::Image {
                data,
                content_type,
                media_id,
                ..
            } = element
            else {
                return;
            };
            if data.is_empty() || named.contains(media_id) {
                return;
            }
            let verdict = verdicts.entry(*media_id).or_insert_with(|| {
                match classify_image_draw(data, content_type) {
                    ImageDrawClass::Drawn => None,
                    ImageDrawClass::UnsupportedFormat { kind } => {
                        Some(format!("uses unsupported image format {kind}"))
                    }
                    ImageDrawClass::CouldNotDecode => Some("could not be decoded".to_owned()),
                    ImageDrawClass::NotThisDecoder => Some(not_drawn_reason(data)),
                }
            });
            if let Some(reason) = verdict {
                named.push(*media_id);
                let subject = match name_of(*media_id) {
                    Some(name) => format!("picture `{name}`"),
                    None => "picture".to_owned(),
                };
                diagnostics.push(
                    oxoffice_layout::Diagnostic::left_out(&subject, reason)
                        .at(&format!("page {}", page.page_number)),
                );
            }
        });
    }
    diagnostics
}

/// The notes for what a raster render (PNG, JPEG, TIFF) of `pages` leaves out
/// that a PDF draws: a JPEG over [`MAX_JPEG_PIXELS`] that even the reduced
/// decode cannot hold (see [`plan_scaled_jpeg`]). Each picture is named once a page, as
/// `page 2: picture left out of the render: ...`.
pub fn raster_left_out_diagnostics(
    layout: &oxoffice_layout::LayoutResult,
    pages: &[usize],
) -> Vec<oxoffice_layout::Diagnostic> {
    let mut diagnostics = Vec::new();
    for page in pages.iter().filter_map(|index| layout.pages.get(*index)) {
        let mut named = Vec::new();
        oxoffice_layout::walk(&page.elements, &mut |element, _| {
            let oxoffice_layout::PositionedElement::Image { data, media_id, .. } = element else {
                return;
            };
            if named.contains(media_id) || ImageFormat::sniff(data) != Some(ImageFormat::Jpeg) {
                return;
            }
            let limits = JpegLimits::DEFAULT;
            let over = oxoffice_media::probe(data).is_some_and(|info| {
                u64::from(info.width_px) * u64::from(info.height_px) > limits.full_pixels
            }) && plan_scaled_jpeg_bytes(
                data,
                ImageTarget {
                    width_px: 1,
                    height_px: 1,
                },
                limits,
            )
            .is_none();
            if over {
                named.push(*media_id);
                diagnostics.push(
                    oxoffice_layout::Diagnostic::left_out(
                        "picture",
                        "is a JPEG over 64 megapixels too large for an image render to decode even at 1/8 scale (a PDF draws it)",
                    )
                    .at(&format!("page {}", page.page_number)),
                );
            }
        });
    }
    diagnostics
}

#[cfg(test)]
mod downsampling_tests {
    use super::*;

    fn chunk(kind: &[u8], payload: &[u8]) -> Vec<u8> {
        let mut bytes = (payload.len() as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(payload);
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in kind.iter().chain(payload) {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        bytes.extend_from_slice(&(!crc).to_be_bytes());
        bytes
    }

    /// An 8-bit PNG of `rows` (filter byte included in each), its IDAT cut in
    /// `pieces` chunks.
    fn png(width: u32, height: u32, color_type: u8, rows: &[u8], pieces: usize) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = [width.to_be_bytes(), height.to_be_bytes()].concat();
        header.extend_from_slice(&[8, color_type, 0, 0, 0]);
        bytes.extend(chunk(b"IHDR", &header));
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(rows, 1);
        for part in packed.chunks(packed.len().div_ceil(pieces)) {
            bytes.extend(chunk(b"IDAT", part));
        }
        bytes.extend(chunk(b"IEND", &[]));
        bytes
    }

    fn target(width_px: u32, height_px: u32) -> Option<ImageTarget> {
        Some(ImageTarget {
            width_px,
            height_px,
        })
    }

    #[test]
    fn a_png_over_the_bound_is_averaged_to_the_size_it_is_shown_at() {
        // 4100 x 4100 grey is 67.2 MB as RGBA, over the 64 MiB bound; the
        // left half is black and the right half white.
        let side = 4100usize;
        let row: Vec<u8> = std::iter::once(0)
            .chain((0..side).map(|x| if x < side / 2 { 0 } else { 255 }))
            .collect();
        let rows = row.repeat(side);
        let data = png(side as u32, side as u32, 0, &rows, 3);
        let decoded = decode_image(&data, "image/png", target(4, 2)).unwrap();
        assert_eq!((decoded.width, decoded.height), (4, 2));
        assert_eq!(decoded.color_space, "DeviceGray");
        assert_eq!(decoded.data, [0, 0, 255, 255, 0, 0, 255, 255]);
        // Classification reads the whole stream within bounds, too.
        assert_eq!(
            classify_image_draw(&data, "image/png"),
            ImageDrawClass::Drawn
        );
    }

    /// Gray 8-bit pixels of a `side` square, black on the left half and
    /// white on the right, as the filtered scanlines of each Adam7 pass.
    fn adam7_halves(side: usize) -> Vec<u8> {
        let mut rows = Vec::new();
        for (x0, y0, dx, dy) in [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ] {
            for _ in (y0..side).step_by(dy) {
                rows.push(0);
                rows.extend(
                    (x0..side)
                        .step_by(dx)
                        .map(|x| if x < side / 2 { 0 } else { 255 }),
                );
            }
        }
        rows
    }

    #[test]
    fn an_interlaced_png_over_the_bound_is_averaged_to_the_size_it_is_shown_at() {
        let side = 4100usize;
        let mut data = png(side as u32, side as u32, 0, &adam7_halves(side), 3);
        // Interlace method 1, in a header whose checksum is written again.
        data[28] = 1;
        let header = chunk(b"IHDR", &data[16..29]);
        data[8..33].copy_from_slice(&header);
        let decoded = decode_image(&data, "image/png", target(4, 2)).unwrap();
        assert_eq!((decoded.width, decoded.height), (4, 2));
        assert_eq!(decoded.data, [0, 0, 255, 255, 0, 0, 255, 255]);
        assert_eq!(
            classify_image_draw(&data, "image/png"),
            ImageDrawClass::Drawn
        );
    }

    /// A PNG of the `png` crate: `color`, `depth` and the raw `rows`.
    fn encoded(
        (width, height): (u32, u32),
        color: png::ColorType,
        depth: png::BitDepth,
        palette: Option<&[u8]>,
        rows: &[u8],
    ) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        if let Some(palette) = palette {
            encoder.set_palette(palette.to_vec());
        }
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(rows).unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[test]
    fn png_depths_other_than_eight_bits_are_scaled_and_drawn() {
        // 2 x 1 pixels: (stored image, expected colour data, colour space)
        let cases = [
            (
                encoded(
                    (2, 1),
                    png::ColorType::Rgb,
                    png::BitDepth::Sixteen,
                    None,
                    &[
                        0xFF, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00,
                    ],
                ),
                vec![255, 128, 0, 0, 255, 0],
                "DeviceRGB",
            ),
            (
                encoded(
                    (2, 1),
                    png::ColorType::Indexed,
                    png::BitDepth::Four,
                    Some(&[255, 0, 0, 0, 0, 255]),
                    &[0x01],
                ),
                vec![255, 0, 0, 0, 0, 255],
                "DeviceRGB",
            ),
            (
                encoded(
                    (2, 1),
                    png::ColorType::Grayscale,
                    png::BitDepth::One,
                    None,
                    &[0b0100_0000],
                ),
                vec![0, 255],
                "DeviceGray",
            ),
        ];
        for (data, colours, space) in cases {
            assert_eq!(
                classify_image_draw(&data, "image/png"),
                ImageDrawClass::Drawn
            );
            let decoded = decode_image(&data, "image/png", None).unwrap();
            assert_eq!((decoded.width, decoded.height), (2, 1));
            assert_eq!(decoded.data, colours);
            assert_eq!(decoded.color_space, space);
        }
    }

    #[test]
    fn a_sixteen_bit_png_over_the_bound_is_averaged_to_the_size_it_is_shown_at() {
        let side = 4100usize;
        let row: Vec<u8> = (0..side)
            .flat_map(|x| if x < side / 2 { [0, 0] } else { [255, 255] })
            .collect();
        let data = encoded(
            (side as u32, side as u32),
            png::ColorType::Grayscale,
            png::BitDepth::Sixteen,
            None,
            &row.repeat(side),
        );
        let decoded = decode_image(&data, "image/png", target(4, 2)).unwrap();
        assert_eq!((decoded.width, decoded.height), (4, 2));
        assert_eq!(decoded.data, [0, 0, 255, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn a_jpeg_over_64_megapixels_stays_in_a_pdf_as_it_is() {
        // A real 8 x 8 JPEG whose frame header claims 9000 x 9000: a PDF
        // carries the bytes and decodes none of it.
        let mut data = Vec::new();
        jpeg_encoder::Encoder::new(&mut data, 80)
            .encode(&[128; 8 * 8 * 3], 8, 8, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        let sof = data
            .windows(2)
            .position(|pair| pair == [0xFF, 0xC0])
            .unwrap();
        data[sof + 5..sof + 9].copy_from_slice(&[0x23, 0x28, 0x23, 0x28]);
        assert_eq!(
            classify_image_draw(&data, "image/jpeg"),
            ImageDrawClass::Drawn
        );
        let decoded = decode_image(&data, "image/jpeg", None).unwrap();
        assert!(decoded.is_jpeg);
        assert_eq!((decoded.width, decoded.height), (9000, 9000));
        assert_eq!(decoded.data, data);
    }

    #[test]
    fn row_by_row_decoding_keeps_every_pixel_of_a_whole_decode() {
        // 7 x 5 RGBA with a different filter on each row and the stream cut
        // inside rows: a target of the stored size changes nothing.
        let (width, height) = (7usize, 5usize);
        let mut rows = Vec::new();
        for y in 0..height {
            rows.push((y % 5) as u8);
            rows.extend((0..width * 4).map(|i| (i * 37 + y * 11) as u8 | 1));
        }
        let data = png(width as u32, height as u32, 6, &rows, 4);
        let whole = decode_png(&data, None).unwrap();
        let mut chunks: Vec<&[u8]> = Vec::new();
        let mut offset = 33;
        while offset < data.len() {
            let length = u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
            if &data[offset + 4..offset + 8] == b"IDAT" {
                chunks.push(&data[offset + 8..offset + 8 + length]);
            }
            offset += length + 12;
        }
        let streamed = decode_png_downsampled(
            &chunks,
            (width, height),
            (4, 6),
            (&[], &[]),
            ImageTarget {
                width_px: width as u32,
                height_px: height as u32,
            },
        )
        .unwrap();
        // The colour of a fully transparent pixel is not kept.
        let mut expected = whole.data.clone();
        for (pixel, alpha) in expected
            .chunks_exact_mut(3)
            .zip(whole.alpha.as_ref().unwrap())
        {
            if *alpha == 0 {
                pixel.fill(0);
            }
        }
        assert_eq!(streamed.data, expected);
        assert_eq!(streamed.alpha, whole.alpha);
    }
}
