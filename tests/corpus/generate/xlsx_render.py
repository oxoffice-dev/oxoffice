"""The workbooks written for the xlsx render (#725, specs/2026-11-28-xlsx-render.md, piece 1b).

Eight hand-made workbooks, each one rule per sheet, so that the Excel PDF of each file (exported once on a Mac,
tests/render/references/excel/authored/) shows the rule alone:

- `render-grid`: widths, heights, borders, fills, merges, row and column styles, hidden rows and columns.
- `render-grid-arial`, `render-grid-aptos`: the default widths and heights again, with another Normal font.
- `render-text`: alignment, overflow, numbers in narrow columns, shrink, rotation, rich text, links, RTL, errors.
- `render-pages`: breaks, titles, areas, fit shapes, scales, order, centring, paper sizes, first page number.
- `render-headers`: every `&` code of a header and footer, odd/even, first page, a picture.
- `render-anchors`: pictures, charts and shapes with the three anchors, hidden rows, a chartsheet.
- `render-formats`: conditional formats, data bars, colour scales, icon sets, one table per built-in table style.

Same rules as xlsx_families.py: deterministic, fixed dates, no clock. Names are ASCII escapes for non-ASCII text.
"""

import re
from pathlib import Path

from common import CHART, family
from xlsx_families import ARABIC, CJK, rewrite_part, workbook

BORDER_STYLES = (
    "thin", "medium", "dashed", "dotted", "thick", "double", "hair", "mediumDashed", "dashDot",
    "mediumDashDot", "dashDotDot", "mediumDashDotDot", "slantDashDot",
)
GRADIENT_MARK = "FF123456"


def new_book(path: Path, title: str, font: tuple[str, int] | None = None):
    options = {}
    if font:
        options["default_format_properties"] = {"font_name": font[0], "font_size": font[1]}
    return workbook(path, title, **options)


def label(sheet, row: int, text: str, fmt=None) -> None:
    sheet.write(row, 0, text, fmt)


# --------------------------------------------------------------------- grid


def grid_sheets(book, with_rules: bool) -> None:
    """Default widths and heights: the sheets every font variant shares."""
    sheet = book.add_worksheet("Widths")
    for index, width in enumerate((0.7, 1, 2, 4, 8.43, 10, 15, 20, 40, 80, 150, 255)):
        sheet.set_column(index, index, width)
        sheet.write(0, index, f"w{width}")
        sheet.write_number(1, index, width)
    sheet.write(3, 0, "default width and height, no width set")
    sheet = book.add_worksheet("Heights")
    sheet.set_default_row(15)
    for row, height in enumerate((None, 6, 12.75, 15, 20, 30, 60, 120, 409.5)):
        if height:
            sheet.set_row(row, height)
        sheet.write(row, 0, f"height {height}")
        sheet.write(row, 1, "Tall text", book.add_format({"font_size": 24}))
    sheet.set_row(10, None, None, {"hidden": True})
    sheet.write(10, 0, "hidden row")
    sheet.write(11, 0, "after the hidden row")
    sheet.set_row(12, 8, book.add_format({"font_size": 18}))
    sheet.write(12, 0, "ht 8 smaller than the text")
    sheet.write(14, 0, "several font sizes in a row")
    for index, size in enumerate((8, 11, 14, 20, 36)):
        sheet.write(14, 1 + index, size, book.add_format({"font_size": size}))


