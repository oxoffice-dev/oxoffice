#!/usr/bin/env bash
# k12 open-check kit: Excel for Mac (en-US) opens each workbook written by oxoffice (probes/NN-*.xlsx), calculates,
# reads the check cells of checks.tsv, saves a PDF and Excel's own .xlsx re-save, closes without saving.
# Usage: ./run.sh            (all files)      ./run.sh 01 07 14      (only the files that start with these numbers)
# Keep this folder in your home folder (Excel is sandboxed). No other workbook may be open. Excel is quit at the end.
# Only verbs that work: open workbook (read only), calculate full, value / string value, save workbook as, close, quit.
# Output: out/log.txt, out/NN.pdf, out/NN-excel.xlsx. Push out/ afterwards. Then run compare.py on the Linux box.
set -u
cd "$(dirname "$0")" || exit 1
HERE="$PWD"
mkdir -p out
LOG="$HERE/out/log.txt"
: > "$LOG"
log() { printf '%s %s\n' "$(date '+%H:%M:%S')" "$*" | tee -a "$LOG"; }

IFS= read -r -d '' OPEN <<'APPLESCRIPT' || true
on run argv
	tell application "Microsoft Excel"
		set display alerts to false
		open workbook workbook file name (item 1 of argv) update links do not update links read only true
		set wb to active workbook
		return (name of wb) & tab & ((count of worksheets of wb) as text)
	end tell
end run
APPLESCRIPT

IFS= read -r -d '' CALC <<'APPLESCRIPT' || true
on run argv
	tell application "Microsoft Excel"
		calculate full
	end tell
	return "calculated"
end run
APPLESCRIPT

IFS= read -r -d '' READ <<'APPLESCRIPT' || true
on run argv
	tell application "Microsoft Excel"
		set c to range (item 2 of argv) of worksheet (item 1 of argv) of active workbook
		set v to ""
		set s to ""
		try
			set v to (value of c) as text
		end try
		try
			set s to string value of c
		end try
		return v & tab & s
	end tell
end run
APPLESCRIPT

IFS= read -r -d '' SAVEAS <<'APPLESCRIPT' || true
on run argv
	tell application "Microsoft Excel"
		set wb to active workbook
		if (item 2 of argv) is "pdf" then
			save workbook as wb filename (item 1 of argv) file format PDF file format
		else
			save workbook as wb filename (item 1 of argv) file format Excel XML file format
		end if
	end tell
	return "saved"
end run
APPLESCRIPT

IFS= read -r -d '' CLOSE <<'APPLESCRIPT' || true
on run argv
	tell application "Microsoft Excel"
		try
			close active workbook saving no
		end try
	end tell
	return "closed"
end run
APPLESCRIPT

# the numbers to run
if [ "$#" -gt 0 ]; then prefixes=("$@"); else prefixes=(""); fi
files=()
for p in "${prefixes[@]}"; do
  for f in "$HERE"/probes/"$p"*.xlsx; do [ -f "$f" ] && files+=("$f"); done
done

for probe in "${files[@]}"; do
  base="$(basename "$probe" .xlsx)"
  num="${base%%-*}"
  log "=== $base"
  rm -f "$HERE/out/$num.pdf" "$HERE/out/$num-excel.xlsx"
  if r=$(osascript -e "$OPEN" "$probe" 2>&1); then
    name="${r%%$'\t'*}"
    log "OPEN $base name=[$name] sheets=[${r#*$'\t'}]"
    if [ "$name" != "$base.xlsx" ]; then log "NAMECHANGED $base now=[$name] (a repair?)"; fi
  else
    log "OPEN-ERROR $base: $r"
    osascript -e "$CLOSE" >/dev/null 2>&1
    continue
  fi
  if r=$(osascript -e "$CALC" 2>&1); then log "CALC $base ok"; else log "CALC-ERROR $base: $r"; fi
  awk -F'\t' -v f="$base" '$1==f' "$HERE/checks.tsv" > "$HERE/out/.checks-now"
  while IFS=$'\t' read -r cf sheet cell exp; do
    [ -n "$cf" ] || continue
    if r=$(osascript -e "$READ" "$sheet" "$cell" 2>&1); then
      log "CHECK"$'\t'"$cf"$'\t'"$sheet"$'\t'"$cell"$'\t'"${r%%$'\t'*}"$'\t'"${r#*$'\t'}"
    else
      log "CHECK-ERROR"$'\t'"$cf"$'\t'"$sheet"$'\t'"$cell"$'\t'"$r"
    fi
  done < "$HERE/out/.checks-now"
  if r=$(osascript -e "$SAVEAS" "$HERE/out/$num.pdf" pdf 2>&1); then log "PDF $base ok"; else log "PDF-ERROR $base: $r"; fi
  if r=$(osascript -e "$SAVEAS" "$HERE/out/$num-excel.xlsx" xlsx 2>&1); then log "RESAVE $base ok"; else log "RESAVE-ERROR $base: $r"; fi
  [ -f "$HERE/out/$num.pdf" ] && log "PDF $base $(wc -c < "$HERE/out/$num.pdf") bytes" || log "PDF $base missing"
  [ -f "$HERE/out/$num-excel.xlsx" ] && log "RESAVE $base $(wc -c < "$HERE/out/$num-excel.xlsx") bytes" || log "RESAVE $base missing"
  osascript -e "$CLOSE" >/dev/null 2>&1
done
rm -f "$HERE/out/.checks-now"
log "quit Excel"
osascript -e 'tell application "Microsoft Excel" to quit saving no' >> "$LOG" 2>&1 || log "quit: Excel was not running"
log "done"
