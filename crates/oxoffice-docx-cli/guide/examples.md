# docx examples

Tested code, one section per subject: CI runs every block against the wheel and the command of the same build, in order in one folder, so a later block may read a file an earlier one wrote. `report.docx` is the input; `Aileron-Regular.ttf` (a CC0-1.0 font) and `photo.png` stand for files the user supplies; outputs go to new files.

## Read the text and find where things are

```bash
oxoffice docx text --json report.docx > report.json        # body and tables, then the other stories in "stories"
oxoffice docx count report.docx "footbridge"                # by story kind, and the total outside comments
oxoffice docx layout --json report.docx > layout.json
```

Plain `oxoffice docx text` shows the same accepted view (tracked insertions in, deletions out): the body, then each
other part (text boxes, headers, footers, notes, comments) under a `--- kind (part) ---` line.

```python
import json, oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
# flow index, style and text of every heading
heads = [(i, p.style, p.text) for i, p in enumerate(doc.paragraphs) if (p.style or "").startswith("Heading")]
# the body index of one paragraph, and the page it starts on
i = next(i for i, _, t in heads if t == "Recommendations")
bi = doc.find_content_index(doc.paragraphs[i])
page = next(f.physical_page for f in doc.layout() if f.body_index == bi)
# every paragraph of the table cells, with its path, from the CLI's JSON of the bash block above
cells = [p for p in json.load(open("report.json", encoding="utf-8"))["paragraphs"]
         if any(step["kind"] == "cell" for step in p["path"])]
# every paragraph of every story (headers and footers once per variant part, notes, comments): kind, part, style
stories = doc.story_paragraphs                           # a property
footers = [sp.text for sp in stories if sp.kind == "footer"]
with open("all-stories.txt", "w", encoding="utf-8") as f:
    f.writelines(f"{sp.kind}\t{sp.part_name}\t{sp.style or ''}\t{sp.text}\n" for sp in stories)
print(len(heads), bi, page, len(cells), footers, doc.count_text("footbridge"))   # count_text: {kind: n}
```

## Counted replacements, all or nothing

```bash
oxoffice docx replace report.docx -p "Issue B" -v "Issue C" --expect 2 -o issue-c.docx
```

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
doc.replace_all([                                  # in order, all or nothing
    ("Issue B, for review", "Issue C, for approval", 1),
    ("three points lower", "two points lower", 1),
])
doc.save("edited.docx")
```

`replace_all` raises, and changes nothing, when a count differs (`ReplacementCountError`) or when occurrences stay
out of reach of the replacement (`UnreachedTextError`: a match across the edge of a content control, a tracked
change or a field, or in the result of a complex field such as PAGE; the message names the paragraphs, their part
and style). `allow_unreached=True`
replaces what it reaches and leaves the rest, and an `UnreachedTextWarning` names each match it left. `replace_all_regex`
and `replace_all_regex_expected` refuse such a match too (a pattern like `\d+` meets the page numbers of a table of
contents, PAGEREF results in every entry), and take `allow_unreached=True` the same way. The text of a table of
contents' entries is replaced with their headings. Comments are not searched. The command line does the same:
`oxoffice docx replace F --map pairs.json -o OUT` (`--allow-unreached`, with or without `--regex`; each match left is
named on stderr and in `left` with `--json`).

## Edits as tracked changes

```bash
oxoffice docx replace report.docx -p "Issue B" -v "Issue C" --expect 2 --track-author "Reviewer" -o issue-c-tracked.docx
```

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
with doc.track_changes("Reviewer", timestamp="2026-11-30T09:00:00Z"):   # every edit inside is a revision
    doc.replace_all([("three points lower", "two points lower", 1)])
    doc.add_paragraph("Checked again on site.")
print(len(doc.revisions), {r.author for r in doc.revisions})
doc.save("tracked.docx")
```

A replacement deletes each whole match and inserts its value, as Word's tracked Replace All. Formatting, rows,
tables, pictures, notes and `move_content` are tracked too; an edit the session cannot record raises `DocxError`
and changes nothing. `oxoffice docx revision list tracked.docx` shows the revisions.

