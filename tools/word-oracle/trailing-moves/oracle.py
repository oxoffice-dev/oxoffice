#!/usr/bin/env python3
"""Word oracle: paragraphs moved to the end of the body, resolved one at a time.

Stdlib only. Usage:

    python3 oracle.py build OUTDIR   # write the inputs and print what to do in Word
    python3 oracle.py show FILE.docx # print the body XML Word saved, for the record

Questions (spec specs/2026-12-06-resolve-a-final-move-alone.md):

Q1. How Word writes two paragraphs moved one after the other to the end of the
    body: where each move's marker and range start sit. Shape S: range start at
    the end of the paragraph before the moved text, so the range holds the mark
    that carries the move. Shape T: range start inside the moved paragraph, so
    the marker on the mark before falls outside the range.
Q2. What Word gives when each of those moves is accepted or rejected alone,
    then the rest accepted or rejected.
Q3. How Word reads oxoffice's redline of the same edit (unnamed moves, one id
    each), and what it gives for each move resolved alone.
"""

import re
import sys
import zipfile
from pathlib import Path

W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"

CONTENT_TYPES = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
    '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
    '<Default Extension="xml" ContentType="application/xml"/>'
    '<Override PartName="/word/document.xml" '
    'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
    "</Types>"
)
PACKAGE_RELS = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
    '<Relationship Id="rId1" '
    'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
    'Target="word/document.xml"/>'
    "</Relationships>"
)
SECTION = (
    '<w:sectPr><w:pgSz w:w="11906" w:h="16838"/>'
    '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" '
    'w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>'
)

AUTHOR = 'w:author="Oracle" w:date="2026-12-06T09:00:00Z"'


def paragraph(text):
    return f"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"


def mark(kind, id_):
    return f'<w:pPr><w:rPr><w:{kind} w:id="{id_}" {AUTHOR}/></w:rPr></w:pPr>'


def moved(kind, id_, text):
    return f'<w:{kind} w:id="{id_}" {AUTHOR}><w:r><w:t>{text}</w:t></w:r></w:{kind}>'


# oxoffice's redline of [Alpha, Xray, Bravo, Yankee] -> [Xray, Yankee, Alpha,
# Bravo] as `oxoffice docx compare` writes it (this PR): each moved paragraph's moveFrom on its own mark; at the
# end, each move's moveTo on the mark before its text (Alpha's on Yankee's,
# Bravo's on Alpha's), the final mark untracked; one id per move, no range.
OXOFFICE_REDLINE = "".join(
    [
        f"<w:p>{mark('moveFrom', 0)}{moved('moveFrom', 0, 'Alpha')}</w:p>",
        paragraph("Xray"),
        f"<w:p>{mark('moveFrom', 1)}{moved('moveFrom', 1, 'Bravo')}</w:p>",
        f"<w:p>{mark('moveTo', 0)}<w:r><w:t>Yankee</w:t></w:r></w:p>",
        f"<w:p>{mark('moveTo', 1)}{moved('moveTo', 0, 'Alpha')}</w:p>",
        f"<w:p>{moved('moveTo', 1, 'Bravo')}</w:p>",
    ]
)


def write_docx(path, body):
    document = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        f'<w:document xmlns:w="{W}"><w:body>{body}{SECTION}</w:body></w:document>'
    )
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as package:
        package.writestr("[Content_Types].xml", CONTENT_TYPES)
        package.writestr("_rels/.rels", PACKAGE_RELS)
        package.writestr("word/document.xml", document)


