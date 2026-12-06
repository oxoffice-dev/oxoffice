#!/usr/bin/env python3
"""Word oracle v2: paragraphs moved to the end of the body, resolved one at a time.

Stdlib only. Usage:

    python3 oracle.py build OUTDIR   # write the five files and print what to do in Word
    python3 oracle.py show FILE.docx # print the body XML of a file, for the record

The edit: Alpha, Xray, Bravo, Yankee -> Xray, Yankee, Alpha, Bravo (Alpha and
Bravo moved to the end one after the other), and the same with a one-cell
table "Table" added before them: Xray, Yankee, [Table], Alpha, Bravo.
Each file's word/document.xml is what `oxoffice docx compare --author Oracle
--timestamp 2026-12-06T09:00:00Z` writes, byte for byte:

- branch.docx, branch-table.docx: PR #930. Each move is named, with a range
  on each side; at the end, each move's moveTo marker sits on the mark before
  its text (Alpha's on Yankee's, Bravo's on Alpha's) and the destination
  range starts at the end of that paragraph, so it holds that mark (shape S,
  as in Word check W6). After the table, Alpha keeps its move on its own mark
  and Bravo is written as a deletion and an insertion (one mark cannot carry
  two moveTo markers).
- main.docx, main-table.docx: main before #930, for comparison.

Questions: does Word read each move as a move (Moved From / Moved To), and
does accepting or rejecting one move's destination alone, then all the other
changes, give the document with only that move done or undone?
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


def paragraph(text):
    return f"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"


ORIGINAL = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    f'<w:document xmlns:w="{W}"><w:body>'
    + "".join(paragraph(text) for text in ["Alpha", "Xray", "Bravo", "Yankee"])
    + f"{SECTION}</w:body></w:document>"
)

REDLINES = {
    "branch": (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas'
    '.openxmlformats.org/wordprocessingml/2006/main" xmlns:w16du="http://schemas.microsoft.com/'
    'office/word/2023/wordml/word16du" xmlns:mc="http://schemas.openxmlformats.org/markup-compa'
    'tibility/2006" mc:Ignorable="w16du"><w:body><w:p><w:pPr><w:rPr><w:moveFrom w:id="0" w:auth'
    'or="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></'
    'w:pPr><w:moveFromRangeStart w:id="2" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:nam'
    'e="move2"/><w:moveFrom w:id="4" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:date'
    'Utc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeE'
    'nd w:id="2"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="1" '
    'w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:'
    'rPr></w:pPr><w:moveFromRangeStart w:id="7" w:author="Oracle" w:date="2026-12-06T09:00:00Z"'
    ' w:name="move7"/><w:moveFrom w:id="9" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16d'
    'u:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:moveFrom'
    'RangeEnd w:id="7"/><w:p><w:pPr><w:rPr><w:moveTo w:id="5" w:author="Oracle" w:date="2026-12'
    '-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t'
    '></w:r><w:moveToRangeStart w:id="3" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:name'
    '="move2"/></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="10" w:author="Oracle" w:date="2026-12-0'
    '6T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:moveTo w:id="6" w:au'
    'thor="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t'
    '>Alpha</w:t></w:r></w:moveTo><w:moveToRangeEnd w:id="3"/><w:moveToRangeStart w:id="8" w:au'
    'thor="Oracle" w:date="2026-12-06T09:00:00Z" w:name="move7"/></w:p><w:p><w:moveTo w:id="11"'
    ' w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r'
    '><w:t>Bravo</w:t></w:r></w:moveTo><w:moveToRangeEnd w:id="8"/></w:p><w:sectPr xmlns:w="htt'
    'p://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:pgSz w:w="11906" w:h="16838"'
    '/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:foot'
    'er="708" w:gutter="0"/></w:sectPr></w:body></w:document>'
),
    "main": (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas'
    '.openxmlformats.org/wordprocessingml/2006/main" xmlns:w16du="http://schemas.microsoft.com/'
    'office/word/2023/wordml/word16du" xmlns:mc="http://schemas.openxmlformats.org/markup-compa'
    'tibility/2006" mc:Ignorable="w16du"><w:body><w:p><w:pPr><w:rPr><w:moveFrom w:id="0" w:auth'
    'or="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></'
    'w:pPr><w:moveFromRangeStart w:id="3" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:nam'
    'e="move3"/><w:moveFrom w:id="5" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:date'
    'Utc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeE'
    'nd w:id="3"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="1" '
    'w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:'
    'rPr></w:pPr><w:moveFromRangeStart w:id="8" w:author="Oracle" w:date="2026-12-06T09:00:00Z"'
    ' w:name="move8"/><w:moveFrom w:id="10" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16'
    'du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:moveFro'
    'mRangeEnd w:id="8"/><w:p><w:pPr><w:rPr><w:ins w:id="2" w:author="Oracle" w:date="2026-12-0'
    '6T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t><'
    '/w:r></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="6" w:author="Oracle" w:date="2026-12-06T09:0'
    '0:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:moveToRangeStart w:id="4" '
    'w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:name="move3"/><w:moveTo w:id="7" w:autho'
    'r="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Al'
    'pha</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="4"/><w:p><w:moveToRangeStart w:id='
    '"9" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:name="move8"/><w:moveTo w:id="11" w:'
    'author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w'
    ':t>Bravo</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="9"/><w:sectPr xmlns:w="http:/'
    '/schemas.openxmlformats.org/wordprocessingml/2006/main"><w:pgSz w:w="11906" w:h="16838"/><'
    'w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer='
    '"708" w:gutter="0"/></w:sectPr></w:body></w:document>'
),
    "branch-table": (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas'
    '.openxmlformats.org/wordprocessingml/2006/main" xmlns:w16du="http://schemas.microsoft.com/'
    'office/word/2023/wordml/word16du" xmlns:mc="http://schemas.openxmlformats.org/markup-compa'
    'tibility/2006" mc:Ignorable="w16du"><w:body><w:p><w:pPr><w:rPr><w:moveFrom w:id="0" w:auth'
    'or="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></'
    'w:pPr><w:moveFromRangeStart w:id="10" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:na'
    'me="move10"/><w:moveFrom w:id="12" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:d'
    'ateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRan'
    'geEnd w:id="10"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:del w:id="2" w'
    ':author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:r'
    'Pr></w:pPr><w:del w:id="3" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="'
    '2026-12-06T09:00:00Z"><w:r><w:delText>Bravo</w:delText></w:r></w:del></w:p><w:p><w:r><w:t>'
    'Yankee</w:t></w:r></w:p><w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGri'
    'd><w:gridCol w:w="4000"/></w:tblGrid><w:tr xmlns:w="http://schemas.openxmlformats.org/word'
    'processingml/2006/main"><w:trPr><w:ins w:id="4" w:author="Oracle" w:date="2026-12-06T09:00'
    ':00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:trPr><w:tc xmlns:w="http://schemas.openxml'
    'formats.org/wordprocessingml/2006/main"><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr><'
    'w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:pPr><w:rPr><'
    'w:ins w:id="5" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T0'
    '9:00:00Z"/></w:rPr></w:pPr><w:ins w:id="6" w:author="Oracle" w:date="2026-12-06T09:00:00Z"'
    ' w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Table</w:t></w:r></w:ins></w:p></w:tc></w:'
    'tr></w:tbl><w:p><w:pPr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/ma'
    'in"><w:rPr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:ins w'
    ':id="7" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00'
    'Z"/><w:moveTo w:id="13" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="202'
    '6-12-06T09:00:00Z"/></w:rPr></w:pPr><w:moveToRangeStart w:id="11" w:author="Oracle" w:date'
    '="2026-12-06T09:00:00Z" w:name="move10"/><w:moveTo w:id="14" w:author="Oracle" w:date="202'
    '6-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:mov'
    'eTo></w:p><w:moveToRangeEnd w:id="11"/><w:p><w:pPr><w:rPr><w:ins w:id="8" w:author="Oracle'
    '" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:i'
    'ns w:id="9" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:0'
    '0:00Z"><w:r><w:t>Bravo</w:t></w:r></w:ins></w:p><w:sectPr xmlns:w="http://schemas.openxmlf'
    'ormats.org/wordprocessingml/2006/main"><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="14'
    '40" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0'
    '"/></w:sectPr></w:body></w:document>'
),
    "main-table": (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas'
    '.openxmlformats.org/wordprocessingml/2006/main" xmlns:w16du="http://schemas.microsoft.com/'
    'office/word/2023/wordml/word16du" xmlns:mc="http://schemas.openxmlformats.org/markup-compa'
    'tibility/2006" mc:Ignorable="w16du"><w:body><w:p><w:pPr><w:rPr><w:moveFrom w:id="0" w:auth'
    'or="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></'
    'w:pPr><w:moveFromRangeStart w:id="6" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:nam'
    'e="move6"/><w:moveFrom w:id="8" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:date'
    'Utc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeE'
    'nd w:id="6"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="1" '
    'w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:'
    'rPr></w:pPr><w:moveFromRangeStart w:id="11" w:author="Oracle" w:date="2026-12-06T09:00:00Z'
    '" w:name="move11"/><w:moveFrom w:id="13" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w'
    '16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:moveF'
    'romRangeEnd w:id="11"/><w:p><w:pPr><w:rPr><w:ins w:id="5" w:author="Oracle" w:date="2026-1'
    '2-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:r><w:t>Yankee</w:'
    't></w:r></w:p><w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridC'
    'ol w:w="4000"/></w:tblGrid><w:tr xmlns:w="http://schemas.openxmlformats.org/wordprocessing'
    'ml/2006/main"><w:trPr><w:ins w:id="2" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16d'
    'u:dateUtc="2026-12-06T09:00:00Z"/></w:trPr><w:tc xmlns:w="http://schemas.openxmlformats.or'
    'g/wordprocessingml/2006/main"><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr><w:p xmlns:'
    'w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:pPr><w:rPr><w:ins w:id'
    '="3" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/'
    '></w:rPr></w:pPr><w:ins w:id="4" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dat'
    'eUtc="2026-12-06T09:00:00Z"><w:r><w:t>Table</w:t></w:r></w:ins></w:p></w:tc></w:tr></w:tbl'
    '><w:p><w:pPr><w:rPr><w:moveTo w:id="9" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16'
    'du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:moveToRangeStart w:id="7" w:author="'
    'Oracle" w:date="2026-12-06T09:00:00Z" w:name="move6"/><w:moveTo w:id="10" w:author="Oracle'
    '" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t>'
    '</w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="7"/><w:p><w:moveToRangeStart w:id="12" w:au'
    'thor="Oracle" w:date="2026-12-06T09:00:00Z" w:name="move11"/><w:moveTo w:id="14" w:author='
    '"Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Brav'
    'o</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="12"/><w:sectPr xmlns:w="http://schem'
    'as.openxmlformats.org/wordprocessingml/2006/main"><w:pgSz w:w="11906" w:h="16838"/><w:pgMa'
    'r w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" '
    'w:gutter="0"/></w:sectPr></w:body></w:document>'
),
}

INSTRUCTIONS = """\
Word oracle v2: moves at the end of the body ({outdir})

