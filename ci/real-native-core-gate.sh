#!/usr/bin/env bash
# Fail-closed, REAL native Atto guest gate; no Rust/Java router substitution.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd -P)"
: "$ATTO_COMPILER_CHECKOUT" "$ATTO_COMPILER_SHA" "$ATTO_COMPILER_TREE"
: "$ATTO_NATS_SOURCE_SHA" "$ATTO_NATS_SOURCE_TREE" "$ATTO_NATS_NATIVE_BLOB" "$ATTO_JDK"
for value in "$ATTO_COMPILER_SHA" "$ATTO_COMPILER_TREE" "$ATTO_NATS_SOURCE_SHA" \
             "$ATTO_NATS_SOURCE_TREE" "$ATTO_NATS_NATIVE_BLOB"; do
  [[ "$value" =~ ^[[:xdigit:]]{40}$ ]] || { echo "Invalid pinned Git SHA" >&2; exit 2; }
done
compiler="$(cd "$ATTO_COMPILER_CHECKOUT" && pwd -P)"
test -f "$compiler/pom.xml"
test -f "$repo/src/native_core_server.atto"
test "$(git -C "$compiler" rev-parse HEAD)" = "$ATTO_COMPILER_SHA"
test "$(git -C "$compiler" rev-parse 'HEAD^{tree}')" = "$ATTO_COMPILER_TREE"
test "$(git -C "$repo" rev-parse HEAD)" = "$ATTO_NATS_SOURCE_SHA"
test "$(git -C "$repo" rev-parse 'HEAD^{tree}')" = "$ATTO_NATS_SOURCE_TREE"
test "$(git -C "$repo" hash-object src/native_core_server.atto)" = "$ATTO_NATS_NATIVE_BLOB"
test -z "$(git -C "$repo" status --porcelain -- src/native_core_server.atto)"
test -z "$(git -C "$compiler" status --porcelain -- src/main/java pom.xml)"
command -v cargo >/dev/null
command -v mvn >/dev/null
command -v setsid >/dev/null
test -x "$ATTO_JDK/bin/java"
mvn -B -ntp -f "$compiler/pom.xml" -DskipTests package
cargo build --manifest-path "$repo/tools/tcp-interop/Cargo.toml" \
  --locked --bin atto-nats-tcp-interop
client="$repo/tools/tcp-interop/target/debug/atto-nats-tcp-interop"
log="$(mktemp)"
pid=""
cleanup() {
  if [[ -n "$pid" ]]; then
    kill -- "-$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -f "$log"
}
trap cleanup EXIT INT TERM
setsid bash "$repo/scripts/run-native-core-server.sh" "$compiler" >"$log" 2>&1 &
pid="$!"
ready=false
for _ in $(seq 1 60); do
  if ! kill -0 "$pid" 2>/dev/null; then
    cat "$log" >&2
    echo 'ATTO_NATIVE_GUEST=FAILED_BEFORE_READINESS' >&2
    exit 1
  fi
  if grep -Fq 'ATTO_NATIVE_NATS_EXPERIMENTAL=127.0.0.1:4222' "$log"; then
    ready=true
    break
  fi
  sleep 0.25
done
if [[ "$ready" != true ]]; then
  cat "$log" >&2
  echo 'ATTO_NATIVE_GUEST=NO_EXECUTED_READINESS' >&2
  exit 1
fi
"$client" 127.0.0.1:4222
"$client" 127.0.0.1:4222 --two-clients
"$client" 127.0.0.1:4222 --slow-consumer
kill -0 "$pid"
echo 'ATTO_NATIVE_GUEST=EXECUTED'
echo 'ATTO_NATS_SINGLE_TWO_CLIENT_AND_SLOW_CONSUMER_GATE=PASS'
echo "ATTO_COMPILER_SHA=$ATTO_COMPILER_SHA"
echo "ATTO_APPLICATION_SHA=$ATTO_NATS_SOURCE_SHA"
echo "ATTO_APPLICATION_TREE=$ATTO_NATS_SOURCE_TREE"
echo "ATTO_NATIVE_GUEST_BLOB=$ATTO_NATS_NATIVE_BLOB"
echo 'EVIDENCE_SCOPE=JAVA_TRUFFLE_CORE_NATS_DIRECT_ROUTING_ONLY'
echo 'UNTESTED=LLVM_DOTNET_QUEUE_GROUPS_AUTH_TLS_JETSTREAM_SLOW_CLIENT_FAIRNESS'
