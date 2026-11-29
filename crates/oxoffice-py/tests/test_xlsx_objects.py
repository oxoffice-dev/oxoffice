"""The oxoffice.xlsx binding layer of names, tables, validations and conditional formats: the keywords, the
snapshots and each refusal's error class. The rules are tested in Rust."""

import datetime
import io
import zipfile

import pytest

import oxoffice.xlsx as oxlsx


def workbook():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.rename("Data")
    ws.write("A1", [["Name", "Qty"], ["a", 3], ["b", -1]])
    return wb, ws


def test_names_tables_validations_and_formats_are_written_and_read_back():
    wb, ws = workbook()
    wb.define_name("Rate", "Data!$B$2", hidden=True, comment="a rate")
    wb.define_name("Local", "0.2", scope="Data")
    ws.add_table("Sales", "A1:B3", totals_row=True)
    ws.rename_table_column("Sales", "Qty", "Quantity")
    ws.set_validation("D2:D9", "whole", between=(0, 500), error_title="Range")
    ws.set_validation("E2:E9", "date", between=(datetime.date(2026, 1, 1), "=TODAY()"))
    ws.add_conditional_format(
        "B2:B3", "cellIs", operator="lessThan", value=0, bold=True, fill="FFC7CE", border_bottom="thin", border_bottom_color="C00000"
    )

    again = oxlsx.Workbook.from_bytes(wb.to_bytes())
    sheet = again.sheet("Data")
    assert [(n.name, n.scope, n.hidden) for n in again.names] == [("Local", "Data", False), ("Rate", None, True)]
    table = sheet.tables[0]
    assert (table.name, table.range, table.totals_row) == ("Sales", "A1:B4", True)
    assert [c.name for c in table.columns] == ["Name", "Quantity"]
    assert sheet.cell("B1").value == "Quantity"
    rules = {v.range: v for v in sheet.validations}
    assert (rules["D2:D9"].type, rules["D2:D9"].value, rules["D2:D9"].value2) == ("whole", "0", "500")
    assert rules["E2:E9"].value == "46023" and rules["E2:E9"].value2 == "=TODAY()"
    styles = zipfile.ZipFile(io.BytesIO(wb.to_bytes())).read("xl/styles.xml").decode()
    assert '<border><bottom style="thin"><color rgb="FFC00000"/></bottom></border>' in styles
    cf = sheet.conditional_formats[0]
    assert (cf.range, cf.rule, cf.operator, cf.value, cf.priority) == ("B2:B3", "cellIs", "lessThan", "0", 1)
    assert cf.style == {"bold": True, "fill": "FFC7CE"}


def test_each_refusal_raises_its_error_class():
    wb, ws = workbook()
    with pytest.raises(ValueError, match="cell reference"):
        wb.define_name("A1", "Data!$B$2")
    with pytest.raises(KeyError):
        wb.define_name("Ok", "0", scope="Missing")
    ws.set_value("B1", "name")
    with pytest.raises(oxlsx.XlsxError, match="repeats the column name"):
        ws.add_table("Sales", "A1:B3")
    ws.set_value("B1", "Qty")
    ws.add_table("Sales", "A1:B3")
    ws.set_validation("D2:D9", "whole", between=(0, 5))
    with pytest.raises(oxlsx.XlsxError, match="shares cells"):
        ws.set_validation("D5", "whole", between=(0, 5))
    with pytest.raises(ValueError, match="rule is"):
        ws.add_conditional_format("B2:B3", "nothing")


def test_a_totals_function_an_icon_set_and_a_header_rename_reach_python():
    wb, ws = workbook()
    ws.add_table("Sales", "A1:B3", totals_row=True)
    ws.set_table_total("Sales", "Qty", "average")
    ws.write("B1", [["Quantity"]])
    ws.add_conditional_format("B2:B3", "iconSet", icons="3Arrows", thresholds=[40, 70], reverse=True)
    wb.recalculate(everything=True)
    assert ws.tables[0].columns[1].name == "Quantity"
    assert ws.tables[0].columns[1].total == "average"
    assert ws.cell("B4").formula == "SUBTOTAL(101,Sales[Quantity])"
    assert ws.cell("B4").value == 1.0
    icon = ws.conditional_formats[0]
    assert (icon.rule, icon.icons, icon.thresholds, icon.reverse) == ("iconSet", "3Arrows", ["40", "70"], True)
    with pytest.raises(ValueError):
        ws.set_table_total("Sales", "Quantity", "median")
