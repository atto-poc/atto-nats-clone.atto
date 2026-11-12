# Half-closed transport session retirement

The Rust adapter is **opaque transport only**. It does not parse NATS frames, authorize CONNECT, route PUB/SUB, or replace Atto actors. Persistent broker state still belongs to `state {}` and `critical` methods in Atto.

## Liveness invariant

A TCP peer may half-close its input while awaiting a final response. The adapter forwards `END_INPUT` and leaves the socket output open for a bounded **session_timeout** grace interval. A compliant guest may send remaining DATA and then CLOSE, which retires the session before that deadline.

If the guest never emits CLOSE, the multiplex accept loop reaps the session once the deadline expires. The adapter physically shuts down its socket, removes the session ID (IDs are never reused), and forwards a mandatory CLOSE to the guest. If that CLOSE cannot be queued, it fails the entire bridge rather than silently leaking guest subscriptions or actor state.

The reaper runs in the existing accept loop, not one timer thread per half-closed connection. It only acts after the END_INPUT was admitted. Ordinary idle read timeout and guest-driven CLOSE still use their existing paths.

## Evidence boundaries

- `cargo test --manifest-path tools/byte-transport/Cargo.toml --all-targets --locked` tests EOF deadline admission, expiry retirement, and ingress-saturation failure without using a broker.
- The GitHub reference-oracle workflow runs Rust formatting/tests/strict Clippy against the exact PR head and verifies the Atto namespace declarations.
- These are **host-adapter tests**, not compiler-backed Atto NIO2 execution or authenticated two-client NATS PUB/SUB. The full P0 gate remains [issue #7](https://github.com/atto-poc/atto-nats-clone.atto/issues/7); Java sealed actor-state lowering remains [compiler issue #2332](https://github.com/ores-truffle-oreslang/oreslang-source.java/issues/2332).
