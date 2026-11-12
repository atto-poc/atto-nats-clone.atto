#!/usr/bin/env bash
# Exact AttoNATS source -> real LLVM compiler -> verified LLVM IR -> Clang
# executable at O0/O2. Requires an independently authorized LOCAL LLVM checkout.
# Never downloads, mirrors or checks out private compiler source into a carrier.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
: "${ATTO_NATS_LLVM_CHECKOUT:?set ATTO_NATS_LLVM_CHECKOUT to an authorized existing LLVM source checkout}"
: "${ATTO_NATS_LLVM_EXPECTED_SHA:?set exact 40-hex LLVM compiler HEAD SHA}"
llvm="$(cd "$ATTO_NATS_LLVM_CHECKOUT" && pwd -P)"
[[ "$ATTO_NATS_LLVM_EXPECTED_SHA" =~ ^[0-9a-f]{40}$ ]] || {
  echo 'LLVM_EXPECTED_SHA_INVALID' >&2; exit 64;
}
test "$(git -C "$llvm" rev-parse HEAD)" = "$ATTO_NATS_LLVM_EXPECTED_SHA"
[[ -x "$llvm/build/oreslang-llvmc" && -x "$llvm/build/oreslang-no-gc-ir-audit" ]] || {
  echo 'BUILD_REAL_LLVM_COMPILER_AND_AUDITOR_FIRST' >&2; exit 69;
}
test -x "$llvm/scripts/compile-aot.sh"
# Never attest modified/uncommitted application source.
check() {
  local file="$1" expected="$2"
  test "$(git -C "$root" hash-object "$file")" = "$expected"
  test "$(git -C "$root" rev-parse "HEAD:$file")" = "$expected"
}
check src/core/pretokenized_subjects.atto 1363e61ae08a1f960157345c33010cc0ebfc7068
check tests/guest/pretokenized_nats_match.atto 3923f6c2f7d72c652cec0b76c6bef3b04c37ee09
test "$(head -n 1 "$root/src/core/pretokenized_subjects.atto")" = 'use namespace core;'
test "$(head -n 1 "$root/tests/guest/pretokenized_nats_match.atto")" = 'use namespace guest;'
dir="$(mktemp -d)"
trap 'rm -rf -- "$dir"' EXIT
# Namespace body normalization is explicit and auditable, NOT unchanged source
# identity or proof of native LLVM namespace support. No other transform.
{
  tail -n +2 "$root/src/core/pretokenized_subjects.atto"
  printf '\n'
  tail -n +2 "$root/tests/guest/pretokenized_nats_match.atto"
} > "$dir/atto-nats-token-match.atto"
printf 'ATTO_NATS_LLVM_COMPILER_SOURCE_HEAD=%s\n' "$ATTO_NATS_LLVM_EXPECTED_SHA"
printf 'ATTO_NATS_LLVM_COMPILER_BINARY_SHA256=%s\n' "$(sha256sum "$llvm/build/oreslang-llvmc" | cut -d' ' -f1)"
printf 'ATTO_NATS_LLVM_COMPOSED_SHA256=%s\n' "$(sha256sum "$dir/atto-nats-token-match.atto" | cut -d' ' -f1)"
printf 'ATTO_NATS_LLVM_NAMESPACE_HEADER_NORMALIZATION=ONLY_FIRST_LINE_REMOVED\n'
printf 'ATTO_NATS_LLVM_ORIGINAL_NAMESPACED_SOURCE_EXECUTED=false\n'
printf 'ATTO_NATS_TOKEN_MATCH_PASS\n' > "$dir/expected.stdout"
for level in 0 2; do
  ORESLANG_LLVMC="$llvm/build/oreslang-llvmc" \
  ORES_NO_GC_IR_AUDIT="$llvm/build/oreslang-no-gc-ir-audit" \
  ORESLANG_LLVM_AOT_OPT_LEVEL="$level" \
  bash "$llvm/scripts/compile-aot.sh" "$dir/atto-nats-token-match.atto" "$dir/nats-${level}"
  # NativeStringRegion's output reactor explicitly rejects regular-file stdout.
  # A pipe is mandatory; pipefail above still propagates the guest's real exit.
  # Do not substitute a host-side expected marker for native guest output.
  "$dir/nats-${level}" 2>"$dir/actual-${level}.stderr" | cat >"$dir/actual-${level}.stdout"
  test ! -s "$dir/actual-${level}.stderr"
  cmp "$dir/expected.stdout" "$dir/actual-${level}.stdout"
  test -s "$dir/nats-${level}"
  printf 'ATTO_NATS_LLVM_O%s_NATIVE_GUEST_PIPE_EXECUTION=PASS\n' "$level"
done
echo 'ATTO_NATS_REAL_BROKER_EXECUTED=false'
echo 'ATTO_NATS_SPEEDUP_MEASURED=false'
