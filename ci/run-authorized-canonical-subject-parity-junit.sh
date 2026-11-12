#!/usr/bin/env bash
# Two-file canonical AttoNATS validator proof with the real Java/Graal
# compiler on an explicitly authorized, already-present local checkout.
# Never clone, export or mirror the private compiler to another organization.
set -euo pipefail
umask 077
[[ "${ATTO_AUTHORIZED_LOCAL_COMPILER_EXECUTION:-}" == true ]] || {
  echo 'LOCAL_COMPILER_EXECUTION_NOT_AUTHORIZED' >&2; exit 2;
}
: "${ATTO_COMPILER_CHECKOUT:?authorized absolute path to preexisting compiler}"
: "${ATTO_COMPILER_SHA:?exact 40-hex commit}"
: "${ATTO_COMPILER_TREE:?exact 40-hex root tree}"
: "${ATTO_NATS_SOURCE_SHA:?exact 40-hex app head}"
: "${ATTO_NATS_TREE:?exact 40-hex app root tree}"
for name in ATTO_COMPILER_SHA ATTO_COMPILER_TREE ATTO_NATS_SOURCE_SHA ATTO_NATS_TREE; do
  value="${!name}"
  [[ "$value" =~ ^[0-9a-f]{40}$ ]] || { echo "INVALID_SOURCE_PIN=$name" >&2; exit 2; }
done
[[ "$ATTO_COMPILER_CHECKOUT" == /* && ! -L "$ATTO_COMPILER_CHECKOUT" ]] || {
  echo 'COMPILER_CHECKOUT_NOT_ABSOLUTE_OR_SYMLINK' >&2; exit 2;
}
root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
compiler="$(cd -- "$ATTO_COMPILER_CHECKOUT" && pwd -P)"
[[ "$root" != "$compiler" ]] || { echo 'COMPILER_CHECKOUT_ALIASES_APP' >&2; exit 2; }
[[ "$(git -C "$compiler" rev-parse HEAD)" == "$ATTO_COMPILER_SHA" ]]
[[ "$(git -C "$compiler" rev-parse HEAD^{tree})" == "$ATTO_COMPILER_TREE" ]]
[[ "$(git -C "$root" rev-parse HEAD)" == "$ATTO_NATS_SOURCE_SHA" ]]
[[ "$(git -C "$root" rev-parse HEAD^{tree})" == "$ATTO_NATS_TREE" ]]
bash "$root/ci/check-canonical-subject-parity-blobs.sh"
sources=(src/core/subjects.atto tests/guest/native_subjects_guest.atto
         tests/compiler/AttoNatsCanonicalSubjectsParityGuestTest.java
         ci/check-canonical-subject-parity-blobs.sh
         ci/run-authorized-canonical-subject-parity-junit.sh)
for path in "${sources[@]}"; do
  [[ "$(git -C "$root" hash-object "$root/$path")" ==
     "$(git -C "$root" rev-parse "HEAD:$path")" ]] || {
    echo "NONEXACT_PARITY_SOURCE=$path" >&2; exit 2;
  }
done
command -v java >/dev/null
command -v mvn >/dev/null
version="$(java -version 2>&1)"
grep -Eq 'version "25([.+"]|$)' <<<"$version"
grep -Eiq 'GraalVM' <<<"$version"
scratch="$(mktemp -d)"
cleanup() {
  git -C "$compiler" worktree remove --force "$scratch/compiler" >/dev/null 2>&1 || true
  rm -rf -- "$scratch"
}
trap cleanup EXIT
git -C "$compiler" worktree add --detach "$scratch/compiler" "$ATTO_COMPILER_SHA" >/dev/null
[[ "$(git -C "$scratch/compiler" rev-parse HEAD)" == "$ATTO_COMPILER_SHA" ]]
[[ "$(git -C "$scratch/compiler" rev-parse HEAD^{tree})" == "$ATTO_COMPILER_TREE" ]]
mkdir -p "$scratch/compiler/guest/atto-nats"
cp "$root/src/core/subjects.atto" "$scratch/compiler/guest/atto-nats/subjects.atto"
cp "$root/tests/guest/native_subjects_guest.atto" "$scratch/compiler/guest/atto-nats/native_subjects_guest.atto"
cp "$root/tests/compiler/AttoNatsCanonicalSubjectsParityGuestTest.java" \
    "$scratch/compiler/src/test/java/dev/oreslang/AttoNatsCanonicalSubjectsParityGuestTest.java"
for mapping in \
 "src/core/subjects.atto:guest/atto-nats/subjects.atto" \
 "tests/guest/native_subjects_guest.atto:guest/atto-nats/native_subjects_guest.atto" \
 "tests/compiler/AttoNatsCanonicalSubjectsParityGuestTest.java:src/test/java/dev/oreslang/AttoNatsCanonicalSubjectsParityGuestTest.java"; do
  before="${mapping%%:*}"; after="${mapping#*:}"
  [[ "$(git hash-object "$root/$before")" == "$(git hash-object "$scratch/compiler/$after")" ]]
done
(
  cd "$scratch/compiler"
  mvn -B -ntp '-P!native-thread-unix' \
    '-Dtest=AttoNatsCanonicalSubjectsParityGuestTest' \
    '-Dsurefire.failIfNoSpecifiedTests=true' '-DfailIfNoTests=true' test
)
report="$scratch/compiler/target/surefire-reports/TEST-dev.oreslang.AttoNatsCanonicalSubjectsParityGuestTest.xml"
[[ -s "$report" ]] || { echo 'JAVA_GRAAL_PARITY_REPORT_MISSING' >&2; exit 1; }
suite="$(grep -m1 '<testsuite ' "$report")"
for key in skipped errors failures; do
  grep -Fq "${key}=\"0\"" <<<"$suite" || { echo "JAVA_GRAAL_PARITY_NONZERO_$key" >&2; exit 1; }
done
if ! grep -Eq 'tests="[1-9][0-9]*"' <<<"$suite"; then
  echo 'JAVA_GRAAL_PARITY_ZERO_TESTS' >&2; exit 1;
fi
echo 'JAVA_GRAAL_CANONICAL_ATTO_NATS_SUBJECTS=PASS'
echo "ATTO_COMPILER_SOURCE_SHA=$ATTO_COMPILER_SHA"
echo "ATTO_COMPILER_SOURCE_TREE=$ATTO_COMPILER_TREE"
echo "ATTO_NATS_SOURCE_SHA=$ATTO_NATS_SOURCE_SHA"
echo "ATTO_NATS_SOURCE_TREE=$ATTO_NATS_TREE"
echo 'ATTO_NATS_PARITY_WITH_LLVM_NOT_ATTESTED_BY_THIS_SINGLE_BACKEND=true'
