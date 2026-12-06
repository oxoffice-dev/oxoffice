---
date: 2026-12-06
status: accepted
scope: render, docx, pptx, xlsx
---

# A JPEG over 64 megapixels is drawn in an image render

## Context

Issue #918. The raster render decodes a JPEG with zune-jpeg, which has no
scaled or strip decode: it holds the whole image at three bytes a pixel. Since
#914 a JPEG over 64 Mpx (192 MiB) was left out of a PNG, JPEG or TIFF render
with a note and three limitations (docx, pptx, xlsx); a PDF carries the JPEG
untouched. zune-jpeg 0.5.15 offers no reduced decode (checked in its source:
`decode`, `decode_into`, headers, no scale, no row callback).

## Decision

- Above 64 Mpx only, decode with `jpeg-decoder` (`=0.3.2`, MIT OR Apache-2.0,
  no dependencies with `default-features = false`, so no rayon and nothing to
  change for wasm), which scales the IDCT to 1/2, 1/4 or 1/8 while decoding.
  The main decoder is unchanged: renders of a JPEG up to 64 Mpx are identical
  to before.
- Scale: the most reduced one that still gives at least the displayed pixels
  (render dpi x displayed size) on both axes, then the existing averaging
  (`downsample_rgb`) brings it to the displayed size.
- Hard ceilings, all in `image.rs`: the scaled image's RGB bytes at most
  64 MiB (`MAX_JPEG_SCALED_BYTES`; the scale is made more reduced to fit,
  1/8 of a 65535 x 65535 JPEG is the first that does not); a progressive JPEG
  keeps every DCT coefficient while decoding, so its estimated coefficients
  (2 bytes a sample, no chroma subsampling assumed) at most 512 MiB
  (`MAX_JPEG_PROGRESSIVE_BYTES`, about 89 Mpx in colour).
- Above a ceiling, or for a four-channel (CMYK) JPEG, the picture is left out
  with the existing note; the three limitations are removed. A PDF still
  carries it.

## Plan

One PR: `plan_scaled_jpeg` and `decode_scaled_jpeg`, the raster path, the
note, tests (scale choice and ceilings as unit tests, a drawn pixel through a
lowered limit, an 8200 x 8200 JPEG drawn by docx, pptx and xlsx, one beyond the
ceiling left out), ARCHITECTURE.md, the limitations removed.

## Links

- Issue #918; #914 and `specs/2026-12-05-render-left-out-pictures.md`.