## Replace in one paragraph or one table cell

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
# "high points of the deck" is in several paragraphs: change it in the method paragraph only
i = next(k for k, p in enumerate(doc.paragraphs) if p.text.startswith("Drainage performance was checked"))
doc.paragraphs[i].replace_text("high points of the deck", "high points of each span", expect=1)
t = next(k for k, tb in enumerate(doc.tables) if tb.cell(0, 0).text == "Ref")
doc.tables[t].cell(1, 5).replace_text("No action", "Monitor", expect=1)   # F01's action, not the other rows'
doc.save("scoped.docx")
```

A count other than `expect` raises `oxoffice.docx.ReplacementCountError` and changes nothing. The match may cross
runs, and a comment on the paragraph stays. `doc.replace_text_at(item, old, new, expect=N)` does
the same in one item of `doc.story_items` (a header, footer or footnote paragraph, a table cell's
paragraph, a comment, a Word text box: both its copies).

## Rewrite without losing or spreading run formatting

```python
import oxoffice.docx
doc = oxoffice.docx.Document()
p = doc.add_paragraph("")
p.add_run("Note:").font.bold = True                      # a bold run-in lead
p.add_run(" access to the soffit needs a permit.")
doc.save("lead.docx")
doc = oxoffice.docx.Document.open("lead.docx")
doc.paragraphs[0].replace_text("a permit", "two permits", expect=1)   # anchored after the lead
doc.save("lead-edited.docx")
runs = lambda f: [[(r.text, r.font.bold) for r in q.runs] for q in oxoffice.docx.Document.open(f).paragraphs]
before, after = runs("lead.docx"), runs("lead-edited.docx")
assert after[0][0] == before[0][0] and after[0][1][1] == before[0][1][1]   # the lead and the rest keep their format
```

`p.text = ...` leaves one unformatted run, and `set_story_text` gives the whole text the first run's format:
on this paragraph both lose the lead, one by dropping its bold, the other by making the whole paragraph bold. A
replacement whose old text starts inside the bold lead makes its new text bold too: anchor after the lead, or
edit `runs[k].text`. A placeholder filled in its own highlighted run keeps the highlight. `oxoffice docx diff` compares
text only: compare the runs and their formatting (`oxoffice docx text --json`, `runs[k].font`) as well.

## A new paragraph after an anchor, with the anchor's formatting

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
i = next(k for k, p in enumerate(doc.paragraphs) if p.text.startswith("None of these defects"))
bi = doc.find_content_index(doc.paragraphs[i])
doc.clone_content(doc.paragraphs[i], bi + 1)
new = i + 1                                   # flow index of the clone
doc.paragraphs[new].runs[0].text = "The next principal inspection is due in 2031."
for k in range(1, len(doc.paragraphs[new].runs)):
    doc.paragraphs[new].runs[k].text = ""
doc.save("added.docx")
```

Clone only a plain paragraph: a clone copies fields and hyperlinks, and bookmarks under a new name
(`MailMerge1`...). The comments anchored in the block are copied with it, replies included, under new
ids; a comment whose range is only partly in the block is copied with its range cut to the block, and a
comment that is only a reference mark stays one.

## Delete or move a block

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
i = next(k for k, p in enumerate(doc.paragraphs) if p.text.startswith("Access equipment, traffic management"))
doc.remove_content(doc.find_content_index(doc.paragraphs[i]))
j = next(k for k, p in enumerate(doc.paragraphs) if p.text == "The main findings are:")
doc.move_content(doc.paragraphs[j], doc.find_content_index(doc.paragraphs[j]) + 2)   # counted before the move
doc.save("restructured.docx")
```

Several neighbouring blocks go in one edit with `doc.remove_content_range(start, end)` (body indices, `end`
excluded).

## Bold one phrase inside a run

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
i = next(k for k, p in enumerate(doc.paragraphs) if p.find_text("safety of path users"))
span = doc.paragraphs[i].find_text("safety of path users")       # TextSpan: paragraph, start, end; None if absent
first, last = doc.isolate_span(span)                            # runs split so that the span is runs[first:last]
for k in range(first, last):
    doc.paragraphs[i].runs[k].font.bold = True                  # re-fetched: the split retired the old handles
doc.save("bold.docx")
```

## Style, numbering, spacing

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
i = next(k for k, p in enumerate(doc.paragraphs) if p.text.startswith("The overall condition index"))
doc.paragraphs[i].style = "caption"                      # an id or a name, KeyError when the document has neither
doc.paragraphs[i].paragraph_format.space_after = oxoffice.docx.Pt(12)
doc.paragraphs[i].paragraph_format.keep_with_next = True
j = next(k for k, p in enumerate(doc.paragraphs) if p.numbering)
doc.paragraphs[j].numbering = (doc.paragraphs[j].numbering[0], 1)   # one level deeper
doc.set_default_paragraph_format(space_after=oxoffice.docx.Pt(6), line_spacing=1.15)   # what paragraphs inherit (w:pPrDefault)
assert doc.default_paragraph_format.space_after == oxoffice.docx.Pt(6)
assert "w:pPrDefault" in doc.part_xml("word/styles.xml")   # any part's XML as a save would write it, read-only
doc.save("styled.docx")
```

## A heading numbered by its style

```python
import oxoffice.docx
doc = oxoffice.docx.Document()
steps = doc.add_numbering_instance(doc.add_numbering_definition([oxoffice.docx.ListLevel(format="decimal", text="%1.")]))
doc.link_style_to_numbering("Heading 1", steps, 0)          # every Heading 1 is numbered by its style
doc.add_paragraph("Scope")
doc.paragraphs[0].style = "Heading 1"
doc.save("style-numbered.docx")
p = oxoffice.docx.Document.open("style-numbered.docx").paragraphs[0]
assert p.numbering is None and p.text == "Scope"           # the page shows "1. Scope"
```

`Paragraph.numbering` and the text views show only a paragraph's own numbering: a heading numbered by its
style reads unnumbered. Read the render before calling a numbering a defect; typing a number into its text
doubles it. To count again from 1 at one item, restart it: the items after it follow, whether they are numbered by
their style or directly.

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("style-numbered.docx")
for title in ("Findings", "Annex A", "Annex B"):
    doc.add_paragraph(title)
    doc.paragraphs[-1].style = "Heading 1"                  # 2. Findings, 3. Annex A, 4. Annex B
annex = doc.restart_numbering(doc.paragraphs[2], start=1)  # 1. Annex A, 2. Annex B
assert [p.numbering for p in doc.paragraphs] == [None, None, (annex, 0), (annex, 0)]
doc.save("restarted.docx")
```

