#!/usr/bin/env bash
# Execute real Atto application source + its guest through an authorized LOCAL
# LLVM checkout. Never mirror/compiler-export private sources into another org.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
: "${ATTO_NATS_LLVM_CHECKOUT:?authorized local LLVM compiler checkout required}"
: "${ATTO_NATS_LLVM_EXPECTED_SHA:?exact immutable LLVM source HEAD required}"
[[ "$ATTO_NATS_LLVM_EXPECTED_SHA" =~ ^[0-9a-f]{40}$ ]] || {
  echo 'INVALID_COMPILER_SHA' >&2; exit 64;
}
llvm="$(cd "$ATTO_NATS_LLVM_CHECKOUT" && pwd -P)"
test "$(git -C "$llvm" rev-parse HEAD)" = "$ATTO_NATS_LLVM_EXPECTED_SHA"
test -z "$(git -C "$llvm" status --porcelain --untracked-files=no)"
[[ -x "$llvm/build/oreslang-llvmc" && -x "$llvm/build/oreslang-no-gc-ir-audit" ]] || {
  echo 'BUILD_COMPILER_AND_NO_GC_AUDITOR_FIRST' >&2; exit 69;
}
test -x "$llvm/scripts/compile-aot.sh"
cd "$root"
bash ci/check-native-llvm-token-id-blobs.sh
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
{
  tail -n +2 src/core/token_id_subjects.atto
  printf '\n'
  tail -n +2 tests/guest/native_llvm_pretokenized_token_ids.atto
} > "$work/native-scalar-routing.atto"
echo "ATTO_NATS_SOURCE_HEAD=$(git rev-parse HEAD)"
echo "ATTO_NATS_SOURCE_TREE=$(git rev-parse HEAD^{tree})"
echo "ATTO_NATS_LLVM_COMPILER_HEAD=$ATTO_NATS_LLVM_EXPECTED_SHA"
echo "ATTO_NATS_LLVM_BINARY_SHA256=$(sha256sum "$llvm/build/oreslang-llvmc" | cut -d' ' -f1)"
echo "ATTO_NATS_COMPOSED_SHA256=$(sha256sum "$work/native-scalar-routing.atto" | cut -d' ' -f1)"
echo 'ATTO_NATS_NAMESPACE_NORMALIZATION=FIRST_LINE_ONLY_EACH_FILE'
echo 'ATTO_NATS_VERBATIM_NAMESPACED_LLVM_EXECUTED=false'
for level in 0 2; do
  ORESLANG_LLVMC="$llvm/build/oreslang-llvmc" \
    ORES_NO_GC_IR_AUDIT="$llvm/build/oreslang-no-gc-ir-audit" \
    ORESLANG_LLVM_AOT_OPT_LEVEL="$level" \
    bash "$llvm/scripts/compile-aot.sh" "$work/native-scalar-routing.atto" "$work/native-scalar-routing-O$level"
  set +e
  "$work/native-scalar-routing-O$level" > "$work/stdout-O$level" 2> "$work/stderr-O$level"
  code=$?
  set -e
  test "$code" -eq 42
  test ! -s "$work/stdout-O$level"
  test ! -s "$work/stderr-O$level"
  echo "ATTO_NATS_NATIVE_SCALAR_O${level}_GUEST_EXIT=42"
done
echo 'ATTO_NATS_ACTOR_STATE_EXECUTED=false'
echo 'ATTO_NATS_TWO_CLIENT_BROKER_EXECUTED=false'