@family("render-grid", "xlsx")
def render_grid(path: Path) -> None:
    book = new_book(path, "Render: grid")
    grid_sheets(book, True)

    sheet = book.add_worksheet("Borders")
    sheet.set_column("A:A", 18)
    sheet.set_column("B:C", 12)
    for index, name in enumerate(BORDER_STYLES):
        row = 1 + 2 * index
        sheet.write(row, 0, f"{index + 1} {name}")
        sides = book.add_format({"left": index + 1, "right": index + 1, "top": index + 1, "bottom": index + 1})
        sheet.write(row, 1, "box", sides)
        diag = book.add_format({"diag_type": 3, "diag_border": index + 1, "diag_color": "#C00000"})
        sheet.write(row, 2, "diag", diag)
    base = 1 + 2 * len(BORDER_STYLES) + 1
    sheet.write(base, 0, "shared edges that disagree")
    sheet.write(base + 1, 1, "thin", book.add_format({"right": 1, "bottom": 1}))
    sheet.write(base + 1, 2, "thick", book.add_format({"left": 5, "bottom": 6}))
    sheet.write(base + 2, 1, "red", book.add_format({"top": 1, "right": 2, "right_color": "#FF0000"}))
    sheet.write(base + 2, 2, "blue", book.add_format({"left": 2, "left_color": "#0000FF"}))
    sheet.write(base + 3, 1, "dashed", book.add_format({"right": 3}))
    sheet.write(base + 3, 2, "dotted", book.add_format({"left": 4}))
    sheet.merge_range(base + 5, 1, base + 6, 2, "merged, bordered", book.add_format({"border": 2, "bg_color": "#FFE699"}))
    sheet.merge_range(base + 5, 3, base + 5, 4, "merged row", book.add_format({"border": 1, "align": "center"}))

    sheet = book.add_worksheet("Fills")
    sheet.set_column("A:A", 14)
    sheet.set_column("B:B", 14)
    sheet.write(0, 0, "solid")
    sheet.write(0, 1, "", book.add_format({"bg_color": "#9BC2E6"}))
    for pattern in range(1, 19):
        sheet.write(pattern, 0, f"pattern {pattern}")
        sheet.write(pattern, 1, "", book.add_format({"pattern": pattern, "fg_color": "#C00000", "bg_color": "#FFFF00"}))
    sheet.write(20, 0, "gradient")
    sheet.write(20, 1, "", book.add_format({"bg_color": "#123456"}))
    sheet.write(21, 0, "none")

    sheet = book.add_worksheet("Styled")
    sheet.set_column("A:A", 14, book.add_format({"bg_color": "#E2EFDA"}))
    sheet.set_column("C:C", 14, book.add_format({"bg_color": "#FCE4D6", "bold": True}))
    sheet.set_row(2, None, book.add_format({"bg_color": "#DDEBF7"}))
    sheet.write(0, 1, "a cell in the styled column A")
    sheet.write(2, 1, "a cell in the styled row 3")
    sheet.write(2, 2, "row and column style")
    sheet.write(4, 4, "far cell")
    sheet.set_column("F:G", 12, None, {"hidden": True})
    sheet.write(4, 7, "after hidden F:G")
    sheet.set_row(6, None, None, {"hidden": True})
    sheet.write(7, 0, "row 7 hidden above")
    sheet.write(9, 1, "hidden edge borders", book.add_format({"left": 1, "right": 1}))
    book.close()
    rewrite_part(path, "xl/styles.xml", gradient_fill)


def gradient_fill(styles: str) -> str:
    solid = re.compile(
        rf'<fill><patternFill patternType="solid"><fgColor rgb="{GRADIENT_MARK}"/><bgColor indexed="64"/></patternFill></fill>'
    )
    gradient = (
        '<fill><gradientFill degree="90"><stop position="0"><color rgb="FFFFFFFF"/></stop>'
        '<stop position="1"><color rgb="FF4472C4"/></stop></gradientFill></fill>'
    )
    styles, found = solid.subn(gradient, styles)
    assert found == 1, "the gradient placeholder fill is not in styles.xml"
    return styles


@family("render-grid-arial", "xlsx")
def render_grid_arial(path: Path) -> None:
    book = new_book(path, "Render: grid, Arial 10", ("Arial", 10))
    grid_sheets(book, False)
    book.close()


@family("render-grid-aptos", "xlsx")
def render_grid_aptos(path: Path) -> None:
    book = new_book(path, "Render: grid, Aptos Narrow 11", ("Aptos Narrow", 11))
    grid_sheets(book, False)
    book.close()


# --------------------------------------------------------------------- text


