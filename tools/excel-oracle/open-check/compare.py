#!/usr/bin/env python3
"""k12 compare (runs on Linux): ours (probes/NN-*.xlsx) against Excel's re-save (out/NN-excel.xlsx) and out/log.txt.

Usage: python3 compare.py [out_dir]      (default: ./out). Standard library only.
Reports per file: (1) package parts and key XML element counts that ours has and Excel's re-save lacks (or has fewer
of), (2) check cells of checks.tsv whose value in Excel's re-save (its cached value after calculate full) differs from
the expected one, (3) errors in the log and a workbook name different from the file name (a repair).
"""
import glob
import os
import re
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "out")
NS_R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"

ELEMENTS = [
    "tableParts", "tablePart", "conditionalFormatting", "cfRule", "dataValidations", "dataValidation", "definedName",
    "mergeCell", "autoFilter", "filterColumn", "sortState", "sortCondition", "legacyDrawing", "pane", "comment",
    "threadedComment", "person", "sheetFormatPr", "cols", "col", "dataBar", "colorScale", "iconSet",
]
ATTRS = [  # (label, regex counting the occurrences)
    ("col hidden=1", r"<col\b[^>]*\bhidden=\"(?:1|true)\""),
    ("col outlineLevel", r"<col\b[^>]*\boutlineLevel=\"[1-9]"),
    ("col collapsed", r"<col\b[^>]*\bcollapsed=\"(?:1|true)\""),
    ("col customWidth", r"<col\b[^>]*\bcustomWidth=\"(?:1|true)\""),
    ("row hidden=1", r"<row\b[^>]*\bhidden=\"(?:1|true)\""),
    ("row outlineLevel", r"<row\b[^>]*\boutlineLevel=\"[1-9]"),
    ("row collapsed", r"<row\b[^>]*\bcollapsed=\"(?:1|true)\""),
    ("row customHeight", r"<row\b[^>]*\bcustomHeight=\"(?:1|true)\""),
    ("pane frozen", r"<pane\b[^>]*\bstate=\"frozen"),
    ("array formula", r"<f\b[^>]*\bt=\"array\""),
    ("sheet hidden", r"<sheet\b[^>]*\bstate=\"(?:hidden|veryHidden)\""),
    ("sheetPr outlinePr", r"<outlinePr\b"),
]


def norm(part):
    return re.sub(r"\d+", "N", part)


def read(zf, name):
    try:
        return zf.read(name).decode("utf-8", "replace")
    except KeyError:
        return ""


def profile(path):
    """parts (normalised, with counts) and element/attribute counts over the sheets, workbook, tables, comments."""
    zf = zipfile.ZipFile(path)
    parts = {}
    for n in zf.namelist():
        if n.endswith("/"):
            continue
        parts[norm(n)] = parts.get(norm(n), 0) + 1
    xml = ""
    for n in zf.namelist():
        if re.match(r"xl/(worksheets/sheet|tables/table|comments|threadedComments/|persons/|workbook\.xml)", n):
            xml += read(zf, n)
    counts = {}
    for e in ELEMENTS:
        counts[e] = len(re.findall(r"<(?:\w+:)?%s[\s/>]" % e, xml))
    for label, rx in ATTRS:
        counts[label] = len(re.findall(rx, xml))
    return parts, counts


def sheet_files(zf):
    wb = read(zf, "xl/workbook.xml")
    rels = read(zf, "xl/_rels/workbook.xml.rels")
    rid_target = {}
    for m in re.finditer(r"<Relationship\b([^>]*)/?>", rels):
        a = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
        if "Id" in a:
            rid_target[a["Id"]] = a.get("Target", "")
    out = {}
    for m in re.finditer(r"<sheet\b([^>]*)/?>", wb):
        a = dict(re.findall(r'([\w:]+)="([^"]*)"', m.group(1)))
        t = rid_target.get(a.get("r:id", ""), "")
        t = t.lstrip("/")
        out[unescape(a.get("name", ""))] = t if t.startswith("xl/") else "xl/" + t
    return out


