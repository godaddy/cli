#!/usr/bin/env bash
# Tests the lead-in check in check-guide-structure.sh against fixtures in
# .github/scripts/fixtures/guide-structure:
#   flagged.md  must report one lead-in finding for each of its five procedures
#   allowed.md  must report nothing
#
# Usage: test-check-guide-structure.sh   Prints one line per failure and exits 1 if there are any.
set -euo pipefail

cd "$(dirname "$0")/../.."
dir=.github/scripts/fixtures/guide-structure
fail=0

out="$(./.github/scripts/check-guide-structure.sh "$dir/flagged.md" || true)"
count="$(grep -c 'procedure has no lead-in sentence' <<<"$out" || true)"
if [ "$count" -ne 5 ]; then
  echo "flagged.md: expected 5 lead-in findings, got $count" >&2
  echo "$out" >&2
  fail=1
fi

if ! out="$(./.github/scripts/check-guide-structure.sh "$dir/allowed.md")"; then
  echo "allowed.md: expected no findings" >&2
  echo "$out" >&2
  fail=1
fi
exit "$fail"
