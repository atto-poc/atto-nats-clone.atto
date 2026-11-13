#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
count="${1:-5000}"
[[ "$count" =~ ^[0-9]+$ ]] && (( count >= 1 && count <= 100000 )) || {
  echo "iterations must be 1..100000" >&2; exit 2;
}
command -v javac >/dev/null && command -v java >/dev/null || {
  echo "JDK 21+ required for independent Java reference" >&2; exit 69;
}
build="$(mktemp -d)"
trap 'rm -rf "$build"' EXIT
javac --release 21 -d "$build" "$root/reference/java/NatsRouterReference.java"
cargo build --manifest-path "$root/tools/reference/Cargo.toml" --locked --release --bin bench_router
rust_result="$("$root/tools/reference/target/release/bench_router" "$count")"
java_result="$(java -cp "$build" NatsRouterReference "$count")"
printf '%s\n%s\n' "$rust_result" "$java_result"
extract() { printf '%s\n' "$1" | tr ' ' '\n' | grep "^$2=" | cut -d= -f2-; }
for field in MESSAGES DELIVERIES CHECKSUM; do
  expected="$(extract "$rust_result" "$field")"
  actual="$(extract "$java_result" "$field")"
  [[ -n "$expected" && "$expected" == "$actual" ]] || {
    echo "RUST_JAVA_ROUTER_PARITY=FAIL field=$field rust=$expected java=$actual" >&2; exit 1;
  }
done
echo "RUST_JAVA_ROUTER_PARITY=PASS SCOPE=MODEL_ONLY ATTO_GUEST=NOT_EXECUTED"
