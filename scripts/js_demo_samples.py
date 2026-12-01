"""Make the sample files of the demo page, with the oxoffice Python package.

    python3 scripts/js_demo_samples.py OUT_DIR

Nothing here is committed as a binary: scripts/js_site.py runs this script (with an interpreter that has `oxoffice`
installed: a wheel of the release, or `maturin develop`) and the files go into the site under `samples/`, with
`samples/index.json` listing them for the page. Every sample is built by the library, so it is always a file the
current version reads and writes. The charts are the library's own; the one sheet with text that is not English is Arabic.
"""

import json
import sys
import zipfile
from pathlib import Path

from oxoffice.docx import CategoryChartData as DocxChartData
from oxoffice.docx import Document, Inches as DocxInches, XL_CHART_TYPE as DocxChartType
from oxoffice.pptx import CategoryChartData, Inches, Presentation, XL_CHART_TYPE, RGBColor
from oxoffice.xlsx import Workbook

STAMP = "2026-11-30T09:00:00Z"
STAMP_LATER = "2026-12-01T14:30:00Z"


# ---------------------------------------------------------------- Word


def chart_data(categories, series, cls=DocxChartData):
    data = cls()
    data.categories = categories
    for name, values in series:
        data.add_series(name, values)
    return data


def report():
    doc = Document()
    props = doc.core_properties
    props.title = "Quarterly report"
    props.author = "Finance team"
    props.subject = "Q3 results"
    doc.set_header("Acme Ltd - Quarterly report")
    doc.set_footer("Confidential - for the board")

    doc.add_heading("Quarterly report", level=0)
    doc.add_paragraph("Third quarter, prepared by the finance team for the board of Acme Ltd.")
    doc.add_heading("Summary", level=1)
    doc.add_paragraph(
        "Revenue grew by 12 % over the quarter, led by the northern region. Costs stayed flat, so the operating margin "
        "improved by two points. The three things to know:"
    )
    for text in (
        "Revenue reached 1.2 million, 12 % above the second quarter.",
        "The northern region delivered 40 % of the growth.",
        "The new price list starts in the fourth quarter.",
    ):
        doc.add_bullet_list_item(text)

    doc.add_heading("Results by region", level=1)
    doc.add_paragraph("Revenue and margin of each region, in thousands.")
    rows = [("Region", "Q2", "Q3", "Change"), ("North", "310", "384", "+24 %"), ("South", "280", "301", "+8 %"),
            ("East", "265", "271", "+2 %"), ("West", "245", "262", "+7 %")]
    table = doc.add_table(len(rows), 4)
    for r, row in enumerate(rows):
        for c, text in enumerate(row):
            table.cell(r, c).text = text
    try:
        table.style = "Light Grid Accent 1"
    except Exception:
        pass

    doc.add_heading("Revenue trend", level=1)
    doc.add_paragraph("Revenue of the four quarters of the year, by product line, in thousands.")
    doc.add_chart(
        DocxChartType.COLUMN_CLUSTERED,
        chart_data(["Q1", "Q2", "Q3", "Q4"], [("Services", (180, 210, 240, 260)), ("Licences", (120, 140, 170, 190))]),
        DocxInches(6), DocxInches(3),
    )

    doc.add_heading("Outlook", level=1)
    doc.add_paragraph(
        "We expect the fourth quarter to follow the same path. The main risk is the delay of the new price list; the "
        "main opportunity is the renewal of the three largest contracts, which together make a quarter of the revenue."
    )
    doc.add_paragraph("Questions on this report go to the finance team.")
    return doc


def agreement():
    doc = Document()
    props = doc.core_properties
    props.title = "Service agreement"
    props.author = "Legal team"
    doc.set_header("Service agreement")
    doc.set_footer("Template - fields are in double braces")
    doc.add_heading("Service agreement", level=0)
    doc.add_paragraph("This agreement is made on {{date}} between Acme Ltd (the supplier) and {{client}} (the client).")
    doc.add_heading("1. Services", level=1)
    doc.add_paragraph(
        "The supplier provides the client with the services described in the order form, with the care of a "
        "professional, and reports on them every month."
    )
    doc.add_heading("2. Fees", level=1)
    doc.add_paragraph("The client pays the supplier {{amount}} for the services, within thirty days of each invoice.")
    doc.add_heading("3. Term", level=1)
    doc.add_paragraph(
        "The agreement starts on {{date}} and lasts one year. It renews for a year at a time unless one party gives "
        "three months of notice."
    )
    doc.add_heading("4. Signatures", level=1)
    table = doc.add_table(2, 2)
    for c, text in enumerate(("For Acme Ltd", "For {{client}}")):
        table.cell(0, c).text = text
        table.cell(1, c).text = "Name and signature:"
    return doc


