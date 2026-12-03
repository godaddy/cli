#!/usr/bin/env bash
# Verifies that an x86_64 Linux gddy binary can start on a CPU with only the
# x86-64 baseline (no AVX, BMI or MOVBE).
#
# Two independent checks, because each has a blind spot:
#
#   1. Static: the aws-lc CPU-feature probe (OPENSSL_cpuid_setup) runs from
#      .init_array before main(), so it must not itself need any newer
#      instruction. If the C compiler was allowed to target a newer CPU, this
#      function is among the first things to contain VEX/BMI/MOVBE code.
#
#   2. Dynamic: run `--version` under qemu-user with an old CPU model and look
#      for SIGILL. qemu-user can fail for unrelated reasons after startup (some
#      versions crash reading /proc/self/maps), so only an illegal instruction
#      counts as a failure here, not a non-zero exit.
#
# Usage: check-x86-baseline.sh <path-to-gddy> [qemu-cpu-model]
#
# GDDY_QEMU_SYSROOT: directory holding a baseline x86-64 userland (for example
# an exported ubuntu:24.04 image), passed to qemu as -L. Without it qemu runs
# the binary against the host's own libc and loader. A host that ships
# x86-64-v3 packages (Ubuntu 26.04 does) can then fault inside its own
# libraries before any gddy code runs, which says nothing about gddy.

set -euo pipefail

BIN="${1:?usage: $0 <path-to-gddy> [qemu-cpu-model]}"
CPU="${2:-Nehalem}"
failed=0

QEMU_ARGS=(-cpu "$CPU")
if [ -n "${GDDY_QEMU_SYSROOT:-}" ]; then
  QEMU_ARGS+=(-L "$GDDY_QEMU_SYSROOT")
fi

echo "== Static check: OPENSSL_cpuid_setup in $BIN"
# Capture nm's output before filtering: letting awk exit early on the first
# match would SIGPIPE nm and, under `pipefail`, abort the script.
SYMBOLS="$(nm "$BIN" 2>/dev/null || true)"
SYM="$(printf '%s\n' "$SYMBOLS" | awk '$3 ~ /OPENSSL_cpuid_setup$/ && !found {print $3; found = 1}')"
if [ -z "$SYM" ]; then
  echo "::warning::OPENSSL_cpuid_setup not found (binary stripped?); skipping the static check"
else
  DISASM="$(objdump -d --no-show-raw-insn -M intel --disassemble="$SYM" "$BIN")"
  # VEX-encoded SIMD (v*), BMI1/BMI2 and MOVBE all postdate the x86-64 baseline.
  # Match on the mnemonic column only so symbol names can't produce a hit.
  BAD="$(printf '%s\n' "$DISASM" | awk -F'\t' 'NF >= 2 { split($2, a, " "); print a[1] }' \
    | grep -E '^(v[a-z0-9]+|movbe|andn|bextr|blsi|blsmsk|blsr|bzhi|mulx|pdep|pext|rorx|sarx|shlx|shrx|lzcnt)$' \
    | sort | uniq -c || true)"
  if [ -n "$BAD" ]; then
    echo "::error::$SYM contains instructions newer than the x86-64 baseline:"
    printf '%s\n' "$BAD"
    failed=1
  else
    echo "OK: $SYM uses only baseline instructions"
  fi
fi

echo "== Dynamic check: qemu-x86_64 ${QEMU_ARGS[*]} $BIN --version"
if [ -z "${GDDY_QEMU_SYSROOT:-}" ]; then
  echo "::warning::GDDY_QEMU_SYSROOT is not set; qemu will use the host's libc, which may itself need a newer CPU"
fi
if ! command -v qemu-x86_64 >/dev/null 2>&1; then
  echo "::warning::qemu-x86_64 not installed; skipping the dynamic check"
else
  set +e
  OUT="$(qemu-x86_64 "${QEMU_ARGS[@]}" "$BIN" --version 2>&1)"
  RC=$?
  set -e
  printf '%s\n' "$OUT" | head -5
  if printf '%s' "$OUT" | grep -qiE 'illegal instruction|target signal 4'; then
    echo "::error::SIGILL under qemu -cpu $CPU"
    failed=1
    # Re-run with one instruction per translation block so the last block
    # logged is the instruction that faulted, and say which function it is in
    # and whether it is a real extension instruction or a deliberate trap
    # (ud2, which is what a Rust abort compiles to).
    TRACE="$(mktemp)"
    set +e
    qemu-x86_64 "${QEMU_ARGS[@]}" -one-insn-per-tb -d in_asm -D "$TRACE" "$BIN" --version >/dev/null 2>&1
    set -e
    echo "== Faulting instruction (last translated blocks)"
    grep -nE '^IN:' "$TRACE" | tail -1 || true
    tail -n 6 "$TRACE"
    LAST_BYTES="$(grep -E '^OBJD-T:' "$TRACE" | tail -1 | sed 's/^OBJD-T: *//')"
    if [ -n "$LAST_BYTES" ] && command -v xxd >/dev/null 2>&1; then
      printf '%s' "$LAST_BYTES" | xxd -r -p > "$TRACE.bin"
      echo "decoded: $(objdump -D -b binary -mi386:x86-64 -M intel "$TRACE.bin" | grep -E '^ +[0-9a-f]+:' | head -1)"
    fi
    rm -f "$TRACE" "$TRACE.bin"
  else
    echo "OK: no illegal instruction under -cpu $CPU (exit code $RC)"
  fi
fi

exit "$failed"