@family("render-text", "xlsx")
def render_text(path: Path) -> None:
    book = new_book(path, "Render: text")
    sheet = book.add_worksheet("Alignment")
    sheet.set_column("A:A", 14)
    sheet.set_column("B:H", 16)
    sheet.set_default_row(30)
    horizontals = ("general", "left", "center", "right", "fill", "justify", "distributed", "center_across")
    verticals = ("top", "vcenter", "bottom", "vjustify", "vdistributed")
    for column, horizontal in enumerate(horizontals):
        sheet.write(0, 1 + column, horizontal)
    for row, vertical in enumerate(verticals):
        sheet.write(1 + row, 0, vertical)
        for column, horizontal in enumerate(horizontals):
            fmt = book.add_format({"align": horizontal, "valign": vertical, "border": 1, "text_wrap": row % 2 == 1})
            sheet.write(1 + row, 1 + column, "Text sample 123", fmt)
    for indent in range(0, 4):
        sheet.write(7 + indent, 0, f"indent {indent}")
        sheet.write(7 + indent, 1, "indented", book.add_format({"align": "left", "indent": indent}))
        sheet.write(7 + indent, 2, "indented", book.add_format({"align": "right", "indent": indent}))
    for index, text in enumerate(("A long sentence that must wrap onto several lines inside its cell", "line one\nline two\nline three", "Unbroken" + "x" * 40)):
        sheet.write(12 + index, 1, text, book.add_format({"text_wrap": True, "valign": "top"}))
    sheet.write(15, 1, "no wrap\nwith line feed")

    sheet = book.add_worksheet("Overflow")
    sheet.set_column("A:F", 10)
    long_text = "A long text that overflows its cell"
    left, right, center = (book.add_format({"align": a}) for a in ("left", "right", "center"))
    sheet.write(0, 0, long_text)
    sheet.write(1, 0, long_text)
    sheet.write(1, 1, "next")
    sheet.write(2, 0, long_text)
    sheet.write_blank(2, 1, None, book.add_format({"bg_color": "#FFFF00"}))
    sheet.write(3, 0, long_text)
    sheet.write(3, 1, " ")
    sheet.write_formula(4, 1, '=""', None, "")
    sheet.write(4, 0, long_text)
    sheet.write(5, 3, long_text, right)
    sheet.write(6, 3, long_text, right)
    sheet.write(6, 2, "left")
    sheet.write(7, 3, long_text, center)
    sheet.write(8, 3, long_text, center)
    sheet.write(8, 2, "l")
    sheet.write(8, 4, "r")
    sheet.write(9, 0, long_text, book.add_format({"align": "center_across"}))
    for column in (1, 2, 3):
        sheet.write_blank(9, column, None, book.add_format({"align": "center_across"}))
    sheet.write(10, 0, 123456789012, book.add_format({}))
    sheet.merge_range(11, 0, 11, 1, "merged " + long_text, left)
    sheet.set_column("C:C", 10, None, {"hidden": True})
    sheet.write(12, 1, long_text)
    sheet.write(12, 3, "after hidden C")
    sheet.write(13, 0, long_text, book.add_format({"border": 1}))
    sheet.write(14, 0, long_text, book.add_format({"text_wrap": True}))

    sheet = book.add_worksheet("Numbers")
    sheet.set_column("A:A", 2)
    sheet.set_column("B:B", 4)
    sheet.set_column("C:C", 8)
    sheet.set_column("D:D", 12)
    sheet.set_column("E:E", 3)
    values = (
        (1234567.891, "General"), (0.000012345, "General"), (123456789.123, "General"), (3.14159265358979, "General"),
        (1234567.891, "#,##0.00"), (46000.5, "yyyy-mm-dd hh:mm"), (46000.5, "dddd, mmmm d, yyyy"), (0.123456, "0.00%"),
        (-1234.5, "#,##0.00;[Red]-#,##0.00"), (5, "0.000E+00"), (1234.5, "_(* #,##0.00_)"), (1234.5, "@"),
    )
    for row, (value, fmt) in enumerate(values):
        for column in range(1, 5):
            sheet.write_number(row, column, value, book.add_format({"num_format": fmt}))
    sheet.write_boolean(14, 1, True)
    sheet.write_boolean(14, 2, False)
    sheet.write_formula(15, 1, "=1/0", None, "#DIV/0!")
    sheet.write_formula(15, 2, "=NA()", None, "#N/A")
    sheet.write_string(16, 1, "long text in a narrow cell")

    sheet = book.add_worksheet("Shrink and rotate")
    sheet.set_column("A:A", 12)
    sheet.set_column("B:B", 14)
    sheet.set_default_row(24)
    for row, size in enumerate((11, 14, 20)):
        sheet.write(row, 0, "Shrink this long text", book.add_format({"shrink": True, "font_size": size}))
        sheet.write(row, 1, "Wrap and shrink together", book.add_format({"shrink": True, "text_wrap": True, "font_size": size}))
    for index, angle in enumerate((0, 30, 45, 90, -30, -90, 270)):
        sheet.write(4, index, f"rot {angle}", book.add_format({"rotation": angle, "border": 1}))
    sheet.set_row(4, 70)
    sheet.write(6, 0, "stacked", book.add_format({"rotation": 270}))
    sheet.write(7, 0, "x", book.add_format({"rotation": 90, "text_wrap": True}))

    sheet = book.add_worksheet("Rich text and links")
    sheet.set_column("A:A", 50)
    bold, red, big = (book.add_format(p) for p in ({"bold": True}, {"color": "#C00000", "italic": True}, {"font_size": 20}))
    sup, sub, strike, underline = (
        book.add_format(p) for p in ({"font_script": 1}, {"font_script": 2}, {"font_strikeout": True}, {"underline": 2})
    )
    sheet.write_rich_string(0, 0, "plain ", bold, "bold ", red, "red italic ", big, "big ", " plain")
    sheet.write_rich_string(1, 0, "x", sup, "2", " and H", sub, "2", "O")
    sheet.write_rich_string(2, 0, "struck ", strike, "through ", underline, "double underline")
    sheet.write(3, 0, "single", book.add_format({"underline": 1}))
    sheet.write(4, 0, "double", book.add_format({"underline": 2}))
    sheet.write(5, 0, "accounting", book.add_format({"underline": 33}))
    sheet.write(6, 0, "struck", book.add_format({"font_strikeout": True}))
    sheet.write_url(8, 0, "https://example.com/page", string="An external link")
    sheet.write_url(9, 0, "internal:'Alignment'!B2", string="An internal link")
    sheet.merge_range(10, 0, 11, 0, "", None)
    sheet.write_url(10, 0, "mailto:someone@example.com", string="A merged link")
    sheet.write(13, 0, CJK)
    sheet.write(14, 0, ARABIC, book.add_format({"reading_order": 2}))
    sheet.write(15, 0, "שלום עולם", book.add_format({"reading_order": 2, "align": "general"}))
    sheet.write(16, 0, ARABIC)
    right = book.add_worksheet("Right to left")
    right.right_to_left()
    right.set_column("A:C", 14)
    right.write_row(0, 0, ("one", "two", "three"))
    right.write(1, 0, ARABIC)
    right.write_row(2, 0, (1, 2, 3))

    sheet = book.add_worksheet("Errors and zeros")
    sheet.set_column("A:A", 24)
    sheet.write_formula(0, 0, "=1/0", None, "#DIV/0!")
    sheet.write_formula(1, 0, "=NA()", None, "#N/A")
    sheet.write_number(2, 0, 0)
    sheet.write(3, 0, "Print errors as dash")
    book.close()


