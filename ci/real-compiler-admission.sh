#!/usr/bin/env bash
# Executable, fail-closed AttoLang Java compiler/guest evidence from a
# trusted, already-accessible source checkout (never cross-org credentials).
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
: "${ATTO_COMPILER_CHECKOUT:?absolute path to pinned oreslang-source.java checkout}"
: "${ATTO_COMPILER_SHA:?40-hex expected upstream source commit}"
: "${ATTO_NATS_SOURCE_SHA:?40-hex expected application source commit}"
: "${ATTO_COMPILER_TREE:?40-hex upstream Git tree expected}"
: "${ATTO_NATS_TREE:?40-hex application Git tree expected}"
compiler="$(cd "${ATTO_COMPILER_CHECKOUT}" && pwd -P)"
if [[ ! "${ATTO_COMPILER_SHA}" =~ ^[[:xdigit:]]{40}$ ||
      ! "${ATTO_NATS_SOURCE_SHA}" =~ ^[[:xdigit:]]{40}$ ||
      ! "${ATTO_COMPILER_TREE}" =~ ^[[:xdigit:]]{40}$ ||
      ! "${ATTO_NATS_TREE}" =~ ^[[:xdigit:]]{40}$ ]]; then
  echo "Invalid exact 40-hex source/tree identity" >&2
  exit 1
fi
test "$(git -C "${compiler}" rev-parse HEAD)" = "${ATTO_COMPILER_SHA}"
test "$(git -C "${compiler}" rev-parse 'HEAD^{tree}')" = "${ATTO_COMPILER_TREE}"
test "$(git -C "${repo}" rev-parse HEAD)" = "${ATTO_NATS_SOURCE_SHA}"
test "$(git -C "${repo}" rev-parse 'HEAD^{tree}')" = "${ATTO_NATS_TREE}"
grep -Fq "${ATTO_COMPILER_SHA}" "${repo}/SOURCE_REF"
command -v mvn >/dev/null || { echo "Maven not available" >&2; exit 1; }
command -v java >/dev/null || { echo "Java not available" >&2; exit 1; }
test -f "${compiler}/pom.xml"
test -f "${repo}/tests/guest/ordinary_guest.atto"
test -f "${repo}/tests/guest/actor_state_critical.atto"
work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT

# Build the real Java frontend from the proven commit. Not --check, not
# source scanning, not a mocked parser. The next two runs are guest processes.
mvn -B -ntp -f "${compiler}/pom.xml" -DskipTests package

# Do NOT accept a success exit alone. The ordinary source must really print.
(
 cd "${compiler}"
 mvn -B -ntp -q exec:java -Dexec.args="${repo}/tests/guest/ordinary_guest.atto"
) > "${work}/ordinary.stdout" 2> "${work}/ordinary.stderr" || {
  cat "${work}/ordinary.stderr" >&2
  echo "ATTO_ORDINARY_GUEST_EXECUTED=false" >&2
  exit 1
}
grep -Fxq 'ATTO_GUEST_EXECUTED:ordinary-main' "${work}/ordinary.stdout" || {
  cat "${work}/ordinary.stdout" >&2
  echo "ATTO_ORDINARY_GUEST_EXECUTED=false" >&2
  exit 1
}
echo "ATTO_ORDINARY_GUEST_EXECUTED=true"

# This is the required actor turn and critical-write/read proof. Current
# upstream parser is expected to reject the declaration: that is a FAIL,
# never a skip or evidence for state critical lowering.
(
 cd "${compiler}"
 mvn -B -ntp -q exec:java -Dexec.args="${repo}/tests/guest/actor_state_critical.atto"
) > "${work}/actor.stdout" 2> "${work}/actor.stderr" || {
  cat "${work}/actor.stderr" >&2
  echo "ATTO_STATE_CRITICAL_GUEST_EXECUTED=false" >&2
  exit 1
}
grep -Fxq 'ATTO_GUEST_EXECUTED:state-critical' "${work}/actor.stdout" || {
  cat "${work}/actor.stdout" >&2
  echo "ATTO_STATE_CRITICAL_GUEST_EXECUTED=false" >&2
  exit 1
}
echo "ATTO_STATE_CRITICAL_GUEST_EXECUTED=true"
echo "ATTO_COMPILER_SOURCE_SHA=${ATTO_COMPILER_SHA}"
echo "ATTO_COMPILER_TREE=${ATTO_COMPILER_TREE}"
echo "ATTO_NATS_SOURCE_SHA=${ATTO_NATS_SOURCE_SHA}"
echo "ATTO_NATS_TREE=${ATTO_NATS_TREE}"
