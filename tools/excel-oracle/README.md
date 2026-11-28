# Excel for Mac oracle kits

Kits that drive Excel for Mac with `osascript` to answer questions the Linux box cannot. Only the kits that worked are kept.

| Kit | Answers |
| --- | --- |
| `export/` | What Excel renders: opens workbooks read-only and saves each as PDF (render references). `export/metrics/make.py` generates font-metric probes (row heights, digit widths). |
| `functions/` | What Excel computes: opens formula probes, calculates, reads formula2 / value / string value of each cell. `check.sh` lists the probes that gave no answer. |
| `open-check/` | Whether Excel opens what oxoffice writes: opens each workbook, reads the cells of `checks.tsv`, saves a PDF and Excel's own .xlsx re-save. `compare.py` diffs parts on Linux. |

## Run on a Mac

1. Excel en-US, no workbook open. Copy the kit folder to your home folder (Excel is sandboxed).
2. Generate probes where needed: `python3 make.py` (`export/metrics/make.py`, `functions/make.py`, `open-check/make.py`). Probes are generated, never committed.
3. `./run.sh` in the kit. Arguments: `export/` takes workbook files or folders (`./run.sh metrics/probes`); `functions/` takes probe names (none = all); `open-check/` takes file number prefixes (none = all).
4. Push nothing. Copy `out/` back to the Linux box.

## Lesson

Excel for Mac AppleScript reliably does four things: open, calculate, read cells (formula2 / value / string value), save as PDF or .xlsx. Actions (merge, group, add table / validation / conditional format, define names) fail with -1728, -10006 or -2741. Build the state to test into the probe file, do not ask Excel to perform it.
