# Q3

Excel for Mac 16.115, launched en-US, standard action E by AppleScript (open read-only, update links off, `save workbook as ... PDF file format`, close without saving). Points below are measured from the PDF's rectangles (1-pt rules), rounded to whole points.

PDF `Q03-q03-rows.pdf`: 9 pages, 1191 x 842 pt: pages 1-2 sheet "rows", page 3 sheet "zeroheight", pages 4-9 sheet "fonts". Fonts: Calibri, ArialMT, Cambria, TimesNewRomanPSMT, CourierNewPSMT, Aptos-Narrow. No substitution.

## Sheet "rows" (probe has `defaultRowHeight="15"`)

| row | in the file | height printed (pt) |
| --- | --- | --- |
| 1 | no `ht` | 14 |
| 2 | font 20, no `ht` | 24 |
| 3 | `ht=30`, no `customHeight` | 14 (`ht` not used) |
| 4 | `ht=30` custom | 28 |
| 5 | `ht=5.25`, no `customHeight` | 14 (`ht` not used) |
| 6 | wrapped text, no `ht` (6 lines at this width) | 89 |
| 7 | same, `ht=18`, no `customHeight` | 89 (`ht` not used) |
| 8 | hidden | not printed |
| 9 | font 60, no `ht` | 71 |
| 10 | wrapped 400 words | 382 |
| 11 | 3 explicit line feeds, wrap | 44 |
| 12 | 3 explicit line feeds, no wrap | 14 |
| 13 | `ht=300` custom | 280 |
| 14 | `ht=409.5` custom | 382 |

Custom heights print at about 14/15 of `ht` (30 -> 28, 300 -> 280, 409.5 -> 382).

The 400-word cell (row 10): the text in the PDF starts at `w0`, its first line a few points above the row's top, and ends with the line `w58 w59` at the row's bottom; no later word is emitted.

## Sheet "zeroheight"

Prints rows 1, 2, 3 and 11, one directly after the other (14 pt each); rows 4-10 are not printed.

## Sheet "fonts" (row height in points, no `ht`)

Read the 14s as a floor, not as a measure of the font: 14 pt is the default row height of this workbook's Normal font (Calibri 11), which also formats the label in column A of every row, so no row can print lower. A smaller font's own height does not show.

| size | Calibri | Arial | Cambria | Times New Roman | Courier New | Aptos Narrow |
| --- | --- | --- | --- | --- | --- | --- |
| 6 | 14 | 14 | 14 | 14 | 14 | 14 |
| 7 | 14 | 14 | 14 | 14 | 14 | 14 |
| 8 | 14 | 14 | 14 | 14 | 14 | 14 |
| 9 | 14 | 14 | 14 | 14 | 14 | 14 |
| 10 | 14 | 14 | 14 | 14 | 14 | 14 |
| 11 | 14 | 14 | 14 | 14 | 14 | 14 |
| 12 | 15 | 15 | 15 | 15 | 15 | 15 |
| 13 | 15 | 15 | 15 | 15 | 16 | 16 |
| 14 | 17 | 16 | 16 | 16 | 17 | 17 |
| 15 | 18 | 17 | 17 | 17 | 19 | 18 |
| 16 | 19 | 18 | 19 | 18 | 20 | 20 |
| 17 | 21 | 20 | 20 | 20 | 21 | 21 |
| 18 | 22 | 21 | 21 | 21 | 22 | 22 |
| 19 | 23 | 22 | 22 | 22 | 24 | 23 |
| 20 | 24 | 23 | 23 | 23 | 25 | 25 |
| 21 | 26 | 24 | 25 | 25 | 26 | 26 |
| 22 | 27 | 26 | 26 | 26 | 28 | 27 |
| 23 | 28 | 27 | 27 | 27 | 29 | 28 |
| 24 | 29 | 28 | 28 | 28 | 29 | 29 |
| 25 | 30 | 29 | 29 | 29 | 31 | 30 |
| 26 | 31 | 30 | 30 | 30 | 32 | 31 |
| 27 | 32 | 31 | 31 | 31 | 33 | 33 |
| 28 | 34 | 32 | 32 | 32 | 34 | 34 |
| 29 | 35 | 33 | 33 | 33 | 36 | 35 |
| 30 | 36 | 34 | 35 | 34 | 37 | 36 |
| 36 | 43 | 42 | 42 | 42 | 44 | 43 |
| 48 | 57 | 55 | 56 | 55 | 58 | 58 |
| 72 | 85 | 82 | 83 | 83 | 88 | 86 |

No formulas in the probe: nothing was recalculated, no cached value to compare.