INSTRUCTIONS = """\
Word oracle: paragraphs moved to the end of the body ({outdir})

Use Word for Mac or Windows, any recent version. Before each part, quit any
open document without saving. Never save over the input files.

How to record the paragraphs: list every body paragraph in order, its text,
and say so for an empty one (Word shows an empty paragraph as a lone
pilcrow when Home > Show/Hide (the pilcrow button) is on; turn it on).

PART 1 (Q1): Word writes two moves to the end
 1. Open original.docx. Review > Track Changes: on. Home > Show/Hide: on.
    Paragraphs: Alpha, Xray, Bravo, Yankee.
 2. Triple-click "Alpha" (selects the paragraph with its mark). Cut
    (Cmd+X / Ctrl+X). Put the cursor at the very end of the document, after
    "Yankee" (Cmd+End or Ctrl+End). Paste (Cmd+V / Ctrl+V).
    Expected paragraphs: Xray, Bravo, Yankee, Alpha (no empty paragraph,
    "Yankee" and "Alpha" apart). If Word gives anything else (for example
    "YankeeAlpha" or an empty paragraph), record it, undo, and use outline
    view instead: View > Outline, put the cursor in "Alpha", Outlining >
    Move Down (the down arrow) until it is last, back to View > Print Layout.
    Record which way you used.
 3. Save as word-one-move.docx (File > Save As, Word document).
 4. Same for "Bravo": triple-click it, cut, Cmd+End, paste.
    Expected paragraphs: Xray, Yankee, Alpha, Bravo.
 5. Review > Reviewing Pane. Record each revision listed, in order: its type
    as Word names it ("Moved (insertion)", "Moved (deletion)", "Inserted",
    "Deleted", "Formatted"...) and its text.
 6. Save as word-two-moves.docx. Close.
 7. Send back the body XML of both files:
       python3 oracle.py show word-one-move.docx
       python3 oracle.py show word-two-moves.docx

PART 2 (Q2): each of Word's moves resolved alone
For each of the eight rows below: open word-two-moves.docx, do the action,
record the paragraphs, then do the second action on what is left and record
the paragraphs again. Close without saving after each row.
The action is on the destination half of the move (the green double
underlined "Alpha" or "Bravo" at the end): click into that text, then
Review > Accept > "Accept This Change" (or Reject > "Reject This Change").
Also record whether the source half (the struck-through text near the start)
went with it, and how many revisions the Reviewing Pane lists after it.
   row  first action                 second action
   1    accept Alpha's move alone    Reject All Changes
   2    accept Alpha's move alone    Accept All Changes
   3    reject Alpha's move alone    Accept All Changes
   4    reject Alpha's move alone    Reject All Changes
   5    accept Bravo's move alone    Reject All Changes
   6    accept Bravo's move alone    Accept All Changes
   7    reject Bravo's move alone    Accept All Changes
   8    reject Bravo's move alone    Reject All Changes

PART 3 (Q3): oxoffice's redline of the same edit
 1. Open oxoffice-redline.docx. Record whether Word asks to repair it, and
    the Reviewing Pane list as in part 1 step 5 (is each move a "Moved"
    revision, or an insertion plus a deletion?).
 2. Do the eight rows of part 2 on oxoffice-redline.docx. When a move shows
    as an insertion and a deletion, accept or reject the insertion at the end
    ("Alpha" or "Bravo") and record whether the deletion near the start stayed.

Expected by oxoffice (what Word is compared with), for both files:
   row 1: Xray, Bravo, Yankee, Alpha      row 5: Alpha, Xray, Yankee, Bravo
   row 2: Xray, Yankee, Alpha, Bravo      row 6: Xray, Yankee, Alpha, Bravo
   row 3: Alpha, Xray, Yankee, Bravo      row 7: Xray, Bravo, Yankee, Alpha
   row 4: Alpha, Xray, Bravo, Yankee      row 8: Alpha, Xray, Bravo, Yankee

Send back: the answers to parts 1-3 (paragraph lists per row, Reviewing Pane
lists, repair prompt yes/no) and the two `show` outputs of part 1.
"""


def build(outdir):
    outdir = Path(outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    write_docx(
        outdir / "original.docx",
        "".join(paragraph(text) for text in ["Alpha", "Xray", "Bravo", "Yankee"]),
    )
    write_docx(outdir / "oxoffice-redline.docx", OXOFFICE_REDLINE)
    print(INSTRUCTIONS.format(outdir=outdir))


def show(path):
    with zipfile.ZipFile(path) as package:
        xml = package.read("word/document.xml").decode("utf-8")
    body = xml[xml.index("<w:body>") : xml.index("<w:sectPr")]
    body = re.sub(r' w14:(paraId|textId)="[^"]*"', "", body)
    body = re.sub(r' w:rsid\w*="[^"]*"', "", body)
    body = re.sub(r' w16du:dateUtc="[^"]*"', "", body)
    print(f"== {path}")
    print(body.replace("<w:p>", "\n<w:p>").replace("<w:p ", "\n<w:p "))


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "build":
        build(sys.argv[2])
    elif len(sys.argv) == 3 and sys.argv[1] == "show":
        show(sys.argv[2])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
