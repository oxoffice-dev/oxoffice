#!/usr/bin/env bash
# Excel for Mac (en-US): open each workbook read-only and save it as PDF. Nothing is edited.
# Usage: ./run.sh file.xlsx [more files or folders ...]   (a folder means every .xlsx in it)
#        ./run.sh metrics/probes                           (probes from metrics/make.py)
# Keep the kit in your home folder (Excel is sandboxed). No workbook may be open. Excel is quit at the end.
# Output: out/<name>.pdf and out/log.txt.
set -u
cd "$(dirname "$0")" || exit 1
HERE="$PWD"
mkdir -p out
LOG="$HERE/out/log.txt"
: > "$LOG"
log() { printf '%s %s\n' "$(date '+%H:%M:%S')" "$*" | tee -a "$LOG"; }

IFS= read -r -d '' SCRIPT <<'APPLESCRIPT' || true
on run argv
	set probePath to item 1 of argv
	set pdfPath to item 2 of argv
	tell application "Microsoft Excel"
		set display alerts to false
		open workbook workbook file name probePath update links do not update links read only true
		save workbook as active workbook filename pdfPath file format PDF file format
		close active workbook saving no
	end tell
	return "ok"
end run
APPLESCRIPT

files=()
for arg in "$@"; do
  if [ -d "$arg" ]; then
    for f in "$arg"/*.xlsx; do [ -e "$f" ] && files+=("$f"); done
  else
    files+=("$arg")
  fi
done
[ "${#files[@]}" -gt 0 ] || { echo "usage: ./run.sh file.xlsx|folder ..." >&2; exit 1; }
for path in "${files[@]}"; do
  case "$path" in /*) abs="$path" ;; *) abs="$PWD/$path" ;; esac
  name="$(basename "$path" .xlsx)"
  pdf="$HERE/out/$name.pdf"
  rm -f "$pdf"
  log "open and export $name"
  if result=$(osascript -e "$SCRIPT" "$abs" "$pdf" 2>&1); then log "$name: $result"; else log "$name: ERROR $result"; fi
  if [ -f "$pdf" ]; then log "$name: wrote $(wc -c < "$pdf") bytes"; else log "$name: no pdf"; fi
done
log "quit Excel"
osascript -e 'tell application "Microsoft Excel" to quit saving no' >> "$LOG" 2>&1 || log "quit: Excel was not running"
log "done"