def unescape(s):
    return s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", '"').replace("&apos;", "'").replace("&amp;", "&")


def shared_strings(zf):
    x = read(zf, "xl/sharedStrings.xml")
    out = []
    for si in re.findall(r"<si\b.*?</si>", x, re.S):
        out.append(unescape("".join(re.findall(r"<t\b[^>]*>(.*?)</t>", si, re.S))))
    return out


def cell_value(zf, sheet, ref, cache):
    if "sf" not in cache:
        cache["sf"] = sheet_files(zf)
        cache["ss"] = shared_strings(zf)
    path = cache["sf"].get(sheet)
    if not path:
        return None, "sheet missing"
    x = cache.setdefault(path, read(zf, path))
    m = re.search(r'<c\b([^>]*\br="%s"[^>]*?)(?:/>|>(.*?)</c>)' % re.escape(ref), x, re.S)
    if not m:
        return "", "cell absent"
    attrs = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
    body = m.group(2) or ""
    v = re.search(r"<v>(.*?)</v>", body, re.S)
    t = attrs.get("t", "n")
    if t == "inlineStr":
        return unescape("".join(re.findall(r"<t\b[^>]*>(.*?)</t>", body, re.S))), ""
    if v is None:
        return "", ""
    raw = unescape(v.group(1))
    if t == "s":
        return cache["ss"][int(raw)], ""
    if t == "b":
        return "TRUE" if raw == "1" else "FALSE", ""
    return raw, ""  # n, str, e


def same(expected, got):
    if expected == got:
        return True
    try:
        e, g = float(expected), float(got)
        return abs(e - g) <= 1e-6 * max(1.0, abs(e))
    except ValueError:
        return False


def main():
    probes = sorted(glob.glob(os.path.join(HERE, "probes", "*.xlsx")))
    checks = {}
    with open(os.path.join(HERE, "checks.tsv")) as fh:
        for line in fh:
            p = line.rstrip("\n").split("\t")
            if len(p) >= 3:
                checks.setdefault(p[0], []).append((p[1], p[2], p[3] if len(p) > 3 else ""))
    log = ""
    try:
        with open(os.path.join(OUT, "log.txt"), errors="replace") as fh:
            log = fh.read()
    except OSError:
        print("no", os.path.join(OUT, "log.txt"))
    total = 0
    for probe in probes:
        base = os.path.basename(probe)[:-5]
        num = base.split("-")[0]
        print("== " + base)
        excel = os.path.join(OUT, num + "-excel.xlsx")
        if not os.path.exists(excel):
            print("  NO EXCEL RE-SAVE (open or save failed)")
            total += 1
        else:
            ours_parts, ours_c = profile(probe)
            xl_parts, xl_c = profile(excel)
            for p in sorted(ours_parts):
                if p not in xl_parts:
                    print("  part missing in Excel: " + p)
                    total += 1
            for k in ours_c:
                if ours_c[k] > xl_c.get(k, 0):
                    print("  element %-22s ours %3d  Excel %3d" % (k, ours_c[k], xl_c.get(k, 0)))
                    total += 1
            zf = zipfile.ZipFile(excel)
            cache = {}
            for sheet, ref, exp in checks.get(base, []):
                got, why = cell_value(zf, sheet, ref, cache)
                if got is None or not same(exp, got):
                    print("  CHECK MISMATCH %s!%s expected [%s] Excel [%s] %s" % (sheet, ref, exp, got, why))
                    total += 1
        # the log: errors and names that differ
        for line in log.splitlines():
            if base not in line and (num + "-") not in line:
                continue
            low = line.lower()
            if "error" in low or "namechanged" in low or "repair" in low or "missing" in low:
                print("  LOG " + line.strip())
                total += 1
            m = re.search(r"(?:opened as|name=)\[?([^\]\t]+?\.xlsx)", line)
            if m and m.group(1) != base + ".xlsx" and "NAMECHANGED" not in line:
                print("  LOG opened as a different name: " + line.strip())
                total += 1
    print("\n%d difference(s) over %d file(s)" % (total, len(probes)))


if __name__ == "__main__":
    main()
