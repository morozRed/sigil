#!/usr/bin/env bash
# Writes COUNT notes in Sigil's format under $SIGIL_HOME/notes/inbox, for the SG-04 lanes and
# perf probe. The same COUNT and SEED always give the same notes, so runs can be compared.
set -euo pipefail

usage="usage: SIGIL_HOME=<folder> scripts/gen-corpus.sh COUNT [SEED]"
count=${1:?$usage}
seed=${2:-4}
[[ $count =~ ^[0-9]+$ && $seed =~ ^[0-9]+$ ]] || { echo "$usage" >&2; exit 2; }
# Refuse the default home, so a corpus never lands among real notes.
[[ -n ${SIGIL_HOME:-} ]] || { echo "gen-corpus: set SIGIL_HOME to a scratch folder" >&2; exit 2; }

notes="$SIGIL_HOME/notes/inbox"
mkdir -p "$notes"

awk -v count="$count" -v seed="$seed" -v root="$notes" '
BEGIN {
  srand(seed)
  enc = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
  n = split("the a to of and in for on with fix add check review ship merge test build " \
    "router auth cache layout render frame scroll latency panel hotkey plate field note " \
    "search index query reconcile walk stat fsync draft commit store hook brief agent " \
    "session prompt summary today tab badge hint tag schema config launchd notify bundle " \
    "release cask sparkle rune metal window focus keyboard shortcut text input caret " \
    "spring motion opacity corner shadow graphite token width height padding margin " \
    "column row list table virtual rows benchmark profile trace spindump heap leak " \
    "allocation thread queue lock wal sqlite fts5 bm25 rank prefix token snippet json " \
    "path date tomorrow yesterday meeting call idea question todo done shipped landed " \
    "maybe later need want try again slow fast flaky broken green red", words, " ")
  ntags = split("perf router hooks design agents", tags, " ")
  # 2026-11-01T00:00:00Z; notes spread over the year before it.
  end_ms = 1793491200000
  span_ms = 365 * 86400000
  dirs[""] = 1
  for (i = 0; i < count; i++) {
    ms = end_ms - int(rand() * span_ms)
    id = ulid(ms)
    secs = int(ms / 1000)
    civil(int(secs / 86400))
    rest = secs % 86400
    hh = int(rest / 3600); mi = int(rest % 3600 / 60); ss = rest % 60
    dir = sprintf("%s/%04d/%02d", root, Y, M)
    if (!(dir in dirs)) { system("mkdir -p \"" dir "\""); dirs[dir] = 1 }
    stamp = sprintf("%04d%02d%02dT%02d%02d%02dZ", Y, M, D, hh, mi, ss)
    file = sprintf("%s/%s-%s.md", dir, stamp, substr(id, 21))
    printf "---\nschema: 1\nid: %s\ncreated: %04d-%02d-%02dT%02d:%02d:%02dZ\nkind: scrap\nsource: cli\n", \
      id, Y, M, D, hh, mi, ss > file
    if (rand() < 0.3) printf "tags:\n- %s\n", tags[1 + int(rand() * ntags)] > file
    printf "---\n" > file
    len = 6 + int(rand() * 35)
    line = ""
    for (w = 0; w < len; w++) line = line (w ? " " : "") words[1 + int(rand() * n)]
    print line > file
    close(file)
  }
  printf "wrote %d notes under %s\n", count, root
}
function ulid(ms,   s, k) {
  s = ""
  for (k = 0; k < 10; k++) { s = substr(enc, ms % 32 + 1, 1) s; ms = int(ms / 32) }
  for (k = 0; k < 16; k++) s = s substr(enc, 1 + int(rand() * 32), 1)
  return s
}
# Days since 1970-01-01 to a civil date, from Howard Hinnant date algorithms.
function civil(z,   era, doe, yoe, doy, mp) {
  z += 719468
  era = int(z / 146097)
  doe = z - era * 146097
  yoe = int((doe - int(doe / 1460) + int(doe / 36524) - int(doe / 146096)) / 365)
  doy = doe - (365 * yoe + int(yoe / 4) - int(yoe / 100))
  mp = int((5 * doy + 2) / 153)
  D = doy - int((153 * mp + 2) / 5) + 1
  M = mp < 10 ? mp + 3 : mp - 9
  Y = yoe + era * 400 + (M <= 2)
}'