Word for Mac, driven by AppleScript only (no keystrokes). The calls below are
named as in the Word object model; use their AppleScript equivalents. Open
each file fresh for each step and close it without saving: never save over
the inputs. Files: branch.docx, main.docx, branch-table.docx,
main-table.docx (original.docx is the original, for reference).

How to record the paragraphs: every paragraph of the main story in order
(Document.Paragraphs), its text without the paragraph mark; an empty
paragraph as []; the paragraph in the table's cell as [cell: Table].

STEP 1, for each of the four files: the revisions Word reads
  Open the file. Record whether Word asks to repair it. Record
  Document.Revisions.Count and, for each revision i, Revision.Type
  (wdRevisionMovedFrom, wdRevisionMovedTo, wdRevisionInsert,
  wdRevisionDelete, wdRevisionProperty...) and Revision.Range.Text.

STEP 2, for each of the four files: eight rows
  "Alpha's destination" is the revision whose Type is wdRevisionMovedTo and
  whose Range.Text holds "Alpha" (if Word reads no move there, the
  wdRevisionInsert whose Range.Text holds "Alpha"; say so). Same for Bravo.
  For each row: open the file, call Revision.Accept or Revision.Reject on
  that revision, record Revisions.Count and the paragraphs, then call
  Document.Revisions.AcceptAll or RejectAll and record the paragraphs again.
  Close without saving.
     row  first call                         second call
     1    Accept on Alpha's destination      RejectAll
     2    Accept on Alpha's destination      AcceptAll
     3    Reject on Alpha's destination      AcceptAll
     4    Reject on Alpha's destination      RejectAll
     5    Accept on Bravo's destination      RejectAll
     6    Accept on Bravo's destination      AcceptAll
     7    Reject on Bravo's destination      AcceptAll
     8    Reject on Bravo's destination      RejectAll

