#!/usr/bin/env python3
"""Word oracles v2 and v3: paragraphs moved to the end of the body, resolved one move at a time.

Stdlib only. Usage:

    python3 oracle.py build OUTDIR   # write the files and print what to do in Word (v3)
    python3 oracle.py show FILE.docx # print the body XML of a file, for the record

The edit: Alpha, Xray, Bravo, Yankee -> Xray, Yankee, Alpha, Bravo (Alpha and
Bravo moved to the end one after the other), and the same with a one-cell
table "Table" added before them: Xray, Yankee, [Table], Alpha, Bravo. Each
file's word/document.xml is what `oxoffice docx compare --author Oracle
--timestamp 2026-12-06T09:00:00Z` writes on main (baa2488c), byte for byte:

- compared.docx: each move named, with a range on each side. Yankee's mark
  is a plain insertion, Alpha's destination carries its move on its own
  mark, and Bravo's destination is the body's last paragraph, whose
  untracked mark only Bravo's moveTo range holds.
- compared-table.docx: the same with the table, inserted, between Yankee
  and Alpha.

Questions: does Word read each move as a move (Moved From / Moved To), and
what does accepting or rejecting one move's destination alone, then all the
other changes, give? Results: RESULTS.md beside this script. The run also
had PR #930's redliner shapes (branch.docx, branch-table.docx), dropped
with that PR; RESULTS.md keeps what Word gave for them.

v3 showed Word the shapes PR #932's compare wrote at ca21fe3d and v2 did
not cover, each file's word/document.xml byte for byte that compare's
output with the same author and timestamp. Word left a revision it cannot
resolve in the first two (RESULTS.md), so compare now writes a lone move
at the end as main does; block-and-move.docx is still its output, byte
for byte (the tests check it):

- single.docx: Alpha, Xray, Yankee -> Xray, Yankee, Alpha. One named move,
  Yankee's mark a plain insertion, Alpha's destination the body's last
  paragraph, its untracked mark held by the move's range.
- block.docx: Alpha, Bravo, Xray, Yankee -> Xray, Yankee, Alpha, Bravo. One
  named move of two paragraphs, its moveTo range holding the last mark.
- block-and-move.docx: Alpha, Whiskey, Xray, Bravo, Charlie, Yankee, Zulu ->
  Whiskey, Xray, Yankee, Zulu, Alpha, Bravo, Charlie. Alpha moved alone and
  the block Bravo, Charlie moved after it: two named moves.

v3 also resolves each move on its source (moved-from) side.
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


def document(texts):
    return (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        f'<w:document xmlns:w="{W}"><w:body>'
        + "".join(paragraph(text) for text in texts)
        + f"{SECTION}</w:body></w:document>"
    )


# The compare inputs: each redline is the comparison of its original with
# its edited version.
INPUTS = {
    "compared": (["Alpha", "Xray", "Bravo", "Yankee"], ["Xray", "Yankee", "Alpha", "Bravo"]),
    "single": (["Alpha", "Xray", "Yankee"], ["Xray", "Yankee", "Alpha"]),
    "block": (["Alpha", "Bravo", "Xray", "Yankee"], ["Xray", "Yankee", "Alpha", "Bravo"]),
    "block-and-move": (
        ["Alpha", "Whiskey", "Xray", "Bravo", "Charlie", "Yankee", "Zulu"],
        ["Whiskey", "Xray", "Yankee", "Zulu", "Alpha", "Bravo", "Charlie"],
    ),
}

REDLINES = {
    "compared": (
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
    "compared-table": (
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
    "single": (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas'
        '.openxmlformats.org/wordprocessingml/2006/main" xmlns:w16du="http://schemas.microsoft.com/'
        'office/word/2023/wordml/word16du" xmlns:mc="http://schemas.openxmlformats.org/markup-compa'
        'tibility/2006" mc:Ignorable="w16du"><w:body><w:p><w:pPr><w:rPr><w:moveFrom w:id="0" w:auth'
        'or="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></'
        'w:pPr><w:moveFromRangeStart w:id="2" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:nam'
        'e="move2"/><w:moveFrom w:id="4" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:date'
        'Utc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeE'
        'nd w:id="2"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:ins w:id="1" w:aut'
        'hor="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr><'
        '/w:pPr><w:r><w:t>Yankee</w:t></w:r></w:p><w:p><w:moveToRangeStart w:id="3" w:author="Oracl'
        'e" w:date="2026-12-06T09:00:00Z" w:name="move2"/><w:moveTo w:id="5" w:author="Oracle" w:da'
        'te="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r>'
        '</w:moveTo></w:p><w:moveToRangeEnd w:id="3"/><w:sectPr xmlns:w="http://schemas.openxmlform'
        'ats.org/wordprocessingml/2006/main"><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440"'
        ' w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/>'
        '</w:sectPr></w:body></w:document>'
    ),
    "block": (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas'
        '.openxmlformats.org/wordprocessingml/2006/main" xmlns:w16du="http://schemas.microsoft.com/'
        'office/word/2023/wordml/word16du" xmlns:mc="http://schemas.openxmlformats.org/markup-compa'
        'tibility/2006" mc:Ignorable="w16du"><w:body><w:p><w:pPr><w:rPr><w:moveFrom w:id="0" w:auth'
        'or="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></'
        'w:pPr><w:moveFromRangeStart w:id="3" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:nam'
        'e="move3"/><w:moveFrom w:id="5" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:date'
        'Utc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:p><w:pPr><w:rP'
        'r><w:moveFrom w:id="6" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026'
        '-12-06T09:00:00Z"/></w:rPr></w:pPr><w:moveFrom w:id="7" w:author="Oracle" w:date="2026-12-'
        '06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Bravo</w:t></w:r></w:moveFrom'
        '></w:p><w:moveFromRangeEnd w:id="3"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:r'
        'Pr><w:ins w:id="2" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-'
        '06T09:00:00Z"/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:mov'
        'eTo w:id="8" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:'
        '00:00Z"/></w:rPr></w:pPr><w:moveToRangeStart w:id="4" w:author="Oracle" w:date="2026-12-06'
        'T09:00:00Z" w:name="move3"/><w:moveTo w:id="9" w:author="Oracle" w:date="2026-12-06T09:00:'
        '00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:p'
        '><w:moveTo w:id="10" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-1'
        '2-06T09:00:00Z"><w:r><w:t>Bravo</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="4"/><w'
        ':sectPr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:pgSz w:w'
        '="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w'
        ':header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>'
    ),
    "block-and-move": (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas'
        '.openxmlformats.org/wordprocessingml/2006/main" xmlns:w16du="http://schemas.microsoft.com/'
        'office/word/2023/wordml/word16du" xmlns:mc="http://schemas.openxmlformats.org/markup-compa'
        'tibility/2006" mc:Ignorable="w16du"><w:body><w:p><w:pPr><w:rPr><w:moveFrom w:id="0" w:auth'
        'or="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></'
        'w:pPr><w:moveFromRangeStart w:id="4" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:nam'
        'e="move4"/><w:moveFrom w:id="6" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:date'
        'Utc="2026-12-06T09:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeE'
        'nd w:id="4"/><w:p><w:r><w:t>Whiskey</w:t></w:r></w:p><w:p><w:r><w:t>Xray</w:t></w:r></w:p>'
        '<w:p><w:pPr><w:rPr><w:moveFrom w:id="1" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w1'
        '6du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:moveFromRangeStart w:id="9" w:autho'
        'r="Oracle" w:date="2026-12-06T09:00:00Z" w:name="move9"/><w:moveFrom w:id="11" w:author="O'
        'racle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Bravo<'
        '/w:t></w:r></w:moveFrom></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="12" w:author="Oracle" w'
        ':date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:move'
        'From w:id="13" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T0'
        '9:00:00Z"><w:r><w:t>Charlie</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="9"/><w'
        ':p><w:r><w:t>Yankee</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:ins w:id="3" w:author="Oracle" '
        'w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:r><'
        'w:t>Zulu</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="7" w:author="Oracle" w:date="'
        '2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"/></w:rPr></w:pPr><w:moveToRange'
        'Start w:id="5" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w:name="move4"/><w:moveTo w'
        ':id="8" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00'
        'Z"><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="5"/><w:p><w:pPr><w:'
        'rPr><w:moveTo w:id="14" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:dateUtc="202'
        '6-12-06T09:00:00Z"/></w:rPr></w:pPr><w:moveToRangeStart w:id="10" w:author="Oracle" w:date'
        '="2026-12-06T09:00:00Z" w:name="move9"/><w:moveTo w:id="15" w:author="Oracle" w:date="2026'
        '-12-06T09:00:00Z" w16du:dateUtc="2026-12-06T09:00:00Z"><w:r><w:t>Bravo</w:t></w:r></w:move'
        'To></w:p><w:p><w:moveTo w:id="16" w:author="Oracle" w:date="2026-12-06T09:00:00Z" w16du:da'
        'teUtc="2026-12-06T09:00:00Z"><w:r><w:t>Charlie</w:t></w:r></w:moveTo></w:p><w:moveToRangeE'
        'nd w:id="10"/><w:sectPr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/m'
        'ain"><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440"'
        ' w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:documen'
        't>'
    ),
}

INSTRUCTIONS = """\
Word oracle v3: named moves at the end of the body ({outdir})

