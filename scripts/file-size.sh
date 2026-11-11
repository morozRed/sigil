#!/usr/bin/env bash
# Adapted from Rune's scripts/file-size.sh (https://github.com/anomalyco/rune). Copyright (c) 2026 Anomaly. MIT License.
# https://github.com/anomalyco/rune/blob/dev/LICENSE
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

SOFT=800 HARD=1500 TESTCAP=1000

measure() {
  git ls-files -z --cached --others --exclude-standard 'crates/*.rs' | xargs -0 awk '
    function reset() { prod = 0; test = 0; st = 0; depth = 0; maxtest = 0; cur = 0 }
    function braces(s,   t, o, c) {
      gsub(/\\./, "", s); gsub(/"[^"]*"/, "", s); gsub(/\047.\047/, "", s)
      sub(/\/\/.*/, "", s)
      t = s; o = gsub(/\{/, "", t); t = s; c = gsub(/\}/, "", t)
      return o - c
    }
    function flush() {
      if (name != "") {
        if (cur > maxtest) maxtest = cur
        printf "%s %d %d %d\n", name, prod, test, maxtest
      }
    }
    FNR == 1 { flush(); reset(); name = FILENAME
      testfile = (FILENAME ~ /(^|\/)tests?\.rs$/ || FILENAME ~ /_tests\.rs$/ || FILENAME ~ /(^|\/)tests\//) }
    {
      if (testfile) { test++; cur++; next }
      if (st == 0) {
        if ($0 ~ /^[ \t]*#\[cfg\(test\)\]/) { st = 1; cur = 1; test++; next }
        prod++; next
      }
      test++; cur++
      if (st == 1) {
        if ($0 ~ /^[ \t]*#\[/) next
        d = braces($0)
        if (d > 0 || $0 ~ /\{/) { depth = d; st = (depth > 0) ? 2 : 0 }
        else if ($0 ~ /;[ \t]*$/) st = 0
        if (st == 0) { if (cur > maxtest) maxtest = cur; cur = 0 }
        next
      }
      depth += braces($0)
      if (depth <= 0) { st = 0; if (cur > maxtest) maxtest = cur; cur = 0 }
    }
    END { flush() }'
}

ann() { [ "${GITHUB_ACTIONS:-}" = true ] && echo "::$1 file=$2::$3" || true; }

if ! rows=$(measure); then
  echo "file-size: measuring crates/*.rs failed" >&2
  exit 1
fi

errors=0 warns=0 files=0
while read -r p prod test maxtest; do
  [ -n "$p" ] || continue
  files=$((files + 1))
  if [ "$maxtest" -gt "$TESTCAP" ]; then
    warns=$((warns + 1))
    printf '%6d  %-6s %s\n' "$maxtest" "tests" "$p"
    ann warning "$p" "test code runs $maxtest lines in one file or module (limit $TESTCAP)"
  fi
  if [ "$prod" -gt "$HARD" ]; then
    errors=$((errors + 1))
    printf '%6d  %-6s %s (limit %d)\n' "$prod" "ERROR" "$p" "$HARD"
    ann error "$p" "$prod non-test lines, limit $HARD; split a module out before adding more"
  elif [ "$prod" -gt "$SOFT" ]; then
    warns=$((warns + 1))
    printf '%6d  %-6s %s\n' "$prod" "warn" "$p"
    ann warning "$p" "$prod non-test lines (soft limit $SOFT)"
  fi
done <<< "$rows"

echo "files: $files, errors: $errors, warnings: $warns"
[ "$errors" -eq 0 ]
