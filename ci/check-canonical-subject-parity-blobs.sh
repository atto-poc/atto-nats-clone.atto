#!/usr/bin/env bash
# SOURCE-FREE exact blob pin. It does not execute a Java or LLVM compiler.
set -euo pipefail
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
verify() {
  local file="$1" hash="$2"
  [[ "$(git -C "$root" hash-object "$root/$file")" == "$hash" ]] || {
    echo "ATTO_NATS_PARITY_BLOB_CONTENT_MISMATCH=$file" >&2; exit 1;
  }
  [[ "$(git -C "$root" rev-parse "HEAD:$file")" == "$hash" ]] || {
    echo "ATTO_NATS_PARITY_COMMIT_BLOB_MISMATCH=$file" >&2; exit 1;
  }
}
verify src/core/subjects.atto 538a98c2ec79a4d859cd41ac6b85fde9f62e6869
verify tests/guest/native_subjects_guest.atto 36a1945e5d100225f36d46728157414e55eea0b3
verify tests/compiler/AttoNatsCanonicalSubjectsParityGuestTest.java 13b46a98128362e779850787a7c23c55e3a9e844
[[ "$(head -n 1 "$root/src/core/subjects.atto")" == 'use namespace core;' ]]
[[ "$(head -n 1 "$root/tests/guest/native_subjects_guest.atto")" == 'use namespace guest;' ]]
grep -Fq 'ATTO_NATS_CANONICAL_SUBJECTS_LLVM_NATIVE_PASS' "$root/tests/guest/native_subjects_guest.atto"
grep -Fq 'OresCompiler.parseAndTypeCheck(joined)' "$root/tests/compiler/AttoNatsCanonicalSubjectsParityGuestTest.java"
grep -Fq 'ctx.eval(Source.newBuilder(' "$root/tests/compiler/AttoNatsCanonicalSubjectsParityGuestTest.java"
bash -n "$root/ci/run-authorized-canonical-subject-parity-junit.sh"
echo 'ATTO_NATS_CANONICAL_SUBJECT_GUEST_BLOB=36a1945e5d100225f36d46728157414e55eea0b3'
echo 'ATTO_NATS_CANONICAL_SUBJECTS_BLOB=538a98c2ec79a4d859cd41ac6b85fde9f62e6869'
echo 'ATTO_NATS_PARITY_SOURCE_ONLY_VERIFICATION=PASS'
echo 'ACTUAL_JAVA_COMPILER_EXECUTED=false'
echo 'ACTUAL_LLVM_COMPILER_EXECUTED=false'
