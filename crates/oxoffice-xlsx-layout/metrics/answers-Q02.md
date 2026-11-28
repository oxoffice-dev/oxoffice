# Q2

Excel for Mac 16.115, launched en-US, standard action E by AppleScript (open read-only, update links off, `save workbook as ... PDF file format`, close without saving). Points below are measured from the PDF's rectangles (1-pt rules), rounded to whole points.

**Probe defect to know before reading the PDFs**: the bordered cells (rows 2 and 3) do not print in the font of the file name. They use `fonts[1]` of `styles.xml`, which carries `<scheme val="minor"/>`, so Excel prints them in the theme's minor font, **Calibri**, at the Normal size. Only the A1 label (style 0, `fonts[0]`, no `scheme`) prints in the named font. The column widths follow the Normal style; the row heights and the text size of rows 2 and 3 are those of rows holding Calibri text in a workbook whose Normal font is the named one. To get the named font in the cells, the probe needs `fonts[1]` without `scheme`.

Every file: 1 page, 1191 x 842 pt. Each named font is embedded under its own name (no substitution, Cambria, Aptos and Aptos Narrow included). Text size in the PDF: the nominal size (8, 9, 10, 11, 12, 14) for both the label and the cells.

Widths and heights in points:

| PDF (`Q02-q02-font-<x>.pdf`) | Normal font | A | B | C | D | E | F..H | rows 2 and 3 | font of the A1 label |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| calibri-9 | Calibri 9 | 9 | 29 | 54 | 104 | 204 | 45 | 12 | Calibri |
| calibri-10 | Calibri 10 | 9 | 29 | 54 | 104 | 204 | 45 | 14 | Calibri |
| calibri-11 | Calibri 11 | 10 | 34 | 64 | 124 | 244 | 53 | 14 | Calibri |
| calibri-12 | Calibri 12 | 10 | 34 | 64 | 124 | 244 | 53 | 15 | Calibri |
| calibri-14 | Calibri 14 | 12 | 40 | 75 | 145 | 285 | 61 | 18 | Calibri |
| arial-8 | Arial 8 | 7 | 23 | 43 | 83 | 163 | 35 | 11 | ArialMT |
| arial-10 | Arial 10 | 10 | 34 | 64 | 124 | 244 | 53 | 14 | ArialMT |
| arial-11 | Arial 11 | 10 | 34 | 64 | 124 | 244 | 53 | 15 | ArialMT |
| arial-12 | Arial 12 | 12 | 40 | 75 | 145 | 285 | 61 | 15 | ArialMT |
| cambria-11 | Cambria 11 | 10 | 34 | 64 | 124 | 244 | 53 | 15 | Cambria |
| times-new-roman-12 | Times New Roman 12 | 10 | 34 | 64 | 124 | 244 | 53 | 15 | TimesNewRomanPSMT |
| courier-new-10 | Courier New 10 | 10 | 34 | 64 | 124 | 244 | 53 | 13 | CourierNewPSMT |
| aptos-narrow-11 | Aptos Narrow 11 | 10 | 34 | 64 | 124 | 244 | 53 | 14 | Aptos-Narrow |
| aptos-11 | Aptos 11 | 10 | 34 | 64 | 124 | 244 | 53 | 14 | Aptos |

No formulas in the probe: nothing was recalculated, no cached value to compare.