## A new list item, and the lead-in kept with its list

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
words = doc.word_count()
lead = next(k for k, p in enumerate(doc.paragraphs) if p.text == "The main findings are:")
last = lead + 1
while doc.paragraphs[last + 1].numbering == doc.paragraphs[lead + 1].numbering:
    last += 1
doc.clone_content(doc.paragraphs[last], doc.find_content_index(doc.paragraphs[last]) + 1)  # an item of this list
doc.paragraphs[last + 1].runs[0].text = "the lighting columns need repainting."
for k in range(1, len(doc.paragraphs[last + 1].runs)):
    doc.paragraphs[last + 1].runs[k].text = ""
doc.paragraphs[lead].paragraph_format.keep_with_next = True   # the lead-in never ends a page alone
doc.save("list.docx")
new = oxoffice.docx.Document.open("list.docx")
assert new.paragraphs[last + 1].numbering == new.paragraphs[last].numbering
print(words, new.word_count())                               # count the words before and after
```

A new item takes the paragraph properties of an existing item of the same list (clone it), so its numbering,
indents and spacing match. To split a highlighted paragraph, cut it run by run (`runs[k].text`) so that the
highlight survives.

## Tables

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
t = next(k for k, tb in enumerate(doc.tables) if tb.cell(0, 0).text == "Item")
n = len(doc.tables[t].rows)
doc.tables[t].clone_row(n - 2)                            # copy the last item row, formatting included
new = n - 1                                               # the clone sits after its source
for c, text in enumerate(["Replace the handrail caps", "8", "no.", "40", "320"]):
    doc.tables[t].cell(new, c).text = text
doc.tables[t].rows[n].cells[-1].text = "13,242"           # the total row moved down by one (merged cells: 2)
doc.save("table.docx")
```

## Replace a picture, add a picture

```python
import struct, oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
old = doc.pictures()[0]                         # relationship_id, width and height (EMU), bytes, name
new = open("photo.png", "rb").read()
w, h = struct.unpack(">II", new[16:24])         # a PNG's size in pixels
print(old.width / old.height, w / h)            # replace_image keeps the old frame: compare the aspect ratios
doc.replace_image(old.relationship_id, new)
doc.save("picture-replaced.docx")

note = oxoffice.docx.Document()
note.add_paragraph("Figure A1")
note.add_picture(new, "a1.png", width=oxoffice.docx.Inches(3), height=oxoffice.docx.Inches(3 * h / w))
note.save("picture-added.docx")
```

## Comments: on exact text, on a table cell, reply, resolve

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
cid = doc.add_comment_on_text("about 12 mm", author="Reviewer", text="Measured against which reference?", initials="RV")
doc.reply_to(cid, author="Author", text="The 2019 survey marks.")   # dated now, like every comment and reply
doc.resolve_comment(cid)
doc.add_comment_on_text("spalled concrete", author="Reviewer", text="Which face of the pier?", tables_only=True)
cell = next(it for it in doc.story_items if it.story.kind == "table_cell" and it.kind == "paragraph" and it.text == "Ref")
doc.add_comment(oxoffice.docx.StoryRunRange(start=oxoffice.docx.StoryRunPosition(item=cell, run_index=0),
                                    end=oxoffice.docx.StoryRunPosition(item=cell, run_index=len(doc.tables[0].cell(0, 0).paragraphs[0].runs))),
                author="Reviewer", text="Rename this column?")
doc.save("commented.docx")
```

`add_comment_on_text` splits runs so that the comment covers exactly the anchor, also inside or after a content
control or a tracked insertion, reads the anchor back on a staged copy and refuses, changing nothing, when it
would land anywhere else. `occurrence` counts from 0 over the main story in document order, table cells
included; `tables_only=True` counts only the paragraphs of table cells, nested tables included. A comment or a
reply is dated now, in UTC, unless `date="2026-09-29T12:00:00Z"` names another time or `undated=True` writes none.

```bash
oxoffice docx comment list --json commented.docx
oxoffice docx comment add report.docx --anchor "about 12 mm" --text "Which reference?" --author "Reviewer" -o commented-cli.docx
oxoffice docx comment add report.docx --anchor "spalled concrete" --tables-only --text "Which face?" --author "Reviewer" -o commented-cell.docx
```

## Review pass: what each comment is on, move a thread, delete a paragraph

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("commented.docx")
for c in doc.comments:                                   # a reply reads its parent's text
    print(c.id, c.parent_id, c.author, repr(c.anchor_text), "->", c.text)
# the bearing item is to go; its thread is about the measuring method: move it there first
cid = next(c.id for c in doc.comments if c.parent_id is None and c.anchor_text == "about 12 mm")
doc.move_comment_to_text(cid, "bearing positions")       # root and replies, ids and resolved flags kept
i = next(k for k, p in enumerate(doc.paragraphs) if p.text.startswith("the bearing at pier 2"))
doc.remove_content(doc.find_content_index(doc.paragraphs[i]))
doc.save("reviewed.docx")
```

