#!/usr/bin/env bash
# k1 oracle kit: drive Excel for Mac (16.x, en-US) over probes/*.xlsx, write out/<probe>.tsv.
# Usage: ./run.sh            (all probes)      ./run.sh dynamic core   (only these)
# Keep the kit in your home folder (Excel is sandboxed). Excel must not have other workbooks open.
set -u
cd "$(dirname "$0")" || exit 1
HERE="$PWD"
mkdir -p out
LOG="$HERE/out/log.txt"
: > "$LOG"
log() { printf '%s %s\n' "$(date '+%H:%M:%S')" "$*" | tee -a "$LOG"; }

# Modes: std = calculate full and dump; spill = also dump the spill block (dynamic-*); iter = core with iterative
# calculation ON (core-iter); nocalc = no calculate, edit D2, dump again; typed = open blank.xlsx, TYPE each
# formula of typed/typed.tsv with `set formula2` (Excel may refuse it: recorded), calculate, dump.
# No argument = the reworked probes (math-logic-NN, aggregates-NN, dynamic-NN, typed); or name any probe.
mode_of() {
  case "$1" in
    dynamic-*) echo spill ;; core-iter) echo iter ;; nocalcchain) echo nocalc ;; typed) echo typed ;; *) echo std ;;
  esac
}
file_of() {
  case "$1" in core-iter) echo core ;; typed) echo blank ;; *) echo "$1" ;; esac
}

IFS= read -r -d '' SCRIPT <<'APPLESCRIPT' || true
property fRef : missing value
property errList : {"#N/A", "#VALUE!", "#REF!", "#DIV/0!", "#NUM!", "#NAME?", "#NULL!", "#SPILL!", "#CALC!", "#GETTING_DATA", "#FIELD!", "#BLOCKED!", "#UNKNOWN!", "#CONNECT!", "#PYTHON!"}

on run argv
	set probePath to item 1 of argv
	set outPath to item 2 of argv
	set mode to item 3 of argv
	set typedPath to ""
	if (count of argv) > 3 then set typedPath to item 4 of argv
	set fRef to open for access (POSIX file outPath) with write permission
	set eof fRef to 0
	try
		my emit("id" & tab & "formula" & tab & "value" & tab & "displayed" & tab & "type" & tab & "spill")
		my runProbe(probePath, mode, typedPath)
	on error m number n
		log "FAILED " & probePath & ": " & m & " (" & n & ")"
		try
			my emit("#SCRIPT-ERROR" & tab & my esc(m) & tab & tab & tab & "script-error" & tab)
		end try
	end try
	try
		close access fRef
	end try
end run

on emit(theLine)
	write (theLine & linefeed) to fRef as «class utf8»
end emit

on repl(t, a, b)
	set oldDelims to AppleScript's text item delimiters
	set AppleScript's text item delimiters to a
	set parts to text items of t
	set AppleScript's text item delimiters to b
	set t to parts as text
	set AppleScript's text item delimiters to oldDelims
	return t
end repl

on esc(s)
	set t to s as text
	set t to my repl(t, tab, "\\t")
	set t to my repl(t, return, "\\n")
	set t to my repl(t, linefeed, "\\n")
	return t
end esc

on runProbe(probePath, mode, typedPath)
	tell application "Microsoft Excel"
		set display alerts to false
		-- ITER_HOOK
		open workbook workbook file name probePath read only true
		set wb to active workbook
		set ws to worksheet 1 of wb
		try
			if mode is "nocalc" then
				-- Q10: no calcChain, no fullCalcOnLoad. No "calculate": see what Excel does by itself.
				my emit("Q10-saved-after-open" & tab & tab & (saved of wb as text) & tab & tab & "info" & tab)
				my dumpAll(ws, "", false)
				set value of range "D2" of ws to 7
				my emit("Q10-saved-after-edit" & tab & tab & (saved of wb as text) & tab & tab & "info" & tab)
				my dumpAll(ws, "-after-edit-D2=7", false)
			else if mode is "typed" then
				my fillTyped(ws, typedPath)
				calculate full
				my dumpAll(ws, "", true)
			else
				calculate full
				my dumpAll(ws, "", (mode is "spill"))
			end if
		on error m number n
			log "ERROR in " & probePath & ": " & m & " (" & n & ")"
			my emit("#SCRIPT-ERROR" & tab & my esc(m) & tab & tab & tab & "script-error" & tab)
		end try
		try
			close wb saving no
		end try
	end tell