def contract(edited=False):
    doc = Document()
    props = doc.core_properties
    props.title = "Supply contract"
    props.author = "Legal team"
    doc.add_heading("Supply contract", level=0)
    doc.add_heading("1. Delivery", level=1)
    doc.add_paragraph("The supplier delivers the goods within 30 days of the order, to the address of the client.")
    doc.add_heading("2. Price", level=1)
    doc.add_paragraph(
        "The price of the goods is 10,000 euros, paid by the client within 30 days of the invoice."
        if not edited
        else "The price of the goods is 12,000 euros, paid by the client within 45 days of the invoice."
    )
    doc.add_heading("3. Liability", level=1)
    doc.add_paragraph("The liability of the supplier is limited to the price of the goods ordered.")
    if edited:
        doc.add_paragraph("The supplier is not liable for delays caused by the client or by a carrier.")
    doc.add_heading("4. Term", level=1)
    doc.add_paragraph(
        "The contract lasts one year and renews by agreement of both parties."
        if not edited
        else "The contract lasts two years and renews by agreement of both parties."
    )
    return doc


def contract_under_review():
    """The first version, with the second recorded as tracked changes, and two comments."""
    original = contract()
    original.compare(contract(edited=True), "Legal team", STAMP, granularity="word")
    original.add_comment_on_text("12,000 euros", author="Sam Rivera", text="Is this price agreed with sales?", date=STAMP_LATER)
    original.add_comment_on_text("two years", author="Alex Martin", text="Finance prefers one year with a renewal.", date=STAMP_LATER)
    return original


# ---------------------------------------------------------------- PowerPoint


def add_title(slide, text):
    slide.shapes.title.text = text


def blank_slide(deck, layout_name):
    for layout in deck.slide_layouts:
        if layout.name == layout_name:
            return deck.slides.add_slide(layout)
    return deck.slides.add_slide(deck.slide_layouts[-1])


def launch_deck():
    deck = Presentation()
    deck.core_properties.title = "Product launch"
    deck.core_properties.author = "Product team"

    slide = blank_slide(deck, "Title Slide")
    slide.shapes.title.text = "Product launch"
    slide.placeholders[1].text = "Plan for the autumn release"

    slide = blank_slide(deck, "Title and Content")
    add_title(slide, "Why now")
    body = slide.placeholders[1].text_frame
    body.text = "Customers ask for it in every call"
    for line in ("The market doubled in two years", "Two competitors ship in the autumn", "Our pipeline is ready"):
        body.add_paragraph().text = line

    slide = blank_slide(deck, "Title Only")
    add_title(slide, "Revenue forecast")
    data = chart_data(["Q1", "Q2", "Q3", "Q4"], [("Current", (3.2, 3.8, 4.1, 4.6)), ("With launch", (3.2, 3.9, 4.8, 6.0))], CategoryChartData)
    slide.shapes.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, Inches(0.8), Inches(1.6), Inches(8.4), Inches(4.8), data)

    slide = blank_slide(deck, "Title Only")
    add_title(slide, "Plan")
    rows = [("Phase", "Owner", "Date"), ("Build", "Engineering", "September"), ("Beta", "Product", "October"),
            ("Launch", "Marketing", "November")]
    table = slide.shapes.add_table(len(rows), 3, Inches(0.8), Inches(1.8), Inches(8.4), Inches(2.4)).table
    for r, row in enumerate(rows):
        for c, text in enumerate(row):
            table.cell(r, c).text = text

    slide = blank_slide(deck, "Title Only")
    add_title(slide, "Timeline")
    return deck


def quarter_deck():
    deck = Presentation()
    deck.core_properties.title = "Quarter review"
    deck.core_properties.author = "Finance team"
    slide = blank_slide(deck, "Title Slide")
    slide.shapes.title.text = "Quarter review"
    slide.placeholders[1].text = "Third quarter results"

    slide = blank_slide(deck, "Title Only")
    add_title(slide, "Revenue by region")
    data = chart_data(["North", "South", "East", "West"], [("Q2", (310, 280, 265, 245)), ("Q3", (384, 301, 271, 262))], CategoryChartData)
    slide.shapes.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, Inches(0.8), Inches(1.6), Inches(8.4), Inches(4.8), data)

    slide = blank_slide(deck, "Title and Content")
    add_title(slide, "Highlights")
    body = slide.placeholders[1].text_frame
    body.text = "Revenue grew by 12 %"
    for line in ("The northern region led the growth", "Margin up two points", "New price list in Q4"):
        body.add_paragraph().text = line

    slide = blank_slide(deck, "Title and Content")
    add_title(slide, "Next steps")
    body = slide.placeholders[1].text_frame
    body.text = "Renew the three largest contracts"
    body.add_paragraph().text = "Ship the new price list"
    return deck