Word for Mac, driven by AppleScript only (no keystrokes). The calls below are
named as in the Word object model; use their AppleScript equivalents. Open
each file fresh for each row and close it without saving: never save over
the inputs. Files: single.docx, block.docx, block-and-move.docx (the
*-original.docx and *-edited.docx files are the compare inputs, for
reference; compared.docx and compared-table.docx were run in v2).

How to record the paragraphs: every paragraph of the main story in order
(Document.Paragraphs), its text without the paragraph mark; an empty
paragraph as [].

STEP 1, for each file: the revisions Word reads
  Open the file. Record whether Word asks to repair it. Record
  Document.Revisions.Count and, for each revision i, Revision.Type
  (wdRevisionMovedFrom, wdRevisionMovedTo, wdRevisionInsert,
  wdRevisionDelete, wdRevisionProperty...) and Revision.Range.Text.

STEP 2, for each file and each move: eight rows
  The moves: Alpha in single.docx; Alpha (the block Alpha, Bravo) in
  block.docx; Alpha, then Bravo (the block Bravo, Charlie) in
  block-and-move.docx. A move's "destination" is the revision whose Type is
  wdRevisionMovedTo and whose Range.Text holds the move's first word, its
  "source" the wdRevisionMovedFrom one (if Word reads no move there, the
  wdRevisionInsert or wdRevisionDelete that holds it; say so).
  For each row: open the file, call Revision.Accept or Revision.Reject on
  that revision, record Revisions.Count and the paragraphs, then call
  Document.Revisions.AcceptAll or RejectAll and record the paragraphs again.
  Close without saving.
     row  first call                  second call
     1    Accept on the destination   RejectAll
     2    Accept on the destination   AcceptAll
     3    Reject on the destination   AcceptAll
     4    Reject on the destination   RejectAll
     5    Accept on the source        RejectAll
     6    Accept on the source        AcceptAll
     7    Reject on the source        AcceptAll
     8    Reject on the source        RejectAll

