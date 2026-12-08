#!/usr/bin/env bash
# Writes the help text of every gddy command to one Markdown file per command, so Vale
# can lint it with the same rules as the guides (see .vale.ini).
#
# Usage: render-help-for-lint.sh [output-dir]
#   GDDY_BIN  path to the gddy binary (default: rust/target/debug/gddy)
#
# Each file holds the command description, then the description of each argument and option that is
# specific to that command. Options every command shares (for example --output) are left out,
# because the same text would report the same finding on every command. Usage lines,
# default values, example lines and output-field tables are left out because they are
# not prose.
set -euo pipefail

rust_root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${GDDY_BIN:-$rust_root/target/debug/gddy}"
out_dir="${1:-$rust_root/target/help-lint}"

if [ ! -x "$bin" ] && [ ! -x "$bin.exe" ]; then
  echo "gddy binary not found at $bin. Run 'cargo build' or set GDDY_BIN." >&2
  exit 1
fi
command -v jq >/dev/null || {
  echo "jq is required." >&2
  exit 1
}

# Include commands that are still behind a feature stage, so they are linted too (docs/feature-flags.md).
export GDDY_MIN_STAGE=experimental

rm -rf "$out_dir"
mkdir -p "$out_dir"

# `tree` has no options of its own, so its options are the shared ones.
globals="$("$bin" tree --help | grep -oE -e '--[a-z][a-z-]*' | sort -u)"

# Every command path in the tree, without the leading "gddy". Skip the commands that come from the
# cli-engine library (help, search, guide, tree, completion and config). Their text isn't written in this repo.
# The root command (the path "gddy") is written as gddy.md, and the others as <path>.md.
paths="$("$bin" tree | jq -r '.. | objects | select(.path?) | .path | sub("^gddy ?"; "")' | sort -u | grep -Ev '^(help|search|guide|tree|completion|config)( |$)')"

count=0
while IFS= read -r path; do
  if [ -z "$path" ]; then
    file="$out_dir/gddy.md"
  else
    file="$out_dir/${path// /-}.md"
  fi
  # shellcheck disable=SC2086
  "$bin" $path --help | tr -d '\r' | awk -v globals="$globals" '
    BEGIN {
      n = split(globals, g, "\n")
      for (i = 1; i <= n; i++) shared[g[i]] = 1
      section = "description"
      skip = 0
      para = ""
    }
    function flush() {
      if (para != "") { print para; print ""; para = "" }
    }
    section == "description" && /^Usage:/ { flush(); section = "usage"; next }
    # The root help lists the commands under category headers ("  Admin:"). The help of each command is
    # linted in its own file, so stop at the first header.
    section == "description" && /^  [A-Z][A-Za-z ]*:$/ { flush(); section = "groups"; next }
    section == "groups" { next }
    section == "description" {
      if ($0 ~ /^[[:space:]]*$/) flush(); else para = (para == "" ? $0 : para " " $0)
      next
    }
    /^Options:/ || /^Arguments:/ { section = "options"; next }
    /^Commands:/ { section = "other"; next }
    section != "options" { next }
    # An option or argument heading: "  -o, --output <FORMAT>", "      --verbose [<FIELDS>]" or "  <DOMAIN>".
    /^ {2}(-[A-Za-z], )?--[a-z]/ || /^ {6}--[a-z]/ || /^ {2}<[A-Za-z]/ {
      flush()
      name = $0
      sub(/^[[:space:]]*(-[A-Za-z], )?/, "", name)
      sub(/[^a-z-].*$/, "", name)
      skip = (name in shared)
      table = 0
      next
    }
    skip { next }
    /^[[:space:]]*$/ { flush(); next }
    # A list item, such as a possible value, is its own paragraph, so its marker stays at the line start.
    /^[[:space:]]*- / { flush(); line = $0; sub(/^[[:space:]]+/, "", line); para = line; next }
    /^[[:space:]]*\[(default|possible values)/ { next }
    /^[[:space:]]*e\.g\./ { next }
    /^[[:space:]]*Output fields:/ { table = 1; next }
    table { next }
    {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      para = (para == "" ? line : para " " line)
    }
    END { flush() }
  ' >"$file"
  # A command with no prose leaves an empty file. Remove it so Vale has nothing to open.
  [ -s "$file" ] || rm -f "$file"
  count=$((count + 1))
done <<<"$paths"

echo "Wrote help text for $count commands to $out_dir" >&2
