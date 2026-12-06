---
date: 2026-12-06
status: accepted
scope: render, docx, pptx, xlsx
---

# A JPEG over 64 megapixels is drawn in an image render

## Context

Issue #918. The raster render decoded a JPEG whole (three bytes a pixel), so
since #914 a JPEG over 64 Mpx (192 MiB) was left out of a PNG, JPEG or TIFF
render with a note and three limitations (docx, pptx, xlsx); a PDF carries the
JPEG untouched. zune-jpeg 0.5.15 offers no row or strip decode. zune-jpeg
0.5.16-rc3 adds raw output one iMCU row at a time
(`JpegDecoder::raw_output()`, `RawDecodeSession::decode_next_imcu_row`).

## Decision

- One decoder: zune-jpeg, moved to 0.5.16-rc3 (the user's decision; a second
  decoder, `jpeg-decoder` with scaled IDCT, was tried and dropped). The main
  decoder moves with it: every JPEG render below 64 Mpx stays pixel-identical,
  with one exception that is a fix: a CMYK JPEG, which 0.5.15 drew as white
  stripes (a CMYK to RGBA bug) and the rc draws right (checked by the render
  baselines, the picture tests and a byte comparison of 84 renders in review).
- Up to 64 Mpx nothing changes. Above it (`MAX_JPEG_PIXELS`) the JPEG is read
  strip by strip: each iMCU row is upsampled (nearest), converted to RGB as
  zune-jpeg's own full decode does (YCbCr per JFIF in its fixed-point
  constants, grayscale, RGB, CMYK and YCCK per the Adobe APP14 transform, as
  `blinn(c, k)`), and added to the box average of the output grid
  (`RgbAverager`, shared with the PNG path). Memory is the output grid plus one
  strip, with no scale ceiling: CMYK and YCCK are drawn too.
- A progressive or multi-scan JPEG keeps every DCT coefficient (two bytes a
  sample, the exact plane sizes from the decoder's layout) before its first
  row. Ceiling `MAX_JPEG_COEFFICIENT_BYTES` = 512 MiB (about 170 Mpx in 4:2:0
  colour); above it the picture is left out with the existing note. The
  measured process peak is about twice the ceiling: 1.08 GB for a 13000 x 13000
  progressive 4:2:0 JPEG (just under it), 669 MB for 10000 x 10000; a baseline
  8200 x 8200 JPEG peaks at 94 MB.
- Plausibility: every 8 x 8 block costs at least one bit of entropy-coded data
  (a baseline block two or more), so a file shorter than `blocks / 8` bytes,
  blocks counted from the declared planes, cannot hold the picture it declares
  and is left out with the note before any decoding. A baseline 65535 x 65535
  header over 20 bytes of data otherwise spun for 17 s. A DNL
  image (height set after the scan) is refused by the raw output and also
  left out. A PDF still carries all of these.
- Fidelity: against zune-jpeg's full decode averaged the same way the strip
  path is exact without chroma subsampling and within 1 level on smooth
  4:2:0 and 4:2:2 content. Chroma is replicated, not triangle-filtered as the
  full decode does, so a hard colour edge that falls inside an averaging cell
  can differ by about 10 levels in that cell.
- Version pin: resvg asks for `zune-jpeg ^0.5.9`, which a pre-release never
  satisfies, and two zune-jpeg versions cannot share the 0.5 range. The
  workspace therefore patches `zune-jpeg` to `vendor/zune-jpeg`, the rc3
  source unchanged but for its version, written 0.5.16, and pins `=0.5.16`.
  The workspace dependency names the path too, because maturin packs path
  dependencies into the sdist and not `[patch]` paths; the release's `sdist`
  job unpacks the sdist and runs `cargo metadata` in it. Drop the patch and
  the folder when 0.5.16 is published: `docs/RELEASE.md` ("Cutting a
  release", step 3) checks it at every release. Until then the
  published oxoffice-pdf and oxoffice-pptx cannot depend on it from the
  registry: publishing waits for the release (or a resvg that accepts it).

## Plan

One PR: `jpeg_strip.rs`, the raster path, the note, tests (strip against full
decode in 4:2:0, 4:2:2, 4:4:4, grayscale, CMYK, YCCK, baseline and
progressive; a drawn pixel through a lowered limit; the coefficient ceiling;
one real 8200 x 8200 JPEG through the docx CLI; one over the ceiling left out),
ARCHITECTURE.md, the limitations removed.

## Links

- Issue #918; #914 and `specs/2026-12-05-render-left-out-pictures.md`.