# ---------------------------------------------------------------- Excel


def fit(*sheets):
    """Each sheet prints on one landscape page, so a sheet is one image in the preview."""
    for sheet in sheets:
        sheet.set_page_setup(orientation="landscape", fit_to_width=1, fit_to_height=1)


def budget_book():
    book = Workbook(sheets=["Budget", "Assumptions"])
    inputs = book.sheet("Assumptions")
    inputs.set_value("A1", "Assumption")
    inputs.set_value("B1", "Value")
    for row, (name, value) in enumerate((("Growth rate", 0.08), ("Salary raise", 0.03), ("Price index", 1.02),
                                         ("Tax rate", 0.25)), start=2):
        inputs.set_value(f"A{row}", name)
        inputs.set_value(f"B{row}", value)
    inputs.set_style("A1:B1", bold=True, fill="DCE6F1", font_color="1F3864")
    inputs.set_style("B2:B5", fill="FFF2CC", number_format="0.0%")
    inputs.set_style("B4", number_format="0.00")
    inputs.set_column_width("A", 22)
    inputs.set_column_width("B", 12)

    sheet = book.sheet("Budget")
    sheet.set_value("A1", "Budget")
    sheet.set_style("A1", bold=True, font_size=14)
    header = ["Line", "Q1", "Q2", "Q3", "Q4", "Total"]
    for column, text in zip("ABCDEF", header):
        sheet.set_value(f"{column}2", text)
    sheet.set_style("A2:F2", bold=True, fill="1F3864", font_color="FFFFFF", horizontal="center")
    lines = [("Revenue", 400000), ("Salaries", 180000), ("Rent", 40000), ("Marketing", 60000), ("Other", 30000)]
    for row, (name, base) in enumerate(lines, start=3):
        sheet.set_value(f"A{row}", name)
        sheet.set_value(f"B{row}", base)
        for column, previous in zip("CDE", "BCD"):
            if name == "Revenue":
                sheet.set_formula(f"{column}{row}", f"={previous}{row}*(1+Assumptions!$B$2)")
            elif name == "Salaries":
                sheet.set_formula(f"{column}{row}", f"={previous}{row}*(1+Assumptions!$B$3)")
            else:
                sheet.set_formula(f"{column}{row}", f"={previous}{row}*Assumptions!$B$4")
        sheet.set_formula(f"F{row}", f"=SUM(B{row}:E{row})")
    sheet.set_value("A8", "Profit before tax")
    for column in "BCDEF":
        sheet.set_formula(f"{column}8", f"={column}3-SUM({column}4:{column}7)")
    sheet.set_value("A9", "Profit after tax")
    for column in "BCDEF":
        sheet.set_formula(f"{column}9", f"={column}8*(1-Assumptions!$B$5)")
    sheet.set_style("B3:F9", number_format="#,##0")
    sheet.set_style("A8:F9", bold=True, border_top="thin")
    sheet.set_style("A9:F9", fill="E2EFDA")
    sheet.set_column_width("A", 20)
    sheet.set_column_width("B:F", 13)
    sheet.add_conditional_format("B3:E3", "dataBar", color="5B9BD5")
    sheet.add_conditional_format("B9:E9", "colorScale", colors=["F8696B", "FFEB84", "63BE7B"])
    sheet.add_conditional_format("B8:F8", "cellIs", operator="lessThan", value=0, font_color="C00000", bold=True)
    sheet.freeze_panes("B3")
    fit(sheet, inputs)
    return book


