# docx recipes

Tasks that take more than one call, run in CI against the fixture `report.docx`, which stands for the user's document. Blocks run in order in one folder; the last one replaces `report.docx`.

## Counted replacements

Each pair declares how many times it must match, and a wrong count writes nothing. `oxoffice docx
count` says where a text occurs (body, headers, notes; comments apart) and so how many to expect.

```bash
oxoffice docx count report.docx "Issue B"                      # body 1, header 1: expect 2
cat > pairs.json <<'JSON'
[
  {"placeholder": "Issue B", "value": "Issue C", "expect": 2},
  {"placeholder": "three points lower", "value": "two points lower", "expect": 1}
]
JSON
oxoffice docx replace report.docx --map pairs.json -o replaced.docx --json     # pairs[].count; exit 1 and no file when a count differs
```

```python
from oxoffice.docx import Document, ReplacementCountError
doc = Document.open("report.docx")
print(doc.replace_all([("Issue B", "Issue C", 2), ("three points lower", "two points lower", 1)]))   # (2, 1)
try:
    doc.replace_all([("Issue C", "Issue D", 5)])         # refused, nothing changed
except ReplacementCountError as error:
    print(error)
doc.save("replaced-py.docx")
```

## From a bookmark, a comment or a field to its paragraph, and back

No raw XML: `Bookmark.direct_range` and
`Comment.anchor` give the place, `Field.anchor` (`doc.fields`) the same for a field. A body index counts tables and content-control blocks as one (`oxoffice docx guide python index`).
`direct_range` is None for a bookmark in a table cell or a content-control block (`Bookmark.range` counts paragraphs through tables, a
flow index, not a body index): the loop reports those by their text.

```python
from oxoffice.docx import Document, RunPosition, RunRange
doc = Document.open("report.docx")
# Setup of this example only: the user's file has its own bookmarks, comments and fields.
bi = doc.find_content_index(next(p for p in doc.paragraphs if "three points lower" in p.text))
doc.add_bookmark("Finding1", RunRange(start=RunPosition(body_index=bi, run_index=0), end=RunPosition(body_index=bi, run_index=1)))
doc.add_comment_on_text("three points lower", author="Ann", text="Source?")
doc.paragraphs[5].add_run().add_field("REF Finding1 \\h", "74")
doc.save("anchors.docx")

doc = Document.open("anchors.docx")
body = {it.direct_body_index: it.paragraph for it in doc.story_items
        if it.story.kind == "body" and it.kind == "paragraph" and it.direct_body_index is not None}   # body index -> Paragraph

for b in doc.bookmarks:                                    # bookmark -> paragraph
    r = b.direct_range
    if r is None:                                          # in a table cell or a content-control block: no body index, report it by its text
        print("bookmark", b.name, "-> inside a table or a control:", b.text[:40])
        continue
    print("bookmark", b.name, "->", r.start.body_index, body[r.start.body_index].text[:40])
for c in doc.comments:                                     # comment -> paragraph (a reply has no anchor; c.anchor_issue says why else)
    if c.anchor:
        item = c.anchor.start.item                         # a StoryItem of any story: item.story.kind, item.direct_body_index, item.text
        print("comment", c.id, "->", item.story.kind, item.direct_body_index, item.text[:40], "|", c.anchor_text)
for f in doc.fields:                                       # field -> paragraph: Field.anchor, as Comment.anchor (simple or complex)
    item = f.anchor.start.item                             # the paragraph where the field begins (f.spans_paragraphs: it ends elsewhere)
    print("field", f.instruction, repr(f.result), "->", f.story_kind, item.direct_body_index, item.text[:40])

print([b.name for b in doc.bookmarks if b.direct_range and b.direct_range.start.body_index == bi])           # and back: from the paragraph
print([c.id for c in doc.comments if c.anchor and c.anchor.start.item.direct_body_index == bi])              # to its bookmarks and comments
fi = doc.find_content_index(doc.paragraphs[5])             # another paragraph, the one that carries the REF field
print([f.instruction for f in doc.fields if f.story_kind == "body" and f.anchor.start.item.direct_body_index == fi])   # and back to its fields
print([f.physical_page for f in doc.page_of(next(p for p in doc.paragraphs if "three points lower" in p.text))])    # and where it sits: render that page (CLI: oxoffice docx layout --find "three points lower" F)
```

`doc.move_comment(id, f.anchor)` puts a comment on a field's anchor. `oxoffice docx fields list F [--json]` prints the same list.

## Update the user's own document in place

Only when they ask for that file itself: write to a temporary path,
check it, then replace the original. Render the page that holds the change (`oxoffice docx layout --json F` gives the page
of each block).

```python
from oxoffice.docx import Document
doc = Document.open("report.docx")
doc.replace_all([("three points lower", "two points lower", 1)])
doc.save("report.new.docx")
```

```bash
oxoffice docx diff report.docx report.new.docx                 # exactly the paragraphs meant? (text only, not formatting)
oxoffice docx validate report.new.docx
oxoffice docx render report.new.docx -o look-new --pages 1 --dpi 60      # look at the PNG
mv report.new.docx report.docx                           # when all three are right
```
