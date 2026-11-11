#!/usr/bin/env bash
# Manual fail-closed integration gate. Requires a prebuilt, independently
# attested actual Atto guest executable that speaks the byte-multiplex ABI.
# This script never substitutes the Rust echo fixtures for the guest.
set -euo pipefail
: "${ATTO_GUEST_BINARY:?absolute path to real Atto broker guest executable}"
: "${ATTO_GUEST_SHA256:?64-hex SHA-256 of that executable}"
: "${ATTO_COMPILER_SOURCE_SHA:?40-hex compiler source commit}"
: "${ATTO_APPLICATION_HEAD_SHA:?40-hex AttoNATS exact source commit}"
: "${ATTO_NATS_PROVENANCE_RECEIPT:?independently verified real Atto guest provenance receipt}"

cd "$(dirname "$0")/.."

if [[ ! "${ATTO_APPLICATION_HEAD_SHA}" =~ ^[[:xdigit:]]{40}$ ]]; then
  echo "Invalid exact AttoNATS head SHA" >&2
  exit 1
fi

actual_head="$(git rev-parse HEAD)"
if [[ "${actual_head}" != "${ATTO_APPLICATION_HEAD_SHA}" ]]; then
  echo "Wrong AttoNATS checkout head: ${actual_head}" >&2
  exit 1
fi

if [[ ! -f "${ATTO_GUEST_BINARY}" || -L "${ATTO_GUEST_BINARY}" ]]; then
  echo "Guest executable missing or symlinked" >&2
  exit 1
fi
if [[ ! -f "${ATTO_NATS_PROVENANCE_RECEIPT}" || -L "${ATTO_NATS_PROVENANCE_RECEIPT}" ]]; then
  echo "Externally verified provenance receipt required" >&2
  exit 1
fi
# A text receipt is NOT a cryptographic verifier. Validate its signer/job,
# exact source commit/tree and binary digest independently before invoking
# this script, and reject untrusted/self-asserted provenance.
for expected in "${ATTO_GUEST_SHA256}" "${ATTO_COMPILER_SOURCE_SHA}" "${ATTO_APPLICATION_HEAD_SHA}"; do
  if ! grep -Fq -- "${expected}" "${ATTO_NATS_PROVENANCE_RECEIPT}"; then
    echo "Provenance receipt does not identify the exact guest inputs" >&2
    exit 1
  fi
done
if ! command -v setsid >/dev/null || ! command -v sha256sum >/dev/null; then
  echo "Linux setsid and sha256sum required for process-group cleanup" >&2
  exit 1
fi

cargo build --manifest-path tools/byte-transport/Cargo.toml --locked --bin atto-nats-byte-transport
cargo build --manifest-path tools/tcp-interop/Cargo.toml --locked --bin atto-nats-tcp-interop

host="./tools/byte-transport/target/debug/atto-nats-byte-transport"
client="./tools/tcp-interop/target/debug/atto-nats-tcp-interop"
logfile="$(mktemp)"
host_pid=""
cleanup() {
  if [[ -n "${host_pid}" ]]; then
    kill -- "-${host_pid}" 2>/dev/null || true
    wait "${host_pid}" 2>/dev/null || true
  fi
  rm -f "${logfile}"
}
trap cleanup EXIT INT TERM

# Sessions are loopback only. The adapter is not the NATS server.
setsid "${host}" 127.0.0.1:4222 "${ATTO_GUEST_BINARY}" \
  "${ATTO_GUEST_SHA256}" "${ATTO_COMPILER_SOURCE_SHA}" >"${logfile}" 2>&1 &
host_pid="$!"

ready=false
for _ in $(seq 1 30); do
  if ! kill -0 "${host_pid}" 2>/dev/null; then
    cat "${logfile}" >&2
    exit 1
  fi
  if grep -q 'ATTO_HOST_BYTE_MULTIPLEX_READY=' "${logfile}"; then
    ready=true
    break
  fi
  sleep 0.2
done
if [[ "${ready}" != true ]]; then
  echo "Host transport did not become ready" >&2
  cat "${logfile}" >&2
  exit 1
fi

"${client}" 127.0.0.1:4222
"${client}" 127.0.0.1:4222 --two-clients

# Host transport readiness and client bytes alone cannot prove Atto
# provenance. Retain independent compiler/build receipts and guest turn
# completion in the exact-head CI evidence bundle.
echo "ATTO_NATS_SINGLE_AND_TWO_CLIENT_WIRE_TESTS=PASSED"
echo "ATTO_NATS_SOURCE_SHA=${actual_head}"
echo "ATTO_COMPILER_SOURCE_SHA=${ATTO_COMPILER_SOURCE_SHA}"
