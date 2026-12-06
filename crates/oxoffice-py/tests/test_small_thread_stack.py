"""The heavy calls of the three formats fit in a thread stack of 1 MiB (CPython on Windows gives about 2 MB).

A stack overflow kills the whole process, so each format runs in a subprocess, on a thread given 1 MiB, and the test
asserts the exit code is 0. A build without optimisation (the `scaling` profile) gives every by-value temporary of
the facade type its own stack slot: with the document at 34 KB, `replace_all` on the guide's `report.docx` needed
about 2.1 MiB and overflowed on Windows, and this test's docx case overflowed 1 MiB. At 5.7 KB the docx case needs
about 570 KiB on macOS arm64, room for the larger frames of another platform. The documents are built here with
oxoffice itself."""
import subprocess
import sys
import textwrap

import pytest

STACK = 1024 * 1024

# Each script builds its file on the main thread (the build is not what is measured), then runs the calls on a thread.
SCRIPTS = {
    "docx": """
        import oxoffice.docx as ox
        doc = ox.Document()
        doc.add_paragraph("Quarterly report", style="Heading 1")
        doc.add_paragraph("Issue B, for review")
        for i in range(30):
            doc.add_paragraph(f"Paragraph {i} of the report, with some text to fill the line.")
        doc.save(PATH)

        def work():
            doc = ox.Document.open(PATH)
            assert doc.replace_all([("Issue B, for review", "Issue C, for approval", 1)]) == (1,)
            doc.save(PATH.replace("stack.", "saved."))
    """,
    "pptx": """
        import oxoffice.pptx as ox
        from oxoffice.pptx import Inches
        prs = ox.Presentation()
        for i in range(3):
            slide = prs.slides.add_slide(prs.slide_layouts[6])
            slide.shapes.add_textbox(0, 0, Inches(2), Inches(1)).text_frame.text = "Issue B, for review"
            slide.shapes.add_table(2, 2, 0, Inches(2), Inches(3), Inches(1)).table.cell(1, 1).text = "cell"
        prs.save(PATH)

        def work():
            prs = ox.Presentation.open(PATH)
            assert prs.replace_all([("Issue B, for review", "Issue C, for approval", 3)]) == (3,)
            prs.save(PATH.replace("stack.", "saved."))
    """,
    "xlsx": """
        import oxoffice.xlsx as ox
        book = ox.Workbook(sheets=["Data"])
        sheet = book.sheet("Data")
        for row in range(1, 21):
            sheet.set_value(f"A{row}", row)
            sheet.set_value(f"B{row}", f"Issue B {row}")
        sheet.set_formula("C1", "SUM(A1:A20)")
        book.save(PATH)

        def work():
            book = ox.Workbook.open(PATH)
            book.recalculate(everything=True)
            book.save(PATH.replace("stack.", "saved."))
    """,
}

RUNNER = """
import sys, threading
PATH = sys.argv[1]
{script}
threading.stack_size({stack})
errors = []
def guarded():
    try:
        work()
    except BaseException as error:
        errors.append(error)
thread = threading.Thread(target=guarded)
thread.start()
thread.join()
if errors:
    raise errors[0]
print("finished")
"""


@pytest.mark.parametrize("kind", sorted(SCRIPTS))
def test_open_edit_and_save_fit_in_a_small_thread_stack(kind, tmp_path):
    path = tmp_path / f"stack.{kind}"
    source = RUNNER.format(script=textwrap.dedent(SCRIPTS[kind]), stack=STACK)
    run = subprocess.run([sys.executable, "-c", source, str(path)], capture_output=True, text=True)
    assert run.returncode == 0, f"{kind}: exit {run.returncode}\n{run.stdout}\n{run.stderr[-2000:]}"
    assert run.stdout.strip() == "finished"