# -------------------------------------------------------------------- pages


def fill_cells(sheet, rows: int, columns: int, width: float = 12, title: str = "") -> None:
    sheet.set_column(0, columns - 1, width)
    for row in range(rows):
        for column in range(columns):
            sheet.write_number(row, column, row * 100 + column)
    if title:
        sheet.write(0, 0, title)


@family("render-pages", "xlsx")
def render_pages(path: Path) -> None:
    book = new_book(path, "Render: pages")

    def page_sheet(name: str, rows: int = 120, columns: int = 14, width: float = 12):
        sheet = book.add_worksheet(name)
        fill_cells(sheet, rows, columns, width, name)
        return sheet

    page_sheet("Automatic breaks", 150, 16, 14)
    sheet = page_sheet("Manual breaks", 60, 12)
    sheet.set_h_pagebreaks([10, 25, 26])
    sheet.set_v_pagebreaks([3, 7])
    sheet = page_sheet("Title rows", 120, 6)
    sheet.repeat_rows(0, 1)
    sheet = page_sheet("Title columns", 40, 24, 12)
    sheet.repeat_columns("A:B")
    sheet = page_sheet("Title both", 120, 24, 12)
    sheet.repeat_rows(0)
    sheet.repeat_columns("A:A")
    sheet = page_sheet("Title in the middle", 120, 6)
    sheet.repeat_rows(60, 61)
    sheet = page_sheet("One area", 60, 12)
    sheet.print_area("B3:F30")
    sheet = page_sheet("Several areas", 60, 12)
    sheet.print_area("A1:C10")
    book.define_name("'Several areas'!_xlnm.Print_Area", "='Several areas'!$A$1:$C$10,'Several areas'!$E$20:$G$40")
    sheet = page_sheet("Whole columns", 20, 6)
    sheet.print_area("A1:C1048576")
    for name, setup in (("Fit 1x1", (1, 1)), ("Fit 1 wide", (1, 0)), ("Fit 2x3", (2, 3)), ("Fit 3 wide", (3, 0))):
        sheet = page_sheet(name, 150, 20)
        sheet.fit_to_pages(*setup)
        if name == "Fit 1 wide":
            sheet.set_landscape()
    for scale in (50, 75, 150, 200):
        sheet = page_sheet(f"Scale {scale}", 80, 12)
        sheet.set_print_scale(scale)
    sheet = page_sheet("Over then down", 120, 24)
    sheet.print_across()
    sheet = page_sheet("Centred", 20, 4)
    sheet.center_horizontally()
    sheet.center_vertically()
    for name, paper in (("A4", 9), ("Legal", 5), ("A3", 8), ("Tabloid", 3)):
        sheet = page_sheet(f"Paper {name}", 60, 10)
        sheet.set_paper(paper)
    sheet = page_sheet("Landscape A4", 60, 14)
    sheet.set_paper(9)
    sheet.set_landscape()
    sheet = page_sheet("Margins", 60, 8)
    sheet.set_margins(left=0.25, right=1.5, top=1.25, bottom=0.5)
    sheet = page_sheet("First page number", 130, 6)
    sheet.set_first_sheet()
    sheet.set_start_page(5)
    sheet.set_footer("&CPage &P of &N")
    sheet = page_sheet("Gridlines and headings", 30, 6)
    sheet.hide_gridlines(0)
    sheet.print_row_col_headers()
    sheet = page_sheet("Row and column breaks fit", 40, 10)
    sheet.set_h_pagebreaks([20])
    sheet.fit_to_pages(1, 0)
    sheet = page_sheet("Hidden sheet", 5, 3)
    sheet.hide()
    sheet = page_sheet("Wide row", 5, 2, 120)
    sheet.set_row(2, 300)
    book.close()


