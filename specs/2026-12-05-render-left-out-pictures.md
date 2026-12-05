---
date: 2026-12-05
status: accepted
scope: pptx, docx, xlsx, cli, python, render
---

# A picture the render leaves out is reported; large PNGs and SVGs are drawn

## Context

Issue #906. Three gaps in how pictures reach a render:

- A render that drops a picture said nothing a script could act on. The
  note, when there was one, named neither the slide or page nor the picture
  ("missing slide picture image relationship" even for a GIF or an SVG, whose
  relationship is fine), and `convert` and `render` exited 0.
- The decoded-image limit differed by format. pptx refused a PNG that decodes
  to more than 64 MiB (and an encoded one over 16 MiB) in a check of its own
  before the render. docx had no check and called the unbounded decoder, which
  is why docx drew a 64.02 MiB PNG that pptx left out.
- `add_picture` refused an SVG in pptx and docx.

Office oracle (Word and PowerPoint 16.x on the user's Mac, SVG inserted with
AppleScript, files seen only there):

- **Word** writes `word/media/image1.png` first, 266 x 160 px for a picture
  shown at 133 x 80 px at 96 dpi (2x: 192 dpi), then `image2.svg`.
  `<a:blip r:embed="rId4"><a:extLst><a:ext uri="{96DAC541-7B7A-43D3-8B79-37D633B846F1}"><asvg:svgBlip r:embed="rId5"/></a:ext></a:extLst></a:blip>`,
  both relationships of the ordinary image type, `Default` content types for
  `png` and `svg` (`image/svg+xml`), no `Override`.
- **PowerPoint for Mac** writes `ppt/media/image1.svg` only: its `a:blip` has
  no `r:embed`, just the `svgBlip` extension.
- A PDF exported from either app draws the picture as a bitmap, so the PNG
  fallback in our PDF matches Office. No vector PDF is needed.

## Decision

1. **One decoder, one bound.** `oxoffice-pdf/src/image.rs` serves the PDF
   writer and the PNG raster, for pptx, docx and xlsx. A PNG whose decoded
   size is over 64 MiB (four bytes a pixel) is inflated in 64 KiB pieces and
   averaged on the fly into a pixmap of the displayed size (300 dpi in a PDF,
   the transform's scale in a PNG render), with memory bounded by that
   target plus a few rows (an interlaced PNG is read row by row too, each
   Adam7 pass averaged into the same grid, and 16-bit and 1/2/4-bit PNGs are
   expanded to 8 bits as they are read). pptx's separate check is removed.
   The limit applies only where pixels are decoded: a JPEG in a PDF is passed
   through undecoded at any size. In a PNG render a JPEG over 64 megapixels
   is left out with a note, so `--strict` exits 3 (the decoder cannot
   stream); the limitations `docx-`, `pptx-` and `xlsx-render-jpeg-over-64-megapixels`
   are linked to #918.
2. **Left out is a note with a marker.** `Diagnostic` has over a hundred
   literal constructions, so it keeps its shape: a note about content left
   out carries `Diagnostic::LEFT_OUT` ("left out of the render") and is built
   with `Diagnostic::left_out(subject, reason)`. `Diagnostic::at("slide 3")`
   prefixes it with the place. `picture `Logo` (rId4) left out of the render:
   uses unsupported image format gif`. xlsx adds a post-pass over its layout
   for pictures nothing drew ("page N: ...").
3. **`--strict` and `--json`** on `render` and `convert` of docx, pptx and
   xlsx. `--json` carries `diagnostics`, a list of the notes. `--strict` exits
   with code 3 when one carries the marker, after the output is written. 1
   stays for a failure and 2 for `diff --exit-code`. Font substitutions and
   other notes without the marker never trip it. Python's
   `to_pdf_with_diagnostics` and its siblings return the same strings, so they
   name the slide or page without a new option.
4. **SVG pictures**, as Word writes them. `add_picture` of an SVG writes a PNG
   fallback part (first, `a:blip r:embed`) and the SVG part, with
   `asvg:svgBlip` in the blip's `a:extLst`; the SVG relationship is paired
   with the PNG's in the document so a save and an edit keep the pair. The
   fallback is 192 dpi of the displayed size (what Word wrote), longest side
   capped at 4096 px, at least 1 px: an SVG shown at 1 in is 192 px, a poster
   is bounded at 4096. This holds on every route, Rust and Python, body,
   header, footer, watermark, page background and mail merge of docx. It is drawn by resvg (`=0.48.1`, `text` and
   `raster-images` only), with the bundled fonts, no system fonts, and no file
   read from the SVG. The size of the picture, when not given, comes from the
   SVG (96 CSS pixels to the inch).
5. **Reading**: a blip with an `svgBlip` and no `r:embed` (PowerPoint for Mac)
   is a picture, read and drawn from the SVG rasterised at the displayed size;
   the old form (`a:blip` pointing at an SVG part) too. Unmodelled XML stays
   verbatim.
6. **resvg is behind a feature**: `oxoffice-media/svg`, enabled by the
   `svg` feature of `oxoffice-pptx` and `oxoffice-docx` (default on, and
   explicitly on in the CLI and Python crates). The wasm crates leave it off,
   so the JavaScript package does not grow; its SVG pictures are refused with
   the format named. Not measured. The resvg tree was already in `Cargo.lock`.
7. **Replacing the image of an SVG picture** (docx `replace_image`, pptx
   `replace_picture_image`): given an SVG, a new PNG fallback and a new SVG
   are written and the old pair goes; given a raster, the `svgBlip` is
   dropped and the SVG part with it when nothing else references it.
   `set_picture_fill` and `fill_picture_placeholder` refuse an SVG with the
   format named, in both formats.
8. Not done here: SVG in a picture fill or placeholder, `validate` reporting
   an undrawable picture, and a vector SVG in the PDF.

## Plan

One pull request: shared decoder and tests, the note convention, the CLI
flags and the JSON, SVG writing and reading in pptx and docx, docs. The
render of the corpus does not change (only images over the bound are
downsampled), so the baselines stay.

## Links

- Issue #906
- [Render fidelity](2026-11-21-render-fidelity.md)
