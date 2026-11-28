# Excel PDF exports of the xlsx corpus

A render oracle for #725: each of the 22 workbooks of `tests/corpus/files/{excel,google,libreoffice,authored}` at commit `4b8fd0f`, exported by Excel itself. `<producer>/<name>.pdf` is the export of `tests/corpus/files/<producer>/<name>.xlsx`.

## Environment

- Microsoft Excel for Mac 16.115, build 16.115.26110837
- macOS 27.2.1 (26B131); PDF producer "Quartz PDFContext" (local rendering)
- Exported 2026-11-28
- Excel was launched in en-US for this run (`-AppleLanguages '(en-US)' -AppleLocale en_US`); the system locale is fr_FR and the 24-hour clock follows the system.

## Export path and options

AppleScript, on copies inside Excel's sandbox container:

- `open workbook workbook file name <path> update links do not update links read only true`
- `save workbook as active workbook filename <pdf> file format PDF file format`
- `close active workbook saving no`, then Excel quit without saving

The whole workbook is exported (checked on `authored/multi`: every visible sheet is there, the hidden sheet is not). Default quality, each file's own page setup, no fit option added. No file was split into several PDFs.

No file failed and no call blocked on a dialog. The screen was not watched, so a font warning that does not block would not have been seen.

## Pages

| file | pages | page sizes in points (width x height) |
|---|---|---|
| authored/budget.pdf | 4 | p1: 842x595, p2-4: 595x842 |
| authored/dates1904.pdf | 1 | p1: 612x792 |
| authored/multi.pdf | 7 | p1-7: 612x792 |
| authored/review.pdf | 2 | p1-2: 612x792 |
| authored/stream.pdf | 2 | p1-2: 612x792 |
| excel/budget.pdf | 4 | p1: 842x595, p2-4: 595x842 |
| excel/dates1904.pdf | 1 | p1: 612x792 |
| excel/multi.pdf | 7 | p1-7: 612x792 |
| excel/review.pdf | 2 | p1-2: 612x792 |
| excel/stream.pdf | 2 | p1-2: 612x792 |
| excel/strict.pdf | 2 | p1-2: 612x792 |
| excel/threads.pdf | 2 | p1-2: 612x792 |
| google/budget.pdf | 3 | p1-3: 842x595 |
| google/dates1904.pdf | 1 | p1: 792x612 |
| google/multi.pdf | 5 | p1-5: 792x612 |
| google/review.pdf | 2 | p1-2: 792x612 |
| google/threads.pdf | 2 | p1-2: 792x612 |
| libreoffice/budget.pdf | 4 | p1: 842x595, p2-4: 595x842 |
| libreoffice/dates1904.pdf | 1 | p1: 612x792 |
| libreoffice/multi.pdf | 7 | p1-7: 612x792 |
| libreoffice/review.pdf | 2 | p1-2: 612x792 |
| libreoffice/stream.pdf | 2 | p1-2: 612x792 |

## Read before comparing

- **One paper size per budget PDF.** All pages of the four `budget` exports are A4, the size the first sheet declares, with each sheet's own orientation. `libreoffice/budget` declares Letter (`paperSize="1"`) on its Ledger and Formats sheets and they still came out A4. That the first sheet decides is an inference, not tested.
- **Excel recalculated on open**, so a page does not always show the cached value. `libreoffice/multi` Values!B5 and B7 cache `#NAME?` and `#VALUE!` and print `#REF!` and `#NUM!`; `google/multi` Values!B8 caches `#ERROR!` and prints `#NULL!`.
- **The `stream` exports are volatile**: `TODAY()` is 2026-11-28 and `RAND()` has a new value at each export.
- `google/multi` and `libreoffice/multi` print `########` in five Revenue cells of Q1 Forecast.
- `google/multi` prints `#NAME?` under "Units, largest first": the file stores `_xlws.SORT` without the `_xlfn.` prefix.
- `google/budget` prints "Page 1 of" with no total: its footer has no `&N`.
- The long text cell of the `multi` files has 10 paragraphs; the print stops during or just after paragraph 7 (probably the maximum row height).
- Hidden or filtered content does not print (the hidden Rates sheet of `multi`; hidden column K and filtered rows of `budget`).

## Fonts embedded

No substitution warning was seen. Names without their subset prefix:

| exports | fonts |
|---|---|
| dates1904, review, stream, strict, threads | Calibri, Calibri-Bold |
| budget | Calibri, Calibri-Bold, Calibri-Italic, Cambria-Bold |
| multi (authored, excel, google) | Calibri, Calibri-Bold, Calibri-Italic, MS-Gothic, MalgunGothic, AppleColorEmoji |
| libreoffice/multi | Calibri, Calibri-Bold, Calibri-Italic, MS-Mincho, MalgunGothic, TimesNewRomanPSMT, AppleColorEmoji |

`libreoffice/multi` names Noto Sans CJK SC and Noto Sans Devanagari in its styles; neither is embedded.