Right result after the second call (the document with only that move done or
undone):
  branch.docx and main.docx
     row 1: Xray, Bravo, Yankee, Alpha     row 5: Alpha, Xray, Yankee, Bravo
     row 2: Xray, Yankee, Alpha, Bravo     row 6: Xray, Yankee, Alpha, Bravo
     row 3: Alpha, Xray, Yankee, Bravo     row 7: Xray, Bravo, Yankee, Alpha
     row 4: Alpha, Xray, Bravo, Yankee     row 8: Alpha, Xray, Bravo, Yankee
  branch-table.docx and main-table.docx, rows 1-4 (Alpha)
     row 1: Xray, Bravo, Yankee, Alpha
     row 2: Xray, Yankee, [cell: Table], Alpha, Bravo
     row 3: Alpha, Xray, Yankee, [cell: Table], Bravo
     row 4: Alpha, Xray, Bravo, Yankee
  main-table.docx, rows 5-8 (Bravo is a move there)
     row 5: Alpha, Xray, Yankee, Bravo
     row 6: Xray, Yankee, [cell: Table], Alpha, Bravo
     row 7: Xray, Bravo, Yankee, [cell: Table], Alpha
     row 8: Alpha, Xray, Bravo, Yankee
  branch-table.docx, rows 5-8: Bravo is a deletion plus an insertion there,
  so resolving one half leaves the other: record what Word gives and whether
  the deletion of Bravo after Xray stays after the first call.

Send back: for each file, step 1 (repair prompt, revision list) and the eight
rows of step 2 (Revisions.Count after the first call, paragraphs after each
call).
"""


def write_docx(path, document):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as package:
        package.writestr("[Content_Types].xml", CONTENT_TYPES)
        package.writestr("_rels/.rels", PACKAGE_RELS)
        package.writestr("word/document.xml", document)


def build(outdir):
    outdir = Path(outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    write_docx(outdir / "original.docx", ORIGINAL)
    for name, document in REDLINES.items():
        write_docx(outdir / f"{name}.docx", document)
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