```bash
oxoffice docx comment list --json reviewed.docx                # anchor_text and anchor of each comment
oxoffice docx comment move commented.docx 0 --text "bearing positions" -o moved-cli.docx --json
oxoffice docx validate reviewed.docx                          # exit 1 for a comment left without an anchor
```

Removing content never leaves a comment pointing at nothing: a comment the removed block covers whole goes
with its replies (move it first to keep it). A removal that would cut a comment in part, and `pop_content` of
a block that carries a comment, raise `DocxError` and change nothing: move the thread off the block first, or
move the block with `move_content`, which keeps its threads. `Table.remove_row` removes a comment the row
covers whole the same way.

To print the comments with the page, render with `--comments margin` (Python `to_pdf(comments="margin")`): a
balloon per comment of the body in a pane on the right of each page, as Word prints its markup; the page shrinks to
leave room on the same paper. The default is no comments. It excludes `--fillable-forms`.

## Redline two versions, then accept or reject

```bash
cp report.docx v1.docx
oxoffice docx replace v1.docx -p "three points lower" -v "two points lower" --expect 1 -o v2.docx
oxoffice docx compare v1.docx v2.docx --author "Reviewer" --timestamp 2026-09-27T12:00:00Z --granularity word -o redline.docx --json
oxoffice docx revision list --json redline.docx
oxoffice docx revision accept redline.docx --author "Reviewer" -o accepted.docx --json
oxoffice docx convert redline.docx --to pdf --revision-view tracked --revision-style legal -o redline-tracked.pdf
```

The redline holds only the edit, in every story (`revision list` shows each revision's story), and
`--granularity word` marks only the changed words (the default, `run`, deletes and re-inserts the whole
run). In Python: `v1.compare(v2, "Reviewer", timestamp, granularity="word")`. When either version holds tracked
changes (a reviewed original, or an edited version with suggestions) and the edit touches a paragraph that holds
one, `compare` refuses and names the option: `--accept-existing` (Python `accept_existing=True`) compares both
versions as if their tracked changes were accepted, as Word does, so the redline holds only the new revisions, and
a diagnostic per file says how many it accepted; the input files are untouched. Compare before rebuilding the
TOC: a TOC rebuilt on the edited side shows its changed entries as revisions. Word renames the `_Toc` heading
bookmarks and renumbers bookmark ids when it rebuilds or saves; `compare` gives the edited side the original's ids
and names first, so two such versions compare as they are. A heading that gains a `_Toc` bookmark from a TOC
rebuilt on one side only is replaced whole, its kept bookmark written once; a bookmark both versions hold that
starts or ends inside a paragraph's text is still refused (`oxoffice limitations docx --json`, id
docx-compare-bookmark-change): compare first, then rebuild the TOC of the accepted result. A block content control
added or removed whole, Word's own TOC included, shows as revisions of what it holds; in Word, resolving a plain one
(not a TOC) leaves an empty control (id docx-compare-block-control-in-word), so accept or reject it with oxoffice.

```python
import oxoffice.docx
v1 = oxoffice.docx.Document.open("v1.docx")         # v1 becomes the redline; compare a copy to keep it
v1.compare(oxoffice.docx.Document.open("v2.docx"), "Reviewer", "2026-09-27T12:00:00Z", granularity="word")
print([(r.kind, r.author, r.story.kind) for r in v1.revisions])
v1.save("redline-py.docx")
```

To show the redline outside Word, render it with `--revision-view tracked` (Python
`to_pdf(revision_view="tracked")`): deletions struck through, insertions underlined, a change bar; add
`--revision-style legal` (`revision_style="legal"`) for the colours reviewers expect (insertions blue, deletions
red, moves green). The default PDF is the accepted view.

## Table of contents and page fields

```bash
oxoffice docx toc rebuild report.docx -o toc.docx
```

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
rep = doc.rebuild_toc()                       # entries, links and page numbers from oxoffice's pagination
i = next(k for k, p in enumerate(doc.paragraphs) if p.text == "Access arrangements")
doc.paragraphs[i].paragraph_format.page_break_before = True   # an edit that moves headings to later pages
fields = doc.update_layout_backed_fields()    # the TOC's page numbers follow it
doc.save("fields.docx")
print(rep.entry_count, fields.updated_count)
```

`update_layout_backed_fields` writes the page numbers of the body's references (the TOC entries, `PAGEREF`); a
`PAGE` or `NUMPAGES` in a header or footer keeps its cached text, as Word does, which works out the number when it
shows the page (the report's diagnostics say so). After a save in Google Docs, stop Word from asking to update
the fields when the file opens:

```python
import oxoffice.docx, zipfile
doc = oxoffice.docx.Document.open("report.docx")
doc.update_layout_backed_fields()
doc.update_fields_on_open = False
doc.save("no-prompt.docx")
with zipfile.ZipFile("no-prompt.docx") as z:
    assert b'<w:updateFields w:val="false"/>' in z.read("word/settings.xml")