end runProbe

on splitOn(t, d)
	set oldDelims to AppleScript's text item delimiters
	set AppleScript's text item delimiters to d
	set parts to text items of t
	set AppleScript's text item delimiters to oldDelims
	return parts
end splitOn

on fillTyped(ws, typedPath)
	set txt to read (POSIX file typedPath) as «class utf8»
	repeat with ln in (paragraphs of txt)
		set l to ln as text
		if l is not "" then
			set parts to my splitOn(l, tab)
			set idv to item 1 of parts
			set r to (item 2 of parts) as integer
			set f to item 3 of parts
			set setup to ""
			if (count of parts) > 3 then set setup to item 4 of parts
			tell application "Microsoft Excel"
				set value of range ("A" & r) of ws to idv
				set value of range ("B" & r) of ws to ("'" & f)
			end tell
			if setup is not "" then
				repeat with entry in my splitOn(setup, ";;")
					set kv to my splitOn(entry as text, "=")
					set addr to item 1 of kv
					set val to (items 2 thru -1 of kv) as text
					tell application "Microsoft Excel"
						try
							if val starts with "n:" then
								set value of range addr of ws to ((text 3 thru -1 of val) as number)
							else
								set value of range addr of ws to (text 3 thru -1 of val)
							end if
						on error m
							log "setup " & addr & ": " & m
						end try
					end tell
				end repeat
			end if
			tell application "Microsoft Excel"
				try
					set formula2 of range ("C" & r) of ws to f
				on error m
					set value of range ("D" & r) of ws to ("REFUSED: " & m)
				end try
			end tell
		end if
	end repeat
end fillTyped

on rawVal(ws, addr)
	tell application "Microsoft Excel"
		try
			return value of (range addr of ws)
		on error
			try
				return string value of (range addr of ws)
			on error
				return "??"
			end try
		end try
	end tell
end rawVal

on shownVal(ws, addr)
	tell application "Microsoft Excel"
		try
			return string value of (range addr of ws)
		on error
			return missing value
		end try
	end tell
end shownVal

on typeOf(v, sv, f)
	if v is missing value then return "empty"
	set k to class of v
	if k is boolean then return "boolean"
	if k is integer or k is real then return "number"
	if k is text then
		if errList contains v then return "error"
		if v is "" and f is "" then return "empty"
		return "text"
	end if
	return "other:" & (k as text)
end typeOf

on valText(v, sv)
	if v is missing value then return ""
	set k to class of v
	if k is boolean then
		if v then return "TRUE"
		return "FALSE"
	end if
	if k is integer or k is real or k is text then return v as text
	if sv is missing value then return "?"
	return sv
end valText

on dumpAll(ws, suffix, spillMode)
	tell application "Microsoft Excel"
		try
			set lastRow to count of rows of used range of ws
		on error
			set lastRow to 3000
		end try
	end tell
	set idRows to {}
	repeat with r from 2 to lastRow
		set a to my rawVal(ws, "A" & r)
		if a is not missing value and a is not "" then set end of idRows to r
	end repeat
	set n to count of idRows
	repeat with i from 1 to n
		set r to item i of idRows
		if i < n then
			set r2 to (item (i + 1) of idRows) - 1
		else
			set r2 to lastRow
		end if
		try
			my dumpCase(ws, r, r2, suffix, spillMode)
		on error m number en
			log "case row " & r & ": " & m & " (" & en & ")"
			my emit((my rawVal(ws, "A" & r) as text) & suffix & tab & tab & tab & tab & "script-error" & tab & my esc(m))
		end try
	end repeat
