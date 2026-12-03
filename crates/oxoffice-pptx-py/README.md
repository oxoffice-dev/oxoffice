# oxoffice-pptx-py

The Rust bindings behind `oxoffice.pptx`, the PowerPoint API of the `oxoffice` Python
package. The `oxoffice-py` crate builds the wheel.

`oxoffice.pptx` gives Python applications a native PPTX workflow for creating,
opening, editing, and saving PowerPoint-compatible presentations. It also
supports comments, speaker notes, and rendering to PDF and images. It works
directly with OOXML packages and does not require Microsoft PowerPoint,
LibreOffice, a conversion service, or a Java or .NET runtime.

The package runs the Rust `oxoffice-pptx` presentation engine locally, exposes a typed
Python API, and ships a default template for from-scratch deck creation. It
renders slides and speaker notes without a remote service, supports review
through notes and modern comment threads, and preserves safe package content
outside the focused Python editing surface.

## Installation

Install the current release from PyPI:

```sh
python -m pip install oxoffice
```

`oxoffice` requires CPython 3.10 or newer. Its platform wheels use the Python 3.10
stable ABI, so one wheel supports multiple compatible Python versions. Source
installation requires a Rust toolchain and maturin.

## Quick start

```python
from oxoffice.pptx import Presentation
from oxoffice.pptx.util import Inches

presentation = Presentation()
slide = presentation.slides.add_slide(presentation.slide_layouts[6])
text_box = slide.shapes.add_textbox(
    Inches(1), Inches(1), Inches(8), Inches(1)
)
text_box.text = "Quarterly review"
presentation.save("review.pptx")

pdf = presentation.to_pdf()
with open("review.pdf", "wb") as output:
    output.write(pdf)
```

Unlike python-pptx, `save` refuses to replace the file the presentation was
opened from, so an edit never silently overwrites its input. Save under
another name, or pass `overwrite_source=True` to replace it on purpose. Even
then the save raises `PackageError` and writes nothing when the file holds
other bytes than the presentation was opened from (someone else saved it
since): open it again and redo the edits. The file is written atomically: a
failed save leaves the destination as it was.

## Capabilities

- File and byte-based PPTX input and output.
- Slide layouts, slides, placeholders, shapes, text frames, paragraphs, runs,
  pictures, preset shapes, and tables.
- Deterministic PDF and PNG output for slides and speaker notes.
- Formatting-preserving text replacement across slides and speaker notes,
  on one slide or in one text frame, with an optional expected count that
  leaves the deck unchanged on a mismatch.
- Package and PresentationML validation that returns the issues
  `oxoffice pptx validate` reports as typed values.
- Speaker-note text plus modern comment authors, threads, replies, thread
  resolution and removal, and ordered comment movement.
- Master, layout, placeholder, theme, shape, chart, media, and relationship
  state remains inside the native presentation engine during package edits.
- Read speaker-note text and inspect or mutate modern comment threads.
- Python collections with negative indexes, slices, iteration, and explicit
  stale-handle errors after structural changes.
- Table cell merge and split, cell fills, margins, and borders, and row
  heights.
- Table rows and columns added with `table.rows.add_row()` and
  `table.columns.add_column()` and removed with `remove`, keeping merged cells
  and the frame size in step.
- Picture crop, read and written as in python-pptx.
- Shape z-order through `slide.shapes.move(from_, to)`.
- Group members added through `group.shapes`, with the group refit to its
  members as in python-pptx.
- Run hyperlinks, read, added, retargeted, and removed as in python-pptx.
- Shape click actions, a hyperlink or a slide jump, through `shape.click_action`
  as in python-pptx.

## Use it when

Use `oxoffice.pptx` when a Python service, desktop application, or automation task
needs to create, inspect, update, comment on, or render presentations locally.
It is suited to generated decks, template workflows, review, and previews.

## Relationship

The Python API is intentionally focused. It covers the documented `oxoffice.pptx`
surface and the reviewed python-pptx Getting Started workflows, but it is not a
drop-in replacement for every python-pptx method or private lxml object.

## Example

Open and inspect an existing presentation:

```python
from oxoffice.pptx import Presentation

presentation = Presentation("deck.pptx")
print(len(presentation.slides))
png = presentation.render_slide_to_png(0)
for slide in presentation.slides:
    print(slide.notes_text or "")
```

## Type checking

The distribution includes hand-written extension stubs and a `py.typed`
marker. Editors and type checkers can inspect concrete presentation, slide,
shape, text, table, notes, and comment types.

```sh
python -m pip install mypy
python -m mypy your_application.py
```

## Project links

- [Source repository](https://github.com/oxoffice-dev/oxoffice)
- [Issue tracker](https://github.com/oxoffice-dev/oxoffice/issues)
- [Changelog](https://github.com/oxoffice-dev/oxoffice/blob/main/CHANGELOG.md)

## License

Licensed under the
[MIT License](https://github.com/oxoffice-dev/oxoffice/blob/main/LICENSE).

## Licensed font embedding

Use caller-owned font bytes with explicit authorization under their exact
license identity. Binary readers are bounded and consumed through actual EOF.

```python
from pathlib import Path
from oxoffice.pptx import Presentation, FontEmbeddingLicense

value = Presentation()
license = FontEmbeddingLicense(authorized=True, identity="SIL Open Font License 1.1")
value.embed_font("My Face", Path("MyFace-Regular.ttf"), license=license)
value.save("embedded.pptx")
for font in value.embedded_fonts:
    print(font)
value.embed_true_type_fonts = False
value.remove_embedded_font("My Face", "regular")
```

Kinds are regular, bold, italic and bold_italic. Snapshots are immutable and
remain readable after later native edits. Flags distinguish None, False and
True, where None removes only the owned setting. Explicit caller render fonts
override matching embedded faces. Unsupported imported PowerPoint formats
retain original bytes with absent decoded data.

## Package signatures

`Presentation.sign(private_key, certificate)` accepts bytes containing a PKCS#8
RSA private key and X.509 certificate as DER or single unencrypted PEM blocks.
Each input is limited to1MiB. The returned ordinary dictionary reports signer
identity, cryptographic validity, complete package coverage, covered parts,
relationships and precise issue payloads. `verify_signatures()` returns a tuple
of these dictionaries for current content, or an empty tuple when unsigned.
Later edits can invalidate a signature. Verification preserves live handles.
The certificate identity does not establish certificate-chain trust. Existing
native refusals of signed input and external relationships remain in force.