```

A document without a table of contents gets one with `insert_toc`, before or after its headings, then
`rebuild_toc` fills it:

```python
import oxoffice.docx
doc = oxoffice.docx.Document()
doc.add_paragraph("Inspection report")
doc.paragraphs[0].style = "Title"
doc.insert_toc(1, max_level=2)                 # a TOC field at body index 1, after the title, before any heading
for heading in ("Scope", "Findings", "Recommendations"):
    doc.add_paragraph(heading)
    doc.paragraphs[-1].style = "Heading 1"
    doc.add_paragraph("Body text. " * 300)
rep = doc.rebuild_toc()                        # entries, links and page numbers from oxoffice's pagination
doc.save("with-toc.docx")
print(rep.entry_count)
```

## Check what you changed

```bash
oxoffice docx replace report.docx -p "three points lower" -v "two points lower" --expect 1 -o checked.docx
oxoffice docx validate checked.docx
oxoffice docx diff report.docx checked.docx
oxoffice docx render checked.docx -o checked-pages --pages 1-3 --dpi 80   # a new folder: render refuses a page that exists
ls checked-pages                                                     # checked_page1.png, ...
```

`validate` reads every XML part, checks a subset of the schema, the references and every style id (`oxoffice docx validate --help`). Look at
the PNG of every page you touched. Page numbers come from oxoffice's layout, which
lays lines at Word's heights: still check in Word before quoting one as Word's.

## Fix what validate reports and Word tolerates

A line break written directly in a paragraph (as PHPWord writes it), or paragraph or run properties written twice
as identical copies, is reported by `validate` though Word opens the file. `--fix` writes a new file with the faults
a closed list of rewrites fixes without changing what the document shows, and says what it left and why.

```bash
oxoffice docx validate report.docx --fix -o report.fixed.docx   # Fixed lines on stdout, Left lines on stderr, exit 1 if any is left
oxoffice docx validate report.fixed.docx                        # reports exactly the Left lines
```

```python
import oxoffice.docx
result = oxoffice.docx.fix_file("report.docx", "report.fixed.docx")
print(result.valid, [issue.rewrite for issue in result.fixed])   # True []: this file had nothing to fix
```

## Page breaks before cutting text

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
breaks = [i for i, p in enumerate(doc.paragraphs) if p.paragraph_format.page_break_before]   # active ones only
print(doc.page_count(), [(i, doc.paragraphs[i].text[:40]) for i in breaks])
for i in breaks:
    variant = oxoffice.docx.Document.open("report.docx")
    variant.paragraphs[i].paragraph_format.page_break_before = False
    variant.save(f"no-break-{i}.docx")
    print(i, variant.page_count())          # then render the variant and look at the pages around the break
```

Google Docs writes `pageBreakBefore` on every paragraph, mostly as `w:val="0"`: `page_break_before` is True
only for an active break (None or False otherwise). Whether a page goes away depends on the layout around the
break: render each variant before cutting any text.

## Before deleting a package part

```python
import posixpath, zipfile
part = "word/media/image1.png"
with zipfile.ZipFile("report.docx") as z:
    users = [n for n in z.namelist() if n.endswith(".rels") and posixpath.basename(part).encode() in z.read(n)]
print(part, users)                          # an empty list only: no part relates to it
```

A part is not orphan until its name has been searched in every `.rels` of the package, not only the
document's: an image can be used by the theme, a header or a chart alone.

## A new document from a template

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")                  # any .docx that defines the styles you need
end = 1 + max(it.direct_body_index for it in doc.story_items if it.direct_body_index is not None)
doc.remove_content_range(0, end)                           # every body block in one edit
doc.add_paragraph("Site visit note")
doc.paragraphs[0].style = "Heading1"
doc.add_paragraph("Visited on 27 September 2026.")
doc.save("note.docx")
```

`remove_content_range` leaves the section properties, headers, footers, styles and numbering of the template.
From a .dotx, save as .docx the same way: oxoffice writes the content type the extension names.

```python
import oxoffice.docx, zipfile
with zipfile.ZipFile("note.docx") as src, zipfile.ZipFile("note.dotx", "w") as dst:   # a .dotx for this example
    for info in src.infolist():
        data = src.read(info.filename)
        if info.filename == "[Content_Types].xml":
            data = data.replace(b"document.main+xml", b"template.main+xml")
        dst.writestr(info, data)
doc = oxoffice.docx.Document.open("note.dotx")
doc.add_paragraph("Filled from the template.")
doc.save("from-template.docx")
with zipfile.ZipFile("from-template.docx") as z:
    assert b"wordprocessingml.document.main+xml" in z.read("[Content_Types].xml")