end dumpAll

on dumpCase(ws, r, r2, suffix, spillMode)
	set idv to (my rawVal(ws, "A" & r)) as text
	set addr to "C" & r
	set f to ""
	tell application "Microsoft Excel"
		set c to range addr of ws
		try
			set f to formula2 of c
		on error
			try
				set f to formula of c
			on error
				set f to "?"
			end try
		end try
	end tell
	set v to my rawVal(ws, addr)
	set sv to my shownVal(ws, addr)
	set svt to sv
	if sv is missing value then set svt to "?"
	set sp to ""
	if spillMode then set sp to my spillText(ws, r, r2)
	my emit(idv & suffix & tab & my esc(f as text) & tab & my esc(my valText(v, sv)) & tab & my esc(svt) & tab & my typeOf(v, sv, (f as text)) & tab & sp)
end dumpCase

on spillText(ws, r1, r2)
	set out to ""
	set cols to {"C", "D", "E", "F", "G", "H", "I", "J", "K", "L"}
	repeat with r from r1 to r2
		repeat with ci from 1 to 10
			set cl to item ci of cols
			if not (r = r1 and ci = 1) then
				set sv to my shownVal(ws, cl & r)
				if sv is not missing value and sv is not "" then set out to out & cl & r & "=" & my esc(sv) & ";;"
			end if
		end repeat
	end repeat
	return out
end spillText
APPLESCRIPT

run_osa() {  # script-text probe-path out-path mode typed-path ; echoes osascript output
  local tmp rc
  tmp="$(mktemp -d)"
  printf '%s\n' "$1" > "$tmp/k1.applescript"
  osascript "$tmp/k1.applescript" "$2" "$3" "$4" "${5:-}" 2>&1
  rc=$?
  rm -rf "$tmp"
  return $rc
}

run_probe() {  # name
  local name="$1" mode out file typed="" s="$SCRIPT" res rc
  mode="$(mode_of "$name")"
  out="$HERE/out/$name.tsv"
  file="$HERE/probes/$(file_of "$name").xlsx"
  [ "$mode" = iter ] && s="${s//-- ITER_HOOK/set iteration to true}"
  [ "$mode" = typed ] && typed="$HERE/typed/$name.tsv"
  [ -f "$file" ] || { log "MISSING $file"; return 1; }
  log "probe $name ($mode) -> $out"
  res="$(run_osa "$s" "$file" "$out" "$mode" "$typed")"; rc=$?
  if [ $rc -ne 0 ] && printf '%s' "$res" | grep -qi 'syntax error'; then
    log "compile error, retry with formula instead of formula2"
    s="${s//formula2/formula}"
    res="$(run_osa "$s" "$file" "$out" "$mode" "$typed")"; rc=$?
  fi
  printf '%s\n' "$res" >> "$LOG"
  log "probe $name done rc=$rc lines=$(wc -l < "$out" 2>/dev/null || echo 0)"
  return $rc
}

log "start $(date) excel: $(mdls -name kMDItemVersion -raw /Applications/Microsoft\ Excel.app 2>/dev/null)"
if [ $# -gt 0 ]; then
  NAMES="$*"
else
  NAMES=""
  for f in probes/math-logic-[0-9][0-9].xlsx probes/aggregates-[0-9][0-9].xlsx probes/dynamic-[0-9][0-9].xlsx; do
    [ -e "$f" ] && NAMES="$NAMES $(basename "$f" .xlsx)"
  done
  NAMES="$NAMES typed"
fi
printf '%s\n' $NAMES > out/expected.txt
for name in $NAMES; do
  run_probe "$name" || log "continuing after failure of $name"
done
osascript -e 'tell application "Microsoft Excel" to quit saving no' >> "$LOG" 2>&1 || true
log "end"
./check.sh || true
