#!/usr/bin/env bash
# Checks the structure rules for guides that Vale can't see. The rules come from
# docs/command-authoring.md, section "Guides":
#   - A heading that holds sub-headings has a sentence before its first sub-heading.
#   - Prose uses soft line breaks: one paragraph is one line. Hard breaks belong in shell examples.
#   - "Related" is the last section, and the guide has at most one "Concepts" section.
#
# Usage: check-guide-structure.sh [guide.md ...]   (default: every guide under rust/src)
# Prints one line per finding as "file:line: message" and exits 1 if there are any.
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$repo_root"

if [ "$#" -gt 0 ]; then
  files=("$@")
else
  mapfile -t files < <(find rust/src -path '*/guides/*.md' | sort)
fi

status=0
for file in "${files[@]}"; do
  if [ ! -r "$file" ]; then
    echo "check-guide-structure.sh: cannot read $file" >&2
    exit 2
  fi
  rc=0
  out="$(tr -d '\r' <"$file" | awk -v file="$file" '
    function report(line, msg) { printf "%s:%d: %s\n", file, line, msg; found = 1 }
    function level(s,   m) { match(s, /^#+/); return RLENGTH }
    BEGIN { in_code = 0; prev_kind = "blank"; prev_any = "blank"; prev_heading_level = 0; prev_heading_line = 0 }
    {
      line = $0
      # Skip the front matter block at the top of the file.
      if (NR == 1 && line == "---") { in_front = 1; next }
      if (in_front) { if (line == "---") in_front = 0; next }
      if (line ~ /^[[:space:]]*(```|~~~)/) {
        in_code = !in_code
        # Code alone is not a lead-in, so a heading that is waiting for one stays pending.
        if (prev_kind != "heading") prev_kind = "code"
        prev_any = "code"
        next
      }
      if (in_code) { next }

      kind = "prose"
      if (line ~ /^[[:space:]]*$/) kind = "blank"
      else if (line ~ /^#+[[:space:]]/) kind = "heading"
      else if (line ~ /^[[:space:]]*([-*+]|[0-9]+[.)])[[:space:]]/) kind = "list"
      else if (line ~ /^[[:space:]]*\|/) kind = "table"
      else if (line ~ /^[[:space:]]*>/) kind = "quote"
      else if (line ~ /^[[:space:]]+/) kind = "indented"

      if (kind == "heading") {
        lvl = level(line)
        # A heading that comes straight after a shallower heading has no lead-in.
        if (prev_kind == "heading" && lvl > prev_heading_level) {
          report(prev_heading_line, "heading has no sentence before its first sub-heading")
        }
        if (line ~ /^##[[:space:]]+Concepts[[:space:]]*$/) {
          concepts++
          if (concepts > 1) report(NR, "more than one Concepts section")
        }
        if (seen_related && lvl <= 2) report(NR, "Related must be the last section")
        if (line ~ /^##[[:space:]]+Related[[:space:]]*$/) seen_related = 1
        prev_heading_level = lvl
        prev_heading_line = NR
      }

      # Two prose lines in a row at the left margin are a hard break inside a paragraph.
      if (kind == "prose" && prev_any == "prose") {
        report(NR, "hard line break in a paragraph, write the paragraph on one line")
      }
      if (kind == "prose" && (line ~ /[ ][ ]+$/ || substr(line, length(line), 1) == "\\")) {
        report(NR, "hard line break at the end of a line")
      }

      # Blank lines do not reset a heading that is still waiting for its lead-in.
      prev_any = kind
      if (kind != "blank") prev_kind = kind
    }
    END { exit found ? 1 : 0 }
  ')" || rc=$?
  # awk exits 1 when it found something. Any other code is a broken script, so stop.
  if [ "$rc" -gt 1 ]; then
    echo "check-guide-structure.sh: awk failed on $file" >&2
    exit 2
  fi
  if [ -n "$out" ]; then
    echo "$out"
    status=1
  fi
done
exit "$status"
