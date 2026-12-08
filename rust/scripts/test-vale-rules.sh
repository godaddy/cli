#!/usr/bin/env bash
# Tests the local Vale rules against fixture files. Each rule that has a folder under .vale/tests
# is checked with two files:
#   flagged.md  every paragraph that holds text must get at least one finding from the rule
#   allowed.md  the rule must report nothing
# Headings (lines that start with "#") are skipped, because they only label the fixture.
# The folder name is the rule name in the GddyCli style, for example .vale/tests/NoSpacedDash.
#
# Usage: test-vale-rules.sh [RuleName ...]   (default: every folder under .vale/tests)
#   VALE  path to the vale binary (default: vale on PATH)
# Prints one line per failure and exits 1 if there are any.
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$repo_root"
vale="${VALE:-vale}"

command -v "$vale" >/dev/null || {
  echo "vale not found. Install it or set VALE to its path." >&2
  exit 2
}
command -v jq >/dev/null || {
  echo "jq is required." >&2
  exit 2
}

if [ "$#" -gt 0 ]; then
  rules=("$@")
else
  mapfile -t rules < <(find .vale/tests -mindepth 1 -maxdepth 1 -type d -exec basename {} \; | sort)
fi

status=0
for rule in "${rules[@]}"; do
  dir=".vale/tests/$rule"
  for kind in flagged allowed; do
    file="$dir/$kind.md"
    if [ ! -f "$file" ]; then
      echo "$file: missing" >&2
      status=1
      continue
    fi
    # Lines that the rule reported, one number per line.
    # Vale exits with 1 when it reports an error-level finding, which the flagged fixtures expect.
    reported="$({ "$vale" --config .vale.ini --output=JSON "$file" || true; } |
      jq -r --arg check "GddyCli.$rule" '.[][] | select(.Check == $check) | .Line' | tr -d '\r' | sort -un)"

    if [ "$kind" = allowed ]; then
      if [ -n "$reported" ]; then
        for n in $reported; do
          echo "$file:$n: $rule reported a line that it should allow"
        done
        status=1
      fi
      continue
    fi

    # flagged.md: every line with text, other than a heading, needs a finding. A paragraph can wrap
    # over several lines, and the rule may report any line of it, so check paragraph by paragraph.
    missed="$(tr -d '\r' <"$file" | awk -v reported="$reported" '
      BEGIN { n = split(reported, r, "\n"); for (i = 1; i <= n; i++) hit[r[i]] = 1 }
      function close_para() {
        if (start && !found) printf "%d\n", start
        start = 0; found = 0
      }
      /^#/ { close_para(); next }
      /^[[:space:]]*$/ { close_para(); next }
      { if (!start) start = NR; if (NR in hit) found = 1 }
      END { close_para() }
    ')"
    if [ -n "$missed" ]; then
      for n in $missed; do
        echo "$file:$n: $rule did not report this paragraph"
      done
      status=1
    fi
  done
done
exit "$status"