```

## The keys of the JSON outputs

What an agent parses: the text of a paragraph, where a table cell sits, what a counted replacement and a diff return.

```bash
oxoffice docx replace report.docx -p "Issue B" -v "Issue C" --expect 2 -o keys-issue.docx --json > keys-replace.json
oxoffice docx diff report.docx keys-issue.docx --json > keys-diff.json
oxoffice docx diff report.docx report.docx --json --exit-code > keys-same.json      # exit 0: no difference
oxoffice docx count report.docx "Issue B" --json > keys-count.json
oxoffice docx inspect --json report.docx > keys-inspect.json
oxoffice docx validate --json report.docx > keys-validate.json
```

```python
import json
import oxoffice.docx
from oxoffice.docx import ReplacementCountError
load = lambda name: json.load(open(name, encoding="utf-8"))
replace = load("keys-replace.json")
assert [(p["placeholder"], p["expected"], p["count"]) for p in replace["pairs"]] == [("Issue B", 2, 2)] and replace["total_count"] == 2
diff = load("keys-diff.json")
assert (diff["changed"], diff["added"], diff["removed"]) == (2, 0, 0)
assert {(d["change"], d["story"], d["location_a"]) for d in diff["differences"]} == {
    ("changed", "body", "4"), ("changed", "header", "header default, section 1, paragraph 1")}
assert diff["differences"][0]["text_a"].startswith("Issue B") and diff["differences"][0]["text_b"].startswith("Issue C")
assert load("keys-same.json")["differences"] == [] and load("keys-count.json")["counts"] == {"body": 1, "header": 1}
inspect = load("keys-inspect.json")
assert {"word_count", "page_count", "paragraphs", "tables", "styles_used", "metadata", "pictures"} <= set(inspect)
assert load("keys-validate.json") == {"errors": [], "file": "report.docx", "schema": 1, "valid": True, "warnings": []}
text = json.load(open("report.json", encoding="utf-8"))
first = text["paragraphs"][0]
assert {"text", "style", "body_index", "path", "numbering", "runs"} == set(first) and first["path"] == []
assert {"index", "text", "formatting"} == set(first["runs"][0])
cell = next(p for p in text["paragraphs"] if any(step["kind"] == "cell" for step in p["path"]))
assert [step["kind"] for step in cell["path"]][:3] == ["row", "cell", "paragraph"]   # a table cell: a row step, a cell step, the paragraph
assert {"kind", "owner_index", "part_name", "items"} == set(text["stories"][0])
doc = oxoffice.docx.Document.open("report.docx")
counts = doc.replace_all([("Issue B", "Issue C", 2), ("three points lower", "two points lower", 1)])
assert counts == (2, 1)                                                           # one count per pair
try:
    doc.replace_all([("Issue C", "Issue D", 5)])                                    # the document now holds two
except ReplacementCountError as error:
    print("refused, nothing changed:", error)
else:
    raise SystemExit("a wrong count did not raise")
assert doc.validate().is_valid
```

## A new document with its own styles, a numbered list and properties

```python
import oxoffice.docx
doc = oxoffice.docx.Document()                                     # Normal, Title, Heading 1 to 9, List Paragraph...
doc.core_properties.title = "Inspection checklist"
doc.core_properties.author = "Claude"
note = doc.add_style("Note box", based_on="Normal", italic=True, left_indent=oxoffice.docx.Inches(0.5))
doc.set_style("Normal", font_size=oxoffice.docx.Pt(11), space_after=oxoffice.docx.Pt(6))  # an existing style, the rest kept
steps = doc.add_numbering_instance(doc.add_numbering_definition([
    oxoffice.docx.ListLevel(format="decimal", text="%1.", left_indent=oxoffice.docx.Inches(0.5), hanging_indent=oxoffice.docx.Inches(0.25))]))
doc.add_paragraph("Inspection checklist")
doc.paragraphs[0].style = "Title"
doc.add_paragraph("Bring the 2019 survey marks.")
doc.paragraphs[1].style = note.style_id
for text in ("Check the bearings.", "Photograph the deck joints."):
    doc.add_paragraph(text)
    doc.paragraphs[-1].style = "List Paragraph"
    doc.paragraphs[-1].numbering = (steps, 0)
doc.paragraphs[1].text = "Bring the 2019 survey marks and a tape."    # one plain run, paragraph style kept
doc.save("checklist.docx")
```

`add_style` derives the id from the name as Word does (`"Note box"` → `Notebox`). Assign by that id or by
the name. `set_style` changes only the properties it is given, on a style chosen by id or name.
`link_style_to_numbering(style, num_id, level)` numbers every paragraph of a style instead.

## Form fields: content controls

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")


def at(pred):   # a ContentLocation from doc.story_items: build it again after each edit, which makes it stale
    it = next(it for it in doc.story_items if pred(it))
    return oxoffice.docx.ContentLocation(it.story, it.kind, it.index_path)


def tagged(tag):
    return lambda it: it.kind == "content_control" and f'<w:tag w:val="{tag}"/>'.encode() in it.xml


anchor = at(lambda it: it.kind == "paragraph" and (it.text or "").startswith("The overall condition index"))
doc.insert_content_control(anchor, "block", "plain_text", tag="status", alias="Status")   # empty, before the anchor
doc.set_content_control_type(at(tagged("status")), oxoffice.docx.ContentControlTypePayload.drop_down_list(
    [("Draft", "D"), ("Final", "F")]))                     # (display text, value) pairs
doc.set_content_control_lock(at(tagged("status")), "sdtLocked")    # Word refuses to delete the control
assert doc.set_content_control_value_by_tag("status", "Final") == 1
doc.save("form.docx")
```