@family("render-headers", "xlsx")
def render_headers(path: Path) -> None:
    book = new_book(path, "Render: headers and footers")
    cases = (
        ("Codes", "&L&F &Z&C&A&R&D &T", "&LPage &P of &N&C&P+1 &P&R&&literal"),
        ("Toggles", "&L&BBold&B &IItalic&I &UUnder&U&C&SStrike&S &XSup&X &YSub&Y&R&EDouble&E", "&C&\"Arial,Bold\"Arial bold &\"Times New Roman,Italic\"Times italic"),
        ("Sizes and colours", "&L&20Large &8small&C&KFF0000Red &K00B050Green", "&C&\"Courier New,Regular\"&14Courier 14&R&12&K0070C0Blue 12"),
        ("Line feeds", "&LTwo\nlines&CMiddle\nof\nthree&RRight", "&LFooter\nTwo lines"),
        ("Colliding sections", "&LA very long left section text that runs into the others&CCentre text that is also long&RRight section long too", "&LShort&CShort&RShort"),
        ("Tall header", "&24Big header", "&24Big footer"),
    )
    for name, header, footer in cases:
        sheet = book.add_worksheet(name)
        fill_cells(sheet, 70, 8, 12, name)
        sheet.set_header(header, {"margin": 0.3})
        sheet.set_footer(footer, {"margin": 0.3})
        if name == "Tall header":
            sheet.set_margins(top=0.5, bottom=0.5)
            sheet.set_header(header, {"margin": 0.1})
    sheet = book.add_worksheet("Odd even first")
    fill_cells(sheet, 200, 6, 12, "Odd even first")
    sheet = book.add_worksheet("Picture")
    fill_cells(sheet, 70, 6, 12, "Picture in header and footer")
    sheet.set_header("&L&G&CTitle", {"image_left": str(CHART)})
    sheet.set_footer("&R&G", {"image_right": str(CHART)})
    for name, options in (("Options off", {"scale_with_doc": False, "align_with_margins": False}), ("Options on", {})):
        sheet = book.add_worksheet(name)
        fill_cells(sheet, 70, 6, 12, name)
        sheet.set_header("&LLeft&CCentre&RRight", options)
        sheet.set_footer("&LLeft &P&RRight &N", options)
        sheet.set_margins(left=1.5, right=1.5)
        sheet.set_print_scale(60)
    book.close()
    # XlsxWriter writes one header and footer; the odd/even and first-page variants are written into the sheet XML.
    odd_even = (
        '<headerFooter differentOddEven="1" differentFirst="1"><oddHeader>&amp;COdd header</oddHeader>'
        "<oddFooter>&amp;COdd footer &amp;P</oddFooter><evenHeader>&amp;CEven header</evenHeader>"
        "<evenFooter>&amp;CEven footer &amp;P</evenFooter><firstHeader>&amp;CFirst header</firstHeader>"
        "<firstFooter>&amp;CFirst footer</firstFooter></headerFooter>"
    )
    add_header_footer(path, "xl/worksheets/sheet7.xml", odd_even)


