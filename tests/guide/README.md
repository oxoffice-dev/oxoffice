# Fixtures of the guide's examples

The input files of the code in `oxoffice <fmt> guide examples` and `recipes`,
run by `crates/oxoffice-py/tests/test_guide_examples.py` (see
[docs/TESTING.md](../../docs/TESTING.md#the-guides-examples)). Every block
starts in a folder that holds a copy of these six files.

| File | What it is |
| --- | --- |
| `report.docx` | A synthetic survey report of 13 pages (invented text, drawn pictures) with the traits of a file exported by Google Docs and edited in Word. Made by `make_fixture_docx.py`. |
| `deck.pptx` | A synthetic seven-slide board deck, 4:3, custom theme. `make_fixture_pptx.py`. |
| `budget.xlsx` | A synthetic project budget as Excel saves it: formulas with fresh cached values, dates, a text code with a leading zero, notes, a sheet whose name holds a space. `make_fixture_xlsx.py`. |
| `ledger.xlsx` | The same lines on one sheet, `Ledger`, with a list validation, a conditional format, a running balance and row heights. `make_fixture_xlsx.py --ledger`. |
| `Aileron-Regular.ttf` | The font Pillow bundles (Aileron, CC0-1.0, public domain), for the font examples. |
| `photo.png` | A drawn 400 x 300 picture, for the picture examples. |

The files are committed and every script is deterministic: run twice, the
output is byte-identical. To remake them (needs Pillow, python-docx,
python-pptx and XlsxWriter):

```bash
python tests/guide/make_fixtures.py tests/guide
```

A new example that needs another input extends the scripts, then the files
are remade and committed with it. The scripts come from the oxoffice-skills
repository (MIT, same author), where they first fed the tests of the skills.