A new control is `rich_text` or `plain_text`; `set_content_control_type` makes it a check box, a date, a combo box,
a drop-down list, a picture, a group or a repeating section. `unwrap_content_control` keeps the content,
`remove_content_control` drops it. `add_custom_xml_store` and `set_content_control_binding` bind a control to a
custom XML part, as Word's data binding does.

## Fill a form, check it, protect it

```python
import oxoffice.docx
from oxoffice.docx import FormFieldAssignment, FormFieldRule, FormFieldTarget, FormFieldValue, FormResetValue
doc = oxoffice.docx.Document.open("form.docx")                    # the drop-down "status" of the block above
anchor = next(p for p in doc.paragraphs if p.text.startswith("The overall condition index"))
anchor.add_run(" Inspector: ").add_legacy_form_field(oxoffice.docx.LegacyFormFieldDefinition.text_input(name="Inspector"))
field = next(f for f in doc.legacy_form_fields() if f.name == "Inspector")

# the rules are yours, the file keeps none: what each field is, whether it is required, what a reset writes
status = FormFieldTarget.content_control_tag("status")
inspector = FormFieldTarget.legacy(field.source_part, field.ordinal)
rules = [FormFieldRule(target=status, reset=FormResetValue.value(FormFieldValue.text("Draft")), required=True),
         FormFieldRule(target=inspector, reset=FormResetValue.value(FormFieldValue.text("")), required=True)]
assert [i.message for i in doc.validate_form(rules)] == ["required value is empty"]     # no inspector yet

counts = doc.fill_form(rules, [FormFieldAssignment(target=status, value=FormFieldValue.text("Final")),
                               FormFieldAssignment(target=inspector, value=FormFieldValue.text("Inspector A"))])
assert counts == (1, 1) and doc.validate_form(rules) == ()
doc.protect_form(rules, oxoffice.docx.DocumentProtection(mode="forms", enforcement=True))   # Word lets users fill fields only
doc.save("filled-form.docx")
```

One `fill_form` call takes every value, checked together: an unknown target or a value its field does not accept
raises and changes nothing. It does not check `required`; `validate_form` does, and `protect_form` refuses a form
that does not pass it. `reset_form(rules)` writes each rule's reset value back.

## Citations and a bibliography

```python
import oxoffice.docx
from oxoffice.docx import BibliographyContributor, BibliographyPerson, BibliographySource, CitationSource
doc = oxoffice.docx.Document.open("report.docx")
doc.add_bibliography_source(BibliographySource(
    "Curie1903", "book",
    contributors=[BibliographyContributor("author", people=[BibliographyPerson("Curie", "Marie")])],
    fields=[("title", "Radioactive Substances"), ("year", "1903"), ("city", "Paris"), ("publisher", "Gauthier-Villars")],
))
doc.insert_citation_after_text("The overall condition index", [CitationSource("Curie1903", pages="12")])
heading = doc.add_heading("References", 1)
doc.insert_bibliography(doc.find_content_index(heading) + 1, "apa6")
report = doc.update_bibliography(default_locale=1033)    # en-US for fields naming no locale: (Curie, 1903, p. 12)
assert report.updated_citations == 1 and report.rebuilt_bibliographies == 1, report.diagnostics
doc.save("cited.docx")
```

```bash
oxoffice docx bibliography sources --json cited.docx            # the sources, each whole: the JSON add-source takes
oxoffice docx bibliography cite cited.docx --after "three points lower" --source 'Curie1903,pages=20' -o cited-twice.docx
oxoffice docx bibliography update cited-twice.docx --default-locale 1033 -o cited-updated.docx --json
```

A field that names no locale needs `default_locale` (`--default-locale`), else the update refuses. A citation or
bibliography `update` does not cover yet (beyond APA 6th, only a one-author book is) fails the whole update and
changes nothing: insert the fields, save, and leave the results to Word.

## A document from Markdown or HTML

```bash
printf '# Site visit\n\nVisited on **27 September**.\n\n- bearings\n- deck joints\n\n| Item | State |\n|---|---|\n| Pier 2 | Good |\n' > visit.md
oxoffice docx convert visit.md --template report.docx -o visit.docx 2> visit-warnings.txt   # styles, headers, footers of report.docx
cat visit-warnings.txt                                     # "Warning: line N: ..." for what was dropped
oxoffice docx validate visit.docx
```

```python
import oxoffice.docx
doc, warnings = oxoffice.docx.Document.from_html(
    "<h1>Findings</h1><p>See <a href='https://example.com/survey'>the survey</a>.</p><ul><li>Pier 2</li></ul>")
for w in warnings:
    print(w.location, w.message)                           # what the import dropped or approximated
heading = next(p for p in doc.paragraphs if p.text == "Findings")
doc.insert_html("<p><em>Inserted after the heading.</em></p>", after=heading)   # after a body paragraph
doc.save("findings.docx")
```