Right result after the second call (the document with only that move done or
undone):
  single.docx, Alpha
     rows 1, 2, 5, 6: Xray, Yankee, Alpha
     rows 3, 4, 7, 8: Alpha, Xray, Yankee
  block.docx, Alpha
     rows 1, 2, 5, 6: Xray, Yankee, Alpha, Bravo
     rows 3, 4, 7, 8: Alpha, Bravo, Xray, Yankee
  block-and-move.docx, Alpha
     rows 1, 5: Whiskey, Xray, Bravo, Charlie, Yankee, Zulu, Alpha
     rows 2, 6: Whiskey, Xray, Yankee, Zulu, Alpha, Bravo, Charlie
     rows 3, 7: Alpha, Whiskey, Xray, Yankee, Zulu, Bravo, Charlie
     rows 4, 8: Alpha, Whiskey, Xray, Bravo, Charlie, Yankee, Zulu
  block-and-move.docx, Bravo
     rows 1, 5: Alpha, Whiskey, Xray, Yankee, Zulu, Bravo, Charlie
     rows 2, 6: Whiskey, Xray, Yankee, Zulu, Alpha, Bravo, Charlie
     rows 3, 7: Whiskey, Xray, Bravo, Charlie, Yankee, Zulu, Alpha
     rows 4, 8: Alpha, Whiskey, Xray, Bravo, Charlie, Yankee, Zulu

Send back: for each file, step 1 (repair prompt, revision list) and the rows
of step 2 (Revisions.Count after the first call, paragraphs after each
call).
"""

V2_INSTRUCTIONS = """\
Word oracle v2: moves at the end of the body ({outdir})

Word for Mac, driven by AppleScript only (no keystrokes). The calls below are
named as in the Word object model; use their AppleScript equivalents. Open
each file fresh for each step and close it without saving: never save over
the inputs. Files: compared.docx, compared-table.docx (compared-original.docx is the
original, for reference).

How to record the paragraphs: every paragraph of the main story in order
(Document.Paragraphs), its text without the paragraph mark; an empty
paragraph as []; the paragraph in the table's cell as [cell: Table].

STEP 1, for each file: the revisions Word reads
  Open the file. Record whether Word asks to repair it. Record
  Document.Revisions.Count and, for each revision i, Revision.Type
  (wdRevisionMovedFrom, wdRevisionMovedTo, wdRevisionInsert,
  wdRevisionDelete, wdRevisionProperty...) and Revision.Range.Text.

STEP 2, for each file: eight rows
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
  compared.docx
     row 1: Xray, Bravo, Yankee, Alpha     row 5: Alpha, Xray, Yankee, Bravo
     row 2: Xray, Yankee, Alpha, Bravo     row 6: Xray, Yankee, Alpha, Bravo
     row 3: Alpha, Xray, Yankee, Bravo     row 7: Xray, Bravo, Yankee, Alpha
     row 4: Alpha, Xray, Bravo, Yankee     row 8: Alpha, Xray, Bravo, Yankee
  compared-table.docx
     row 1: Xray, Bravo, Yankee, Alpha
     row 2: Xray, Yankee, [cell: Table], Alpha, Bravo
     row 3: Alpha, Xray, Yankee, [cell: Table], Bravo
     row 4: Alpha, Xray, Bravo, Yankee
     row 5: Alpha, Xray, Yankee, Bravo
     row 6: Xray, Yankee, [cell: Table], Alpha, Bravo
     row 7: Xray, Bravo, Yankee, [cell: Table], Alpha
     row 8: Alpha, Xray, Bravo, Yankee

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
    for name, (original, edited) in INPUTS.items():
        write_docx(outdir / f"{name}-original.docx", document(original))
        write_docx(outdir / f"{name}-edited.docx", document(edited))
    for name, redline in REDLINES.items():
        write_docx(outdir / f"{name}.docx", redline)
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
