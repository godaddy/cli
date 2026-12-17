#!/usr/bin/env bash
# Checks the structure rules for guides that Vale can't see. The rules come from
# docs/command-authoring.md, section "Guides":
#   - A heading that holds sub-headings has a sentence before its first sub-heading.
#   - A procedure has a lead-in sentence before its first step. A heading is a procedure when its
#     first content is a numbered list that starts at 1, or a bulleted list with exactly one item
#     (the single-step form). Anything else is not checked, so reference lists, definition lists
#     and multi-item bullet lists do not trigger, nor does a list after a prose line (such as one
#     that ends in a colon). The "Concepts" and "Related" sections are skipped. Code between the
#     heading and the list does not count as a lead-in.
#   - Prose uses soft line breaks: one paragraph is one line. Hard breaks belong in shell examples.
#   - "Related" is the last section, and the guide has at most one "Concepts" section.
#   - A numbered step is one sentence. It ends in a colon when a command or example follows it. An
#     optional step starts with (_Optional_). No explanation sits between steps. Lines that start
#     with "AI assistants:" are skipped, as they are in Vale.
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

# Second pass: the rules for numbered steps.
steps_program='
function report(line, msg) { printf "%s:%d: %s\n", file, line, msg; found = 1 }
# Closes the step that is open: a step that has a command or example under it ends in a colon.
function close_item() {
  if (item_line && example_follows && item_text !~ /:[[:space:]]*$/) {
    report(item_line, "step is followed by a command or example, end the step with a colon")
  }
  item_line = 0
  example_follows = 0
}
BEGIN { in_code = 0; item_line = 0; pending = 0; pending_nested = 0 }
{
  line = $0
  if (NR == 1 && line == "---") { in_front = 1; next }
  if (in_front) { if (line == "---") in_front = 0; next }
  match(line, /^[[:space:]]*/)
  indent = RLENGTH
  if (line ~ /^[[:space:]]*(```|~~~)/) {
    if (!in_code && item_line && indent > item_indent) example_follows = 1
    in_code = !in_code
    next
  }
  if (in_code || line ~ /^[[:space:]]*$/ || line ~ /^[[:space:]]*AI assistants:/) next

  if (line ~ /^[[:space:]]*[0-9]+[.)][[:space:]]+/) {
    # A numbered line under a step is an example of that step, not a step of its own.
    if (item_line && indent > item_indent) { example_follows = 1; next }
    close_item()
    num = line
    sub(/^[[:space:]]*/, "", num)
    n = num + 0
    text = line
    sub(/^[[:space:]]*[0-9]+[.)][[:space:]]+/, "", text)
    # A list may repeat "1." for every step, so a "1." only starts a new list when the text before
    # it was not indented under the previous step.
    if (pending && (n != 1 || pending_nested)) report(pending, "text between steps, put explanations in the lead-in or after the last step")
    pending = 0
    pending_nested = 0
    item_line = NR
    item_indent = indent
    item_text = text
    plain = text
    gsub(/`[^`]*`/, "X", plain)
    if (plain ~ /[.!?][[:space:]]+[^[:space:]]/) report(NR, "step has more than one sentence, write one sentence per step")
    if (plain ~ /^[Oo]ptional(ly)?[ ,:]/ || plain ~ /\(_?[Oo]ptional_?\)/) {
      if (plain !~ /^\(_Optional_\)/) report(NR, "write an optional step with (_Optional_) at the start")
    }
    next
  }
  if (line ~ /^#+[[:space:]]/) { close_item(); pending = 0; pending_nested = 0; next }
  if (line ~ /^[[:space:]]*([-*+])[[:space:]]/ || line ~ /^[[:space:]]*\|/) {
    if (item_line && indent > item_indent) example_follows = 1
    else close_item()
    next
  }
  # Prose. Text under a step or after the list is held until another step shows it was between steps.
  if (item_line && indent > item_indent) {
    if (!pending) { pending = NR; pending_nested = 1 }
    next
  }
  close_item()
  pending_nested = 0
  if (!pending && n >= 1) pending = NR
}
END { close_item(); exit found ? 1 : 0 }
'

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
    # Reports the pending procedure candidate, if it qualifies, and clears it.
    function finish_cand() {
      if (cand_line && ((cand_ordered && cand_num) || (!cand_ordered && cand_count == 1))) {
        report(cand_line, "procedure has no lead-in sentence before its first step, add one sentence that introduces the steps")
      }
      cand_line = 0
    }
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

      # Track the list that directly follows a heading, to check it for a lead-in.
      # Only a list of one type at the candidate indent counts: a sibling list of the other type
      # ends it, and a quote or table nested inside an item does not.
      if (cand_line) {
        match(line, /^[[:space:]]*/)
        line_indent = RLENGTH
        if (kind == "list") {
          if (line_indent == cand_indent) {
            if ((line ~ /^[[:space:]]*[0-9]/) == cand_ordered) cand_count++
            else finish_cand()
          }
        } else if (kind == "heading" || kind == "prose") {
          finish_cand()
        } else if ((kind == "table" || kind == "quote") && line_indent <= cand_indent) {
          finish_cand()
        }
      }
      if (kind == "list" && prev_kind == "heading" && !cand_line && !skip_cand) {
        match(line, /^[[:space:]]*/)
        cand_indent = RLENGTH
        cand_line = prev_heading_line
        cand_count = 1
        cand_ordered = (line ~ /^[[:space:]]*[0-9]/)
        cand_num = (line ~ /^[[:space:]]*1[.)][[:space:]]/)
      }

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
        skip_cand = (line ~ /^#+[[:space:]]+(Concepts|Related)[[:space:]]*$/)
      }

      # Two prose lines in a row at the left margin are a hard break inside a paragraph.
      if (kind == "prose" && prev_any == "prose") {
        report(NR, "hard line break in a paragraph, write the paragraph on one line")
      }
      if (kind == "prose" && (line ~ /[ ][ ]+$/ || substr(line, length(line), 1) == "\\")) {
        report(NR, "hard line break at the end of a line")
      }

      # Blank lines do not reset a heading that is still waiting for its lead-in.
      # Indented code right after a heading is code, not a lead-in, like a fenced block.
      prev_any = kind
      if (kind != "blank" && !(kind == "indented" && prev_kind == "heading")) prev_kind = kind
    }
    END {
      finish_cand()
      exit found ? 1 : 0
    }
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
  rc=0
  out="$(tr -d '\r' <"$file" | awk -v file="$file" "$steps_program")" || rc=$?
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
