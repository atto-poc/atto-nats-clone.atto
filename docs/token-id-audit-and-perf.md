# AttoNATS token-ID matcher audit and performance methodology (2026-11-12)

## Scope and threat model

This change **does not deploy or authorize a Core NATS broker**.
Canonical native Atto source is `src/core/token_id_subjects.atto`,
stacked on PR #23. A bare integer is never a connection, tenant, policy,
intern-table, subscription, router-generation, or send capability.

The subject matcher handles **at most three already-interned dot tokens**.
Callers must *before* matching check ingress byte budgets, token validity,
`*` / terminal `>` placement, intern-table and tenant identity, ACLs,
policy epoch, and authenticated connection incarnation. After a candidate
match they must recheck current subscription status, router generation,
policy epoch, mailbox capacity and consumer backpressure **at enqueue**.
A cached candidate or snapshot cannot authorize future delivery. No
`state{}` lowering, `critical` admission, live PUB/SUB/MSG or JetStream is
established by the scalar helper.

### Audit findings and hardening

- The existing exhaustive 1,166,400-case Rust test covered a small
  **32-bit** signed input type while the LLVM guest uses signed **64-bit**
  integers. The independent mirror is now signed i64, with an additional
  deterministic 200,000-case wide-range adversarial contract test.
- The canonical source already rejects nonzero inactive padding and unknown
  wildcard codes; tests now explicitly compare with an intentionally
  unsafe noncanonical-padding mutation. These are Rust **model** checks,
  not mutation tests of executed Atto machine code.
- Positive IDs are syntax checks only. Identical numeric IDs from distinct
  tenant/intern tables must never authorize cross-account matching.
- A `>` wildcard consumes one or more remaining tokens, `*` exactly
  one; invalid lengths, zero/negative publish IDs, malformed wildcard
  patterns, and hidden trailing values all fail closed.
- Source pinning and default-deny local LLVM compiler admission remain
  mandatory. Never accept `steps=null` or zero admitted CI steps as proof.
- This constant-width function uses no per-call allocation, but has only a
  **3-token limit**. It cannot be a production NATS matcher for longer
  subjects without a separately reviewed bounded vector implementation.

## Performance experiment: synthetic RUST reference only

Command:

```sh
cargo run --manifest-path tools/reference/Cargo.toml --example bench_token_ids --release --locked
```

The CI job prints Git commit/tree, rustc version, OS/kernel, and core count.
It runs a fixed synthetic corpus of exact, `*`, `>`, length mismatches,
and misses at subscription counts **1, 8, 64 and 1024**. For each case
the benchmark first asserts equivalent matching results for the existing
Rust string-validation/split oracle and the cached scalar-token Rust mirror.

Each mode uses at least 250,000 actual candidate comparisons per trial,
five independent timed trials, black-boxed input/output, and reports median
ns per candidate. Setup (prevalidated/interned strings and ID vectors)
is outside the timed loop for both algorithms. **This is an illustrative
steady-state lookup comparison only.** In particular, the faster cached
representation amortizes one-time token validation and interning, which
are excluded; it is not an end-to-end apples-to-apples NATS broker rate.

These timings reflect only compiled **Rust** on a shared ephemeral Actions
runner; no Java/GraalVM, native LLVM Atto, authenticated routing,
serialization, mailbox, I/O or official NATS client work is measured.
Neither ratios nor absolute numbers should be used as an Atto throughput
claim, a production sizing estimate, or a regression gate. Compare native
Atto O0/O2 with *actual runtime-variable guest inputs*, pinned compiler,
binary hashes, CPU details, repeated medians and total executed operations
before claiming native compiler performance; use an executable
authenticated two-client broker before claiming NATS msg/sec.

## Release status

- Native Atto compiler/microbenchmark at the **new head**: NOT_EXECUTED.
- Rust reference exhaustive, wide-range, mutation and perf CI:
  run results must be linked on the PR; source commit is not itself proof.
- Native sealed state/`critical`, official-client broker, JetStream: BLOCKED.