`from_markdown(text, template=oxoffice.docx.Document.open("brand.dotx"))` and `open_markdown(path)` do what
`convert` does from Python, each returning the document and its diagnostics, except for pictures: pass them
as `images=[("pic.png", data, "image/png")]`, they are not read from the disk.

## A chart

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
data = oxoffice.docx.CategoryChartData()
data.categories = ["2024", "2025", "2026"]
data.add_series("Inspections", (12, 15, 9))
heading = next(p for p in doc.paragraphs if p.text == "Recommendations")
chart = doc.add_chart(oxoffice.docx.XL_CHART_TYPE.COLUMN_CLUSTERED, data, oxoffice.docx.Inches(5), oxoffice.docx.Inches(3), after=heading)
doc.set_chart_legend(chart, visible=True, position="b")      # a new chart has no legend
print(doc.chart_legend(chart))
doc.save("chart.docx")
for c in oxoffice.docx.Document.open("chart.docx").charts:       # read back: type, categories, series
    print(c.chart_type, c.categories, [(s.name, s.values) for s in c.series])

# a later year: replace the data of the chart that is there, its formatting and legend stay
later = oxoffice.docx.CategoryChartData()
later.categories = ["2024", "2025", "2026", "2027"]
later.add_series("Inspections", (12, 15, 9, 11))
print(doc.chart_data(chart).categories)                        # the data now in the chart
doc.replace_chart_data(chart, later)
doc.save("chart-updated.docx")
```

`add_chart` returns the paragraph that holds the chart, the handle `chart_legend`, `set_chart_legend`,
`chart_data` and `replace_chart_data` take. `doc.charts` reads every chart of a document back, in body order.
`replace_chart_data` changes the chart's cache and its embedded workbook together and keeps its kind and the
series formatting; a chart linked to a workbook outside the file raises.

## A password-protected file

The password comes from the user, in the environment of the command: never an argument (it would stay in the shell
history), never written into a file that is kept. `--encrypt` protects the file the command writes, with
`OXOFFICE_NEW_PASSWORD` when it is set, else `OXOFFICE_PASSWORD`. A file opened with a password is written with the same one;
`--decrypt` writes it plain.

```bash
OXOFFICE_PASSWORD="correct horse" oxoffice docx replace report.docx -p "Issue B" -v "Issue C" --expect 2 --encrypt -o locked.docx
OXOFFICE_PASSWORD="correct horse" oxoffice docx count locked.docx "Issue C"
OXOFFICE_PASSWORD="correct horse" OXOFFICE_NEW_PASSWORD="battery staple" oxoffice docx replace locked.docx -p "Issue C" -v "Issue D" --expect 2 --encrypt -o relocked.docx
```

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open_encrypted("locked.docx", "correct horse")
doc.replace_all([("Issue C", "Issue E", 2)])
doc.save_encrypted("locked-py.docx", "correct horse")           # `save` writes the same password too; `remove_password()` first for a plain file
data = doc.to_encrypted_bytes("correct horse")                  # or the bytes; `Document.from_encrypted_bytes(data, pw)` reads them
```

## Embed a font

First check that the font's licence allows embedding (`oxoffice docx guide start licence`); here Aileron, CC0-1.0.

```bash
oxoffice docx font embed report.docx --font Aileron-Regular.ttf --name Aileron --license-authorized \
    --license-identity "CC0-1.0: Aileron" -o embedded.docx --json
oxoffice docx font list --json embedded.docx                    # actual ODTTF part, stored length and decoded length
oxoffice docx font settings embedded.docx --json
```

```python
import oxoffice.docx
doc = oxoffice.docx.Document.open("report.docx")
doc.embed_font("Aileron", "Aileron-Regular.ttf", "regular",
               license=oxoffice.docx.FontEmbeddingLicense(authorized=True, identity="CC0-1.0: Aileron"))
doc.paragraphs[0].runs[0].font.name = "Aileron"            # the runs that should show it
doc.save("embedded-py.docx")
font = next(f for f in oxoffice.docx.Document.open("embedded-py.docx").fonts if f.name == "Aileron")
print([(e.kind, len(e.data)) for e in font.embedded_fonts])
```

Use Python kind `bold_italic` and CLI `--kind bold-italic` for the fourth face. A name several records carry
(LibreOffice writes `Symbol` twice) is refused by the name calls: `--index N` (each record's `index` in
`font list --json`) and `remove_font_at(i)`, `embed_font_at(i, ...)`, `set_font_at(i, font)` address one record.
Embed each physical face separately with the same explicit licence assertion.
The assertion records caller permission, it does not derive permission from the font file.
Check the exact source licence before reusing the Aileron example identity.
Snapshots are detached and immutable. Rendering with explicit caller fonts of
the same document-facing name takes precedence over embedded faces.

Word can display only one embedded face per font name. Native Word may synthesize
bold and discard the saved bold part. oxoffice stores all four face kinds and its own
renderer selects the supplied faces. Check the delivered file in Word when
multiple faces of one family matter.
