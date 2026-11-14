#!/usr/bin/env bash
# REAL compiler-backed sealed actor state-loan admission, fail closed.
# This is not part of model-only CI; it must not be replaced with a Rust
# simulation, a source scanner, or a synthetic stdout marker.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd -P)"
: "${ATTO_COMPILER_CHECKOUT:?absolute path to pinned Java compiler checkout}"
: "${ATTO_COMPILER_SHA:?expected exact compiler commit SHA}"
: "${ATTO_COMPILER_TREE:?expected exact compiler Git tree SHA}"
: "${ATTO_NATS_SOURCE_SHA:?expected exact NATS source commit SHA}"
: "${ATTO_NATS_SOURCE_TREE:?expected exact NATS Git tree SHA}"
for sha in "$ATTO_COMPILER_SHA" "$ATTO_COMPILER_TREE" \
           "$ATTO_NATS_SOURCE_SHA" "$ATTO_NATS_SOURCE_TREE"; do
  [[ "$sha" =~ ^[[:xdigit:]]{40}$ ]] || { echo "invalid 40-digit Git SHA" >&2; exit 2; }
done
compiler="$(cd "$ATTO_COMPILER_CHECKOUT" && pwd -P)"
test "$(git -C "$compiler" rev-parse HEAD)" = "$ATTO_COMPILER_SHA"
test "$(git -C "$compiler" rev-parse 'HEAD^{tree}')" = "$ATTO_COMPILER_TREE"
test "$(git -C "$repo" rev-parse HEAD)" = "$ATTO_NATS_SOURCE_SHA"
test "$(git -C "$repo" rev-parse 'HEAD^{tree}')" = "$ATTO_NATS_SOURCE_TREE"
test -z "$(git -C "$repo" status --porcelain -- tests/guest/sealed_router_lifecycle.atto tests/guest/negative/suspended_router_state_loan.atto)"
command -v mvn >/dev/null || { echo "real Maven compiler unavailable" >&2; exit 69; }
test -f "$compiler/pom.xml"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mvn -B -ntp -f "$compiler/pom.xml" -DskipTests package
(
  cd "$compiler"
  mvn -B -ntp -q exec:java -Dexec.args="$repo/tests/guest/sealed_router_lifecycle.atto"
) > "$work/positive.stdout" 2> "$work/positive.stderr" || {
  cat "$work/positive.stderr" >&2
  echo "SEALED_ROUTER_REAL_ACTOR_EXECUTED=false" >&2
  exit 1
}
test "$(grep -Fxc 'ATTO_SEALED_ROUTER_ACCEPTED' "$work/positive.stdout")" = 1 || {
  cat "$work/positive.stdout" >&2
  echo "missing exact positive actor-turn marker" >&2
  exit 1
}
test "$(grep -Fxc 'ATTO_SEALED_ROUTER_STALE_REJECTED' "$work/positive.stdout")" = 1 || {
  cat "$work/positive.stdout" >&2
  echo "missing exact stale-epoch rejection marker" >&2
  exit 1
}
if (
  cd "$compiler"
  mvn -B -ntp -q exec:java -Dexec.args="$repo/tests/guest/negative/suspended_router_state_loan.atto"
) > "$work/negative.stdout" 2> "$work/negative.stderr"; then
  echo "ILLEGAL_AWAIT_STATE_LOAN_ACCEPTED=true" >&2
  exit 1
fi
# Reject generic 'state lowering unsupported', parser errors and missing
# toolchains as false passes. The compiler must name the actual await/loan
# violation; expand this only to match a documented stable real diagnostic.
if ! grep -Eiq 'state.+(loan|borrow).+(await|suspend)|((await|suspend).+(state|critical).+(loan|borrow))|critical.+await' "$work/negative.stderr"; then
  echo "No proved state-loan-across-await diagnostic" >&2
  cat "$work/negative.stderr" >&2
  exit 1
fi
echo "SEALED_ROUTER_REAL_ACTOR_EXECUTED=true"
echo "SEALED_ROUTER_STALE_GENERATION_FENCED=true"
echo "SEALED_ROUTER_SUSPENDED_MUTABLE_STATE_LOAN_REJECTED=true"
echo "COMPILER_SHA=$ATTO_COMPILER_SHA"
echo "APPLICATION_SHA=$ATTO_NATS_SOURCE_SHA"
