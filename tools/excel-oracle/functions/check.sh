#!/usr/bin/env bash
# Validate out/: one non-empty tsv per probe listed in out/expected.txt (written by run.sh), no script errors.
cd "$(dirname "$0")" || exit 1
bad=0
if [ -s out/expected.txt ]; then names="$(cat out/expected.txt)"; else names="$(ls probes | sed -n 's/\.xlsx$//p' | grep -v '^blank$')"; fi
for m in $names; do
  t="out/$m.tsv"
  if [ ! -s "$t" ]; then echo "MISSING or empty: $t"; bad=1; continue; fi
  lines=$(wc -l < "$t")
  errs=$(grep -c 'script-error' "$t")
  echo "$t: $lines lines, $errs script errors"
  { [ "$lines" -lt 3 ] || [ "$errs" -gt 0 ]; } && bad=1
done
[ -s out/log.txt ] || { echo "MISSING out/log.txt"; bad=1; }
[ "$bad" = 0 ] && echo "OK" || echo "INCOMPLETE (a chunk with script errors is still worth pushing)"
exit "$bad"
