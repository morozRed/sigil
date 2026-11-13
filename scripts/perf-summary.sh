#!/usr/bin/env bash
# Both typing budgets from a SIGIL_PERF=1 run: p50 and p95 of a key frame's update plus encode
# (budget 1 ms) and of key_to_encode_ms minus one refresh (budget 3 ms). Each key_to_encode_ms
# line takes the refresh of the key_frame line written just before it. Keys sent sooner than
# MIN_SINCE_SUMMON_MS after the hotkey wait out Rune's post-summon stall and are left out.
# Usage: scripts/perf-summary.sh [perf.jsonl]   (default $SIGIL_HOME/state/perf.jsonl)
set -euo pipefail

file=${1:-${SIGIL_HOME:?set SIGIL_HOME or pass a perf.jsonl}/state/perf.jsonl}
min=${MIN_SINCE_SUMMON_MS:-400}


extract() {
  awk -v min="$min" '
    function num(key,   s) {
      if (!match($0, "\"" key "\":-?[0-9.]+")) return ""
      s = substr($0, RSTART + length(key) + 3, RLENGTH - length(key) - 3)
      return s + 0
    }
    /"metric":"key_frame"/ { w = num("work_ms"); hz = num("refresh_hz"); if (w != "") print "work", w; next }
    /"metric":"key_to_encode_ms"/ {
      ms = num("ms"); since = num("since_summon_ms")
      if (hz != "" && hz > 0 && ms != "" && since >= min) print "over", ms - 1000 / hz
    }' "$file"
}

report() {
  sort -n | awk -v label="$1" -v budget="$2" '
    { v[NR] = $1 }
    END {
      if (NR == 0) { printf "%-34s no samples\n", label; exit }
      p50 = v[int((NR + 1) / 2)]; i = int(0.95 * NR); if (i < 0.95 * NR) i++; if (i < 1) i = 1
      printf "%-34s n=%d p50=%.3f p95=%.3f ms (budget %s)\n", label, NR, p50, v[i], budget
    }'
}

samples=$(extract)
printf '%s\n' "$samples" | awk '$1 == "work" { print $2 }' | report "update_ms + encode_ms" "p95 <= 1"
printf '%s\n' "$samples" | awk '$1 == "over" { print $2 }' | report "key_to_encode_ms - one refresh" "p95 <= 3"