def sales_book():
    book = Workbook(sheets=["Sales", "Analysis"])
    sheet = book.sheet("Sales")
    for column, text in zip("ABCD", ("Region", "Product", "Units", "Amount")):
        sheet.set_value(f"{column}1", text)
    sheet.set_style("A1:D1", bold=True, fill="1F3864", font_color="FFFFFF")
    data = [("North", "Chairs", 40, 3200), ("North", "Desks", 12, 4800), ("South", "Chairs", 25, 2000),
            ("South", "Lamps", 60, 1800), ("East", "Desks", 9, 3600), ("East", "Chairs", 31, 2480),
            ("West", "Lamps", 44, 1320), ("West", "Desks", 15, 6000), ("North", "Lamps", 70, 2100),
            ("South", "Desks", 11, 4400), ("East", "Lamps", 52, 1560), ("West", "Chairs", 22, 1760)]
    for row, values in enumerate(data, start=2):
        for column, value in zip("ABCD", values):
            sheet.set_value(f"{column}{row}", value)
    sheet.set_style("D2:D13", number_format="#,##0")
    sheet.set_column_width("A:D", 12)
    analysis = book.sheet("Analysis")
    analysis.set_value("A1", "Minimum amount")
    analysis.set_value("B1", 3000)
    analysis.set_style("A1", bold=True)
    analysis.set_style("B1", fill="FFF2CC", number_format="#,##0")
    analysis.set_value("A3", "Amount by region")
    analysis.set_value("D3", "Sales above the minimum")
    analysis.set_value("I3", "Biggest first")
    analysis.set_style("A3:I3", bold=True)
    analysis.set_column_width("A:I", 14)
    fit(sheet, analysis)
    return book


def rtl_book():
    book = Workbook(sheets=["Sheet1"])
    sheet = book.sheet("Sheet1")
    sheet.set_value("A1", "المنتج")
    sheet.set_value("B1", "الكمية")
    sheet.set_value("C1", "السعر")
    sheet.set_value("D1", "المجموع")
    sheet.set_style("A1:D1", bold=True, fill="1F3864", font_color="FFFFFF", horizontal="center")
    items = [("كراسي", 12, 85), ("مكاتب", 5, 320),
             ("مصابيح", 30, 40), ("أرفف", 8, 150)]
    for row, (name, quantity, price) in enumerate(items, start=2):
        sheet.set_value(f"A{row}", name)
        sheet.set_value(f"B{row}", quantity)
        sheet.set_value(f"C{row}", price)
        sheet.set_formula(f"D{row}", f"=B{row}*C{row}")
    sheet.set_value("A7", "الإجمالي")
    sheet.set_formula("D7", "=SUM(D2:D6)")
    sheet.set_style("A7:D7", bold=True, border_top="thin")
    sheet.set_style("C2:D7", number_format="#,##0")
    sheet.add_conditional_format("D2:D6", "dataBar", color="63BE7B")
    sheet.set_column_width("A:D", 14)
    fit(sheet)
    return book


def make_right_to_left(path):
    """Marks the first sheet as right to left, in its sheet view: the one thing the Python package does not write."""
    source = zipfile.ZipFile(path)
    items = {name: source.read(name) for name in source.namelist()}
    source.close()
    sheet = items["xl/worksheets/sheet1.xml"].decode("utf-8")
    assert "<sheetView " in sheet
    items["xl/worksheets/sheet1.xml"] = sheet.replace("<sheetView ", '<sheetView rightToLeft="1" ', 1).encode("utf-8")
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as target:
        for name, data in items.items():
            # The date of every entry is fixed: the file is the same bytes each time it is made.
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            target.writestr(info, data)


# ---------------------------------------------------------------- main

SAMPLES = {
    "docx": [
        ("report", "Quarterly report", "Three pages with a table, a bullet list and a chart, a header and a footer.", report),
        ("agreement", "Service agreement", "A template with fields in double braces to fill.", agreement),
        ("contract", "Contract under review", "Tracked changes and comments already in the file.", contract_under_review),
    ],
    "pptx": [
        ("launch", "Product launch", "Five slides with bullets, a chart and a table.", launch_deck),
        ("quarter", "Quarter review", "Four slides with a chart to update.", quarter_deck),
    ],
    "xlsx": [
        ("budget", "Budget", "Two sheets, formulas, colours and data bars.", budget_book),
        ("sales", "Sales", "Twelve sales lines to summarise with dynamic array formulas.", sales_book),
        ("rtl", "Right to left", "An Arabic sheet, mirrored.", rtl_book),
    ],
}


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    index = {}
    for fmt, samples in SAMPLES.items():
        index[fmt] = []
        for name, title, about, make in samples:
            path = out / f"{name}.{fmt}"
            make().save(path)
            if name == "rtl":
                make_right_to_left(path)
            index[fmt].append({"file": path.name, "title": title, "about": about, "bytes": path.stat().st_size})
            print(f"{path.name}: {path.stat().st_size} bytes")
    (out / "index.json").write_text(json.dumps(index, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
