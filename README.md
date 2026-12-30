# AttoNATS

## Native AttoLang NATS core server, 2026-11-13 (current)

`src/server.atto` is a NATS core server written entirely in AttoLang:

- protocol parsing, subject wildcards, queue groups, request-reply and `MSG` encoding are all AttoLang code;
- one router task owns all subscriptions;
- each connection is split into a reader task and a coalescing writer task.

It passes **31/31** black-box checks in `tools/nats-conformance`, the same checks the official `nats-server` passes. Throughput on the Java backend is far below the 70% target (about 0.4% for fan-out, about 17% for request-reply round trips). LLVM and .NET cannot compile it yet. Evidence, commands and causes: [docs/NATIVE_ATTO_SERVER_2026_11_13.md](docs/NATIVE_ATTO_SERVER_2026_11_13.md).

The older sections below describe the earlier staged design; its Rust reference oracle is not part of the native server.

AttoLang-first, single-repository implementation of a NATS Core + JetStream-compatible broker.

**Current status:** implementation foundation. Not production ready, not yet certified protocol-compatible, and not yet compiler/guest-verified. This is not an upstream NATS distribution.

The full project — application `.atto` source, Rust-only independent test oracle, integration fixtures, tests, CI, deployment, benchmarks and architecture — lives in this repository. The compiler is a pinned upstream dependency from [ores-truffle-oreslang](https://github.com/ores-truffle-oreslang).

## Architectural rules

- All mutable broker/consumer/stream/cluster state lives inside actor `state { ... }`.
- A **non-suspending critical method** is the only mutation entrypoint; read-only snapshots do not escape borrows.
- Absolutely no `await`, blocking filesystem call or network call while a critical state loan is held.
- Actor turns own ordering; async tasks own network/disk/replication I/O; all mailboxes and in-flight tasks are bounded.
- Core publish/subscribe is transient. JetStream PubAck means the configured durability/replication commit gate has passed.
- A stream has one authoritative sequence order. Shards/partitions are separate streams with explicit mapping.
- Never acknowledge a replicated append without quorum. Reject stale terms and generations.
- Host adapters carry bytes and capabilities only; protocol and broker semantics belong in `.atto`.
- No Python. Independent Rust and Java reference tooling is isolated from native Atto broker code.
- Source-only tests are NOT evidence of compiler, guest, AOT or clustered runtime behavior.

## Repository map

`src/` — AttoLang actor-oriented implementation foundation and interfaces.
`tools/reference/` — independent Rust parser, subject, WAL, routing model **and a new standalone Core NATS TCP reference server** (`core_reference_server`); neither is an Atto guest.
`tools/byte-transport/` — one-process, multi-session **opaque** TCP/stdio host adapter, no NATS logic.
`tools/tcp-interop/` — Rust wire acceptance clients (single and two-client modes).
`tools/guest-gate/` — executable guest admission and SHA-256 receipt checker.
`tests/` — protocol fixtures and negative/fault acceptance requirements.
`docs/` — protocol boundaries, architecture, durability, roadmap and exact-head evidence criteria.
`deploy/` — example single-node and 3-node configuration (not publicly deployable by default).
`.github/workflows/` — runnable Rust-only checks and separately gated guest checks.

## Independent reference baselines (NOT native Atto)

```sh
cargo test --manifest-path tools/reference/Cargo.toml --locked --all-targets
cargo run --release --manifest-path tools/reference/Cargo.toml --bin core_reference_server -- 127.0.0.1:4222
bash ci/reference-router-benchmark.sh 5000
```

The Rust Core TCP reference is loopback-only, volatile and unauthenticated, with bounded admission and queues. Java currently implements only the independent routing model, not a TCP broker. The real two-client Rust integration tests run against the Rust reference executable and do **not** prove actual Atto guest behavior. The Java-versus-Rust routing workload is model-only, not network throughput.

## Working sequence

1. Execute the upstream real compiler against `src/` and fix all language compatibility issues **while retaining** `state{}` and `critical`.
2. Build a real guest executable implementing the binary **multiplexed stdin/stdout** envelope and Atto actor-owned NATS connection routing; the Rust transport moves opaque bytes only. The upstream runtime still lacks a demonstrated native raw-byte server socket.
3. Pass Rust single-client and **two independent client** NATS wire probes against the actual Atto guest. Then run official NATS clients for wildcards, queue groups, and request/reply.
4. Implement file-backed WAL/recovery, JetStream API services, durable consumer ACK and redelivery semantics.
5. Implement a real three-node Raft quorum, placement/shard migration and crash/chaos tests.
6. Add hardened auth/TLS/accounts, budgets, monitoring, release and stress/soak evidence.

See [docs/roadmap.md](docs/roadmap.md) for the precise acceptance gates.

<!-- atto-poc-roadmap-v1 -->
## Implementation roadmap

Proposed work, not verified functionality. Preserve existing evidence and holds.

**First executable demo:** Publish to wildcard subscribers and resolve a request/reply with timeout.

### Architecture
- subject matcher
- subscription registry
- request/reply router
- bounded transport

Use typed operations, explicit state ownership, bounded queues and replaceable I/O adapters.

### Milestones
1. Define state, operations, errors, package entry point and deterministic reference fixture.
2. Implement the components above and compare the demo against the reference.
3. Add applicable concurrency, cancellation, backpressure, resource bounds and negative tests.
4. Add applicable persistence and networking; exercise interruption, duplication and recovery.
5. Check domain invariants through property tests and bounded model checking or SMT where appropriate; record assumptions and counterexamples.
6. Qualify real guest execution and benchmark throughput, p50/p95/p99 latency, peak memory and allocations on pinned workloads.

### Acceptance
- Correct subject matching and isolation of slow subscribers.
- Distinguish planned, implemented, executed, host-only, unsupported and NOT_EXECUTED; zero-step CI is not evidence.
- Test applicable Java, Rust, LLVM, Forge, Cranelift, .NET, WASM and JS independently. AOT/zero guest GC are targets where supported; pin source/compiler SHAs and runner receipts.
- Keep reproducible fixtures and report compiler/runtime/library gaps upstream.

Layout: `src/` domain/adapters, `tests/` fixtures, `formal/` models, `bench/` workloads, `docs/` evidence. See [spec](https://github.com/atto-lang/atto-spec) and [POC conformance](https://github.com/atto-poc/atto-poc-conformance).
<!-- /atto-poc-roadmap-v1 -->

<!-- atto-poc-implementation-v2 -->
## Detailed implementation design (proposed)

**Components:** Subject trie, subscription registry, connection actor, bounded output buffer. Use explicit owners and bounded typed messages.

### Algorithm and implementation order
Implement exact subjects then wildcard subscriptions and request/reply inboxes. Use state { } and critical self.handle_state loans, no suspension inside critical methods; reserve/await/commit with epoch validation. Loopback default until authentication, TLS and tenant limits are verified. Core best-effort and durable streams are separate modes.

### Executable acceptance workload
Run pinned client pub/sub with three subscribers; test wildcard matching, disconnect slow consumer and check healthy consumers remain responsive.

### Formal obligations
Match oracle equivalence, per-publisher order and bounded queues; model reserve/commit epoch fencing. Record model scope, assumptions and counterexamples; model-only evidence is not guest evidence.

### Performance experiment
Fanout throughput, p99 delivery, queue memory. Pin workload and source/compiler SHAs; record actual runner, allocation and peak memory.

### Delivery gates
1. Deterministic Atto fixture and independent oracle with negative cases.
2. Real guest integration, bounded-resource and interruption tests.
3. Formal checks and applicable backend parity; AOT and zero-guest-GC require measured evidence. Zero-step CI is NOT_EXECUTED.
<!-- /atto-poc-implementation-v2 -->
