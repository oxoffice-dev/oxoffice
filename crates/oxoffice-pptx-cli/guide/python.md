# pptx Python: what no single docstring says

Concepts that span many names of `oxoffice.pptx`. A name itself: `oxoffice pptx api WORD`.

## Modules, lengths, colours and errors

The API follows python-pptx in its main names (`prs.slides.index(slide)`
too, the position `slides.move` takes; `ValueError` for a slide of another deck). A few python-pptx internals raise an
error naming the oxoffice way (the section Errors instead of silent results); any other missing name, `part`, `shapes._spTree`, `cell._tc`,
`paragraph._p`, `notes_master`, `build_freeform`, `add_ole_object`, `slides.get` among them, raises a plain
`AttributeError`: `oxoffice pptx api WORD` finds the oxoffice way. The modules: `oxoffice.pptx.Presentation`, `oxoffice.pptx.util` (`Inches`, `Pt`, `Length` only:
there is no `Emu`, `Cm` or `Mm`; lengths are plain EMU integers, 914400 per inch, 12700 per point, and `Inches(1)` or
`Pt(12)` is a `Length`, an int with `.emu`, `.inches` and `.pt`), `oxoffice.pptx.dml.color.RGBColor` (also
`RGBColor.from_string("7B1E3A")`; every colour setter also takes a hex string, with or without `#`, or an `(r, g, b)`
triple), `oxoffice.pptx.enum.shapes` (`MSO_SHAPE`, `MSO_SHAPE_TYPE`, `MSO_CONNECTOR`, `PP_PLACEHOLDER`; an enum's `from_xml` and `xml_value`, and `PP_PLACEHOLDER_TYPE`, `MSO_CONNECTOR_TYPE`, exist for python-pptx compatibility: use the member), `oxoffice.pptx.enum.text`
(`PP_ALIGN`, `MSO_ANCHOR`, `MSO_AUTO_SIZE`, `MSO_UNDERLINE`), `oxoffice.pptx.enum.dml` (`MSO_FILL`, `MSO_LINE_DASH_STYLE`,
`MSO_ARROWHEAD_STYLE`, `MSO_ARROWHEAD_WIDTH`, `MSO_ARROWHEAD_LENGTH`, `MSO_THEME_COLOR`, `MSO_COLOR_TYPE`,
`MSO_PATTERN_TYPE`), `oxoffice.pptx.enum.lang` (`MSO_LANGUAGE_ID`), and at
the top level the chart names (`oxoffice.pptx.XL_CHART_TYPE`, `oxoffice.pptx.CategoryChartData`, `oxoffice.pptx.XyChartData`). Errors:
`oxoffice.pptx.PptxError`, `XmlError`, `PackageError`, `StaleElementError`, `ReplacementCountError`. `XmlError` is
also a `ValueError` (`shape.name` refuses a character XML cannot carry; text setters store it as `_x0001_`).

## Handles

A handle (`Slide`, `Shape`, `TextFrame`, `Paragraph`, `Run`, a table's rows and cells, a layout) follows its own
element: moving, grouping or removing other shapes or slides, adding slides, importing slides, theme and font
changes leave it valid. It is retired, and raises `StaleElementError` naming the call and how to re-fetch it, when
its element is removed or rewritten:

| Edit | Retires |
|---|---|
| `shapes.remove(shape)`, `slides.remove(slide)`, `slide_layouts.remove(layout)` | that shape, slide or layout and what it holds |
| `text_frame.text = ...`, `shape.text = ...`, `text_frame.clear()`, a replacement that changes the frame (`try_replace_text` of the deck, slide or frame) | the paragraphs and runs of that frame (`paragraph.text = ...` the runs of that paragraph) |
| `element.replace_xml(xml)` | what lies below that element (a slide's: its shapes) |
| `rows.add_row`, `rows.remove`, `columns.add_column`, `columns.remove` | that table's rows and cells (the table's own shape handle stays) |

Everything else (setters, `run.text`, appends: `add_slide`, `add_textbox`, `add_chart`, `add_paragraph`,
`add_run`, `add_field`...) retires nothing: earlier paragraphs and runs stay live across appends, and only a
`paragraphs` or `runs` collection taken before an append raises (read `text_frame.paragraphs` or `p.runs` again).
`prs.slides` never goes stale. The handle a call returns (`group`, `ungroup`, `insert_picture`, `add_*`,
`duplicate`) is fresh.

## Text fit and autofit

Setting `auto_size = MSO_AUTO_SIZE.TEXT_TO_FIT_SHAPE` ("shrink text on overflow") measures that frame with the layout
engine and writes the `fontScale` and `lnSpcReduction` its text needs, together with the flag; no other frame changes.
Text that fits at no scale gets the smallest scale (25 %), as in PowerPoint, and a `UserWarning` says it overflows.
It measures with the deck's embedded fonts and the bundled ones: a font neither has is measured with a stand-in. A
metric clone (Carlito for Calibri, Caladea for Cambria, Liberation Sans, Serif and Mono for Arial, Times New Roman and
Courier New) measures as the font does and says nothing; any other stand-in gets a `UserWarning` naming both, once per
font whatever the frame (`refresh_autofit(fonts=...)` measures with yours). A layout or master frame is
measured on the first slide that shows it; with none, or when the frame cannot be measured, only the flag is written
(with a warning), never an error. `SHAPE_TO_FIT_TEXT` writes an `a:spAutoFit` and the shape keeps its size.
`prs.refresh_autofit()` measures every flagged frame again, after the text changed, and writes the new height of each
resizing shape: call it after the last text change and before `save`, in either order of `auto_size` and text; a frame
whose text fits at no scale gets the smallest scale and a diagnostic in its update, it does not raise.
`text_frame.fit_text(font_family=None, max_size=18)` writes the largest whole point size up to `max_size` that fits
on every run (python-pptx's call; `font_family=None` keeps each run's font), turns autofit off and wrap on; it
raises `PptxError` when the text does not fit even at 1 pt. It lays out its own slide only, as the `auto_size` setter
does, so another slide that cannot render (no layout relationship, a notes master without its theme) does not make
either fail, where
`fit_report` and `refresh_autofit` still raise: on such a deck, fit the frames one by one with `fit_text`.

`AutofitUpdate` (from `fit_text`, in `refresh_autofit().updates` and `FitFrameReport.update`): `owner_kind`, `owner_part`, `child_path` (list of ints)
(`"slide"`, `"layout"`, `"master"`, `"notes-slide"`...), `slide_index`, `shape_id`, `name`, `cell`, `mode`
(`"normal"`, `"shape"`, `"none"`), `status` (`"updated"`, `"unchanged"`, `"empty"` for a frame without text),
`font_scale` and `line_spacing_reduction` (hundred-thousandths), `point_size` (from `fit_text`), `old_bounds` and
`new_bounds` (left, top, width, height in EMU), `changed`, `diagnostics` (the fonts measured with a stand-in that is
not a metric clone, such as `requested font "Calibri Light" measured with "Carlito"`: pass `font_dir=` or install them
when the fit matters).

## Raw XML

The way out when oxoffice has no API for an element (no lxml, no `_element`): `element` on `Shape`, `TextFrame`,
`Paragraph`, `Run`, `Table`, `Cell`, `Slide`, a layout and `SlideMaster` gives an `Element`; `element.xml` is the
element as a str (`p:sp`, `p:txBody`, `a:p`, `a:tbl`, `p:sld`...), `element.replace_xml(xml)` (a str) replaces it.
`shape.xml` is the same XML as bytes, read only. A replacement raises `PptxError` and leaves the presentation
unchanged when the XML is malformed, has a DOCTYPE, has another root element or references an `r:id` the part lacks
(add the picture or link first), and so does an unknown or misplaced `p:` or `a:` element ("unknown or misplaced
direct XML child"): copy the structure from XML PowerPoint wrote. A replacement retires handles (the section Handles).

## Errors instead of silent results

A slide whose groups (and `mc:AlternateContent`) nest deeper than 32 levels is refused at open with `XmlError`
("... nesting exceeds limit 32") instead of crashing, and `add_group_shape` refuses a 33rd level with `PptxError`.

A bare int is EMU: `font.size = 12` (from 1 to 4000 points), `space_before = 6`, `space_after = 6` and
`font.spacing = 2` raise `ValueError` naming `Pt`, and so does `line_spacing = 0`: write `Pt(12)`, or a float for a
multiple of the line in spacing.
`font.name = ""` raises, and so do `save` to a `.pdf` path, a slide size outside 1 to 56 inches, a flip on a table or
chart frame and an unknown table `style_id`. An `RGBColor` is a value:
assign a new one (`fill.fore_color.rgb = "7B1E3A"`). `prs.slides._sldIdLst` raises an error naming
`prs.slides.remove(slide)` and `prs.slides.move(i, j)`; `shape._element` and `text_frame._txBody` raise
`NotImplementedError` naming `element.xml` and `element.replace_xml` (the section Raw XML).

Embedded typefaces and faces are immutable detached snapshots. Authored
`EmbeddedFont(font, kind="regular", *, license=...)` must match the kind and
licence passed to `embed_font`. Invalid inputs and read failures leave the deck
unchanged. `bundled_fonts_only=True` keeps a render to the embedded, caller and bundled faces.