def add_header_footer(path: Path, part: str, xml: str) -> None:
    def edit(text: str) -> str:
        assert "<headerFooter" not in text
        text, found = re.subn(r"(<pageMargins [^>]*/>)(<pageSetup [^>]*/>)?", lambda m: m.group(0) + xml, text, count=1)
        assert found == 1
        return text

    rewrite_part(path, part, edit)


# ------------------------------------------------------------------ anchors


@family("render-anchors", "xlsx")
def render_anchors(path: Path) -> None:
    book = new_book(path, "Render: anchors")

    def chart():
        chart = book.add_chart({"type": "column"})
        chart.add_series({"values": "=Pictures!$A$1:$A$5", "categories": "=Pictures!$B$1:$B$5"})
        chart.set_size({"width": 300, "height": 180})
        return chart

    sheet = book.add_worksheet("Pictures")
    for row in range(5):
        sheet.write_number(row, 0, (row + 2) * 3)
        sheet.write(row, 1, f"c{row}")
    sheet.set_column("A:J", 12)
    options = (
        ("D2", {"object_position": 1, "x_scale": 0.25, "y_scale": 0.25}),  # moves and sizes with cells: two-cell
        ("D12", {"object_position": 2, "x_scale": 0.25, "y_scale": 0.25}),  # moves, does not size: one-cell
        ("D22", {"object_position": 3, "x_scale": 0.25, "y_scale": 0.25}),  # absolute
        ("D32", {"object_position": 4, "x_scale": 0.25, "y_scale": 0.25}),  # does not print
    )
    for cell, option in options:
        sheet.insert_image(cell, str(CHART), option)
    sheet.write(0, 5, "four pictures: three anchor kinds and one that does not print")
    sheet.insert_chart("H12", chart(), {"object_position": 1})
    sheet.insert_chart("H32", chart(), {"object_position": 3})
    sheet.insert_image("A42", str(CHART), {"x_scale": 0.2, "y_scale": 0.2, "x_offset": 10, "y_offset": 7})

    sheet = book.add_worksheet("Hidden rows")
    sheet.set_column("A:E", 12)
    for row in range(30):
        sheet.write(row, 0, f"row {row + 1}")
    for row in (3, 4, 5):
        sheet.set_row(row, None, None, {"hidden": True})
    sheet.insert_image("B3", str(CHART), {"object_position": 1, "x_scale": 0.3, "y_scale": 0.5})
    sheet.insert_image("B12", str(CHART), {"object_position": 2, "x_scale": 0.3, "y_scale": 0.2})
    sheet.insert_chart("D3", chart(), {"object_position": 1})

    sheet = book.add_worksheet("Cropped and rotated")
    sheet.insert_image("B2", str(CHART), {"x_scale": 0.3, "y_scale": 0.3})
    sheet.insert_textbox("B15", "Rotated box", {"width": 160, "height": 60, "object_position": 1})
    sheet.insert_textbox("F15", "Filled box", {"width": 160, "height": 60, "fill": {"color": "#FFE699"}, "line": {"color": "#C00000", "width": 2}})
    sheet.insert_textbox("B25", "Centred text", {"width": 200, "height": 80, "align": {"horizontal": "center", "vertical": "middle"}, "font": {"size": 14, "bold": True}})

    sheet = book.add_worksheet("Split by a page")
    sheet.set_column("A:F", 12)
    for row in range(120):
        sheet.write(row, 0, f"row {row + 1}")
    sheet.insert_image("B40", str(CHART), {"x_scale": 0.9, "y_scale": 0.9})
    sheet.insert_chart("C30", chart())

    sheet = book.add_worksheet("Shapes")
    sheet.insert_textbox("A2", "A text box", {"width": 150, "height": 50})
    sheet.insert_textbox("D2", "Another", {"width": 150, "height": 50, "line": {"none": True}, "fill": {"color": "#9BC2E6"}})
    sheet.insert_textbox("A10", "Three lines\nof\ntext", {"width": 120, "height": 90, "font": {"name": "Times New Roman", "size": 16}})

    chartsheet = book.add_chartsheet("Chart sheet")
    chartsheet.set_chart(chart())
    chartsheet.set_landscape()
    chartsheet.set_paper(9)
    book.close()


