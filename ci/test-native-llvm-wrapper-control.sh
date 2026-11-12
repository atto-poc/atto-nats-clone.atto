#!/usr/bin/env bash
# SOURCE-FREE admission test of the LLVM runner control flow.
# Deliberately uses a fake AOT compiler. NEVER count as native Atto execution.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
bash -n "$root/ci/run-native-llvm-token-match.sh"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch/fake-llvm/build" "$scratch/fake-llvm/scripts"
cat > "$scratch/fake-llvm/build/oreslang-llvmc" <<'STUB'
#!/usr/bin/env bash
exit 98
STUB
cat > "$scratch/fake-llvm/build/oreslang-no-gc-ir-audit" <<'STUB'
#!/usr/bin/env bash
exit 98
STUB
cat > "$scratch/fake-llvm/scripts/compile-aot.sh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
[[ $# == 2 ]] || exit 64
[[ "${ORESLANG_LLVM_AOT_OPT_LEVEL:-}" == 0 || "${ORESLANG_LLVM_AOT_OPT_LEVEL:-}" == 2 ]] || exit 64
# The test uses a mock binary solely to prove the NIO-required stdout sink.
cat > "$2" <<'GUEST'
#!/usr/bin/env bash
set -euo pipefail
[[ -p /dev/stdout ]] || { echo 'NATIVE_STRING_STDOUT_MUST_BE_PIPE' >&2; exit 97; }
printf 'ATTO_NATS_TOKEN_MATCH_PASS\n'
GUEST
chmod +x "$2"
STUB
chmod +x "$scratch/fake-llvm/build/"* "$scratch/fake-llvm/scripts/compile-aot.sh"
git -C "$scratch/fake-llvm" init -q
git -C "$scratch/fake-llvm" add build scripts
git -C "$scratch/fake-llvm" -c user.name='LLVM runner gate test' -c user.email='test@localhost.invalid' commit -qm 'source-free fixture only'
sha="$(git -C "$scratch/fake-llvm" rev-parse HEAD)"
# Ensure both distinct optimization requests reach the driver and pipe.
ATTO_NATS_LLVM_CHECKOUT="$scratch/fake-llvm" \
ATTO_NATS_LLVM_EXPECTED_SHA="$sha" \
  bash "$root/ci/run-native-llvm-token-match.sh" >"$scratch/receipt" 2>"$scratch/stderr"
test ! -s "$scratch/stderr"
grep -Fxq 'ATTO_NATS_LLVM_O0_NATIVE_GUEST_PIPE_EXECUTION=PASS' "$scratch/receipt"
grep -Fxq 'ATTO_NATS_LLVM_O2_NATIVE_GUEST_PIPE_EXECUTION=PASS' "$scratch/receipt"
grep -Fxq 'ATTO_NATS_REAL_BROKER_EXECUTED=false' "$scratch/receipt"
grep -Fxq 'ATTO_NATS_SPEEDUP_MEASURED=false' "$scratch/receipt"
# Pin mismatch and missing checkout must reject BEFORE any AOT attempt.
if ATTO_NATS_LLVM_CHECKOUT="$scratch/fake-llvm" \
   ATTO_NATS_LLVM_EXPECTED_SHA=0000000000000000000000000000000000000000 \
    bash "$root/ci/run-native-llvm-token-match.sh" >"$scratch/bad.stdout" 2>"$scratch/bad.stderr"; then
  echo 'LLVM_PIN_MISMATCH_ADMITTED' >&2; exit 1
fi
if env -u ATTO_NATS_LLVM_CHECKOUT -u ATTO_NATS_LLVM_EXPECTED_SHA \
     bash "$root/ci/run-native-llvm-token-match.sh" >"$scratch/absent.stdout" 2>"$scratch/absent.stderr"; then
  echo 'UNAUTHORIZED_LLVM_CHECKOUT_ADMITTED' >&2; exit 1
fi
echo 'SOURCE_FREE_LLVM_PIPE_AND_PIN_ADMISSION=PASS'
echo 'REAL_LLVM_COMPILER_EXECUTED=false'
echo 'REAL_ATTO_GUEST_EXECUTED=false'
