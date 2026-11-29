"""Rich text from Python: runs are read from a cell and written by set_rich_text."""

import io
import zipfile

import pytest

from oxoffice.xlsx import RichRun, Workbook, XlsxError

MAIN = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'
SST = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings"
SST_TYPE = "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"


def workbook_with_strings(cells: str, items: str) -> Workbook:
    """A workbook whose first sheet holds ``cells`` and whose shared strings are ``items``."""
    saved = io.BytesIO()
    source = zipfile.ZipFile(io.BytesIO(Workbook(sheets=["Main"]).to_bytes()))
    with zipfile.ZipFile(saved, "w") as out:
        for name in source.namelist():
            data = source.read(name).decode()
            if name == "xl/worksheets/sheet1.xml":
                data = f'<worksheet {MAIN}><sheetData><row r="1">{cells}</row></sheetData></worksheet>'
            elif name == "xl/_rels/workbook.xml.rels":
                data = data.replace(
                    "</Relationships>",
                    f'<Relationship Id="rId99" Type="{SST}" Target="sharedStrings.xml"/></Relationships>',
                )
            elif name == "[Content_Types].xml":
                data = data.replace(
                    "</Types>", f'<Override PartName="/xl/sharedStrings.xml" ContentType="{SST_TYPE}"/></Types>'
                )
            out.writestr(name, data)
        out.writestr("xl/sharedStrings.xml", f"<sst {MAIN} count=\"1\" uniqueCount=\"1\">{items}</sst>")
    return Workbook.from_bytes(saved.getvalue())


def test_a_font_and_a_run_print_the_parts_they_set():
    ws = Workbook(sheets=["Main"]).sheets[0]
    every = {
        "bold": True,
        "italic": True,
        "strike": True,
        "underline": "double",
        "vertical_align": "superscript",
        "font_name": "Arial",
        "font_size": 12,
        "font_color": "C00000",
    }
    ws.set_rich_text("A1", ["plain ", ("bold", {"bold": True, "font_color": "C00000"}), ("every", every)])
    plain, bold, full = ws.cell("A1").runs
    assert [repr(plain.font), repr(bold.font)] == ["<Font>", "<Font bold color=C00000>"]
    assert [repr(plain), repr(bold)] == ['<RichRun "plain ">', '<RichRun "bold" bold color=C00000>']
    parts = 'name="Arial" size=12 bold italic strike underline=double vertical_align=superscript color=C00000'
    assert (repr(full.font), repr(full)) == (f"<Font {parts}>", f'<RichRun "every" {parts}>')
    # A cell's resolved font always has its name and size.
    assert repr(ws.cell("B1").style.font) == '<Font name="Calibri" size=11 color=000000>'


def test_runs_are_written_read_back_and_a_set_value_turns_the_cell_plain():
    wb = Workbook(sheets=["Main"])
    ws = wb.sheets[0]
    ws.set_rich_text(
        "A1",
        [
            "plain ",
            ("bold red", {"bold": True, "font_color": "C00000", "font_size": 12, "underline": "double"}),
            RichRun("sup", vertical_align="superscript", underline=True, scheme="minor", family=2, charset=134),
        ],
    )
    ws.set_value("A2", "plain")
    reread = Workbook.from_bytes(wb.to_bytes()).sheets[0]
    cell = reread.cell("A1")
    assert cell.value == "plain bold redsup"
    assert [run.text for run in cell.runs] == ["plain ", "bold red", "sup"]
    assert cell.runs[0].font.bold is False
    red = cell.runs[1].font
    assert (red.bold, red.size, red.underline, red.color.rgb) == (True, 12.0, "double", "C00000")
    sup = cell.runs[2]
    assert (sup.font.vertical_align, sup.font.underline) == ("superscript", "single")
    assert (sup.family, sup.charset, sup.scheme) == (2, 134, "minor")
    assert reread.cell("A2").runs == []

    # What was read writes back as it was, and set_value makes the cell plain.
    ws.set_rich_text("B1", cell.runs)
    assert Workbook.from_bytes(wb.to_bytes()).sheets[0].cell("B1").runs == cell.runs
    ws.set_value("A1", "plain now")
    assert ws.cell("A1").runs == []

    refused = [
        [("x", {"font_size": 0})],
        [("x", {"shiny": True})],
        [("x", {"scheme": "huge"})],
        [("x", {"charset": 256})],
        [("x", {"family": 15})],
        [3],
    ]
    for bad in refused:
        with pytest.raises((XlsxError, ValueError, TypeError)):
            ws.set_rich_text("C1", bad)


def test_runs_read_from_a_file_copy_whole_with_their_theme_colour_and_font_scheme():
    wb = workbook_with_strings(
        '<c r="A1" t="s"><v>0</v></c>',
        "<si>"
        '<r><rPr><b/><u/><color theme="4" tint="0.4"/><rFont val="Calibri"/><family val="2"/><charset val="1"/>'
        '<scheme val="minor"/></rPr><t>theme</t></r>'
        '<r><rPr><color indexed="10"/></rPr><t>indexed</t></r>'
        '<r><rPr><color auto="1"/></rPr><t>auto</t></r>'
        "<r><t>_x00</t></r><r><t>41_</t></r></si>",
    )
    ws = wb.sheets[0]
    runs = ws.cell("A1").runs
    theme, indexed, auto = (run.font.color for run in runs[:3])
    assert (theme.source, theme.index, theme.tint) == ("theme", 4, 0.4)
    assert (indexed.source, indexed.index, auto.source) == ("indexed", 10, "auto")
    assert (runs[0].font.underline, runs[0].family, runs[0].charset, runs[0].scheme) == ("single", 2, 1, "minor")
    assert ws.cell("A1").value == "themeindexedauto_x0041_"

    ws.set_rich_text("B1", runs)
    copy = Workbook.from_bytes(wb.to_bytes()).sheets[0].cell("B1")
    assert copy.runs == runs
    assert copy.value == ws.cell("A1").value