# ------------------------------------------------------------------ formats

TABLE_STYLES = (
    [f"Table Style Light {n}" for n in range(1, 22)]
    + [f"Table Style Medium {n}" for n in range(1, 29)]
    + [f"Table Style Dark {n}" for n in range(1, 12)]
)
ICON_SETS = (
    "3_arrows", "3_arrows_gray", "3_flags", "3_traffic_lights", "3_traffic_lights_rimmed", "3_signs", "3_symbols",
    "3_symbols_circled", "4_arrows", "4_arrows_gray", "4_red_to_black", "4_ratings", "4_traffic_lights", "5_arrows",
    "5_arrows_gray", "5_ratings", "5_quarters", "5_boxes",
)


@family("render-formats", "xlsx")
def render_formats(path: Path) -> None:
    book = new_book(path, "Render: formats")
    red = book.add_format({"bg_color": "#FFC7CE", "font_color": "#9C0006"})
    green = book.add_format({"bg_color": "#C6EFCE", "font_color": "#006100", "bold": True})
    bordered = book.add_format({"border": 1, "border_color": "#0000FF", "underline": 1, "italic": True})
    money = book.add_format({"num_format": '0.00" EUR"', "font_strikeout": True})

    sheet = book.add_worksheet("Rules")
    sheet.set_column("A:H", 14)
    for row in range(1, 21):
        sheet.write_number(row, 0, row * 5 % 37)
        sheet.write(row, 1, ("alpha", "beta", "gamma", "delta", "alphabet")[row % 5])
        sheet.write_number(row, 2, row % 4)
        sheet.write_number(row, 3, (row - 10) * 3)
        sheet.write_blank(row, 4, None) if row % 3 == 0 else sheet.write_number(row, 4, row)
    sheet.write_row(0, 0, ("cellIs", "text", "dups", "top/bottom", "blanks"))
    sheet.conditional_format("A2:A21", {"type": "cell", "criteria": ">", "value": 20, "format": red})
    sheet.conditional_format("A2:A21", {"type": "cell", "criteria": "between", "minimum": 5, "maximum": 15, "format": green})
    sheet.conditional_format("B2:B21", {"type": "text", "criteria": "begins with", "value": "al", "format": bordered})
    sheet.conditional_format("B2:B21", {"type": "text", "criteria": "containing", "value": "mm", "format": money})
    sheet.conditional_format("C2:C21", {"type": "duplicate", "format": red})
    sheet.conditional_format("D2:D21", {"type": "top", "value": 3, "format": green})
    sheet.conditional_format("D2:D21", {"type": "bottom", "value": 25, "criteria": "%", "format": red})
    sheet.conditional_format("E2:E21", {"type": "blanks", "format": red})
    sheet.conditional_format("F2:F21", {"type": "average", "criteria": "above", "format": green})
    sheet.write_column(1, 5, [v * 3 % 11 for v in range(20)])
    sheet.conditional_format("A2:A21", {"type": "cell", "criteria": ">", "value": 30, "format": green, "stop_if_true": True})

    sheet = book.add_worksheet("Scales and bars")
    sheet.set_column("A:F", 14)
    for row in range(12):
        sheet.write_number(row, 0, row * 9)
        sheet.write_number(row, 1, row * 9)
        sheet.write_number(row, 2, (row - 6) * 7)
        sheet.write_number(row, 3, row * 9)
        sheet.write_number(row, 4, (row - 6) * 7)
    sheet.conditional_format("A1:A12", {"type": "2_color_scale", "min_color": "#FFFFFF", "max_color": "#F8696B"})
    sheet.conditional_format("B1:B12", {"type": "3_color_scale"})
    sheet.conditional_format("C1:C12", {"type": "3_color_scale", "min_type": "num", "min_value": -20, "mid_type": "percentile", "mid_value": 30, "max_type": "max"})
    sheet.conditional_format("D1:D12", {"type": "data_bar"})
    sheet.conditional_format("E1:E12", {"type": "data_bar", "bar_solid": True, "bar_negative_color": "#00B050", "bar_axis_position": "middle", "bar_only": True})
    sheet.conditional_format("F1:F12", {"type": "data_bar", "data_bar_2010": True, "bar_direction": "right", "min_type": "num", "min_value": 0, "max_type": "num", "max_value": 200})
    sheet.write_column(0, 5, [v * 11 for v in range(12)])

    sheet = book.add_worksheet("Icon sets")
    sheet.set_column("A:C", 14)
    for index, name in enumerate(ICON_SETS):
        sheet.write(index, 0, name)
        for step in range(5):
            sheet.write_number(index, 1 + step, step * 25)
        sheet.conditional_format(index, 1, index, 5, {"type": "icon_set", "icon_style": name})
    sheet.conditional_format(20, 1, 20, 5, {"type": "icon_set", "icon_style": "3_arrows", "reverse_icons": True, "icons_only": True})
    sheet.write_row(20, 0, ("reversed, icons only",))
    sheet.write_row(21, 1, (10, 50, 90))
    sheet.conditional_format("B22:D22", {"type": "icon_set", "icon_style": "3_traffic_lights", "icons": [{"criteria": ">=", "type": "number", "value": 80}, {"criteria": ">=", "type": "number", "value": 40}]})

    for index in range(0, len(TABLE_STYLES), 20):
        sheet = book.add_worksheet(f"Tables {index // 20 + 1}")
        sheet.set_column("A:Z", 9)
        for offset, style in enumerate(TABLE_STYLES[index : index + 20]):
            column = (offset % 4) * 6
            row = (offset // 4) * 9
            sheet.write(row, column, style[len("Table Style "):])
            sheet.add_table(
                row + 1,
                column,
                row + 6,
                column + 3,
                {
                    "name": f"T{index + offset + 1}",
                    "style": style,
                    "total_row": True,
                    "banded_columns": offset % 2 == 1,
                    "first_column": offset % 3 == 0,
                    "columns": [
                        {"header": "Item", "total_string": "Total"},
                        {"header": "Qty", "total_function": "sum"},
                        {"header": "Price", "total_function": "sum"},
                        {"header": "Note"},
                    ],
                    "data": [[f"item {n}", n * 2, n * 7 % 13, "x"] for n in range(1, 5)],
                },
            )
    book.close()
