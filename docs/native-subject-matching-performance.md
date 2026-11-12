# Native Atto subject-matching performance: first optimization

## Repository evidence boundary

AttoNATS is not yet a complete executable NATS broker. The latest stacked
draft subscription index (PR #19) has two slots and intentionally denies all
integer USER mailbox delivery. Its real positive compiler gate is blocked on
upstream sealed-state runtime admission (Java issue #2332). The Rust model and
byte-only adapter are **not** evidence of Atto routing throughput.

This draft changes only the native Atto `subject_matches` helper. The old
implementation called `split_literal(".")` **four times** per match: twice
during subscription/publish validation and twice when comparing token lists.
The revised helper splits each input once (**two** calls per match), validates
published tokens, then checks subscription tokens and wildcard placement as it
compares. No host-language matching shortcut or unauthenticated router
admission is introduced.

The exported `valid_publish_subject` and `valid_subscribe_pattern` APIs
remain unchanged. This optimization does **not** cache already validated
subjects across subscriptions, eliminate String/token allocations, create
a subscription trie, or prove a measured speedup. A future actor-owned
compiled subject index should validate SUB filters once at registration,
validate PUB subjects once at ingress, and route by token path with bounded
generational handles instead of linear subscriber scans.

## Required semantic and compilation gates

- The exact Atto source SHA and guest contract SHA must match the repository
  source-only check. Canonical `use namespace` stays first.
- An authorized, already provisioned Java/GraalVM compiler carrier must
  compile and execute the **actual Atto** joined source, including exact,
  single-token, `*`, terminal `>`, nonterminal `>`, malformed empty
  tokens, forbidden whitespace, and illegal wildcard bytes. The compiler
  JUnit driver cannot be replaced by a Rust test or static grep.
- Preserve `>` one-or-more token semantics. Reject invalid published subjects
  before a terminal-wildcard match can succeed. Fail closed for all malformed
  inputs and preserve NATS subscriber delivery semantics.
- Run under compatible, verified GraalVM and Polyglot versions, with
  fallback-interpreter warnings and zero-step runner outcomes disallowed.

## Benchmark plan after real actor admission is green

Record paired before/after exact source, compiler and binary hashes,
JVM/Native Image mode, CPU/cores, warmup, iterations, and compiler tier.
Run the same authenticated, single-process, independent two-client
PUB/SUB/MSG scenario. Sweep subscriber counts 1/8/64/1024, literal versus
wildcard subscriptions, payloads 64B/4KiB/1MiB, queue-group fanout,
many-to-one and one-to-many traffic, and slow-consumer saturation. Capture
messages/sec, p50/p95/p99 publish-to-deliver latency, bytes allocated per
message, CPU time, GC pauses, and backpressure/drop rates. Validate byte
identical MSG delivery, unsubscribe isolation, generation fencing and bounded
queue behavior. Compare with upstream nats-server only when both paths are
real executing brokers on the same host.

## Executed verification receipts (2026-11-12)

- App source/reference run
  [#43235966188](https://github.com/atto-poc/atto-nats-clone.atto/actions/runs/43235966188)
  succeeded at source commit `e8cf87332fda45b94f386ac42cd2d5d9cdbcdc64`.
  It ran source pins, Atto namespace checks, Rust reference tests, fmt and strict
  Clippy, with actual nonzero executed steps. **Not** Atto performance evidence.
- Existing approved private compiler snapshot was reused without editing the
  `src/main` tree, POM or parser; carrier commit
  `8f3bd5ead44d9d9ca636650fd646d43c54b5cd74` modified only byte-exact
  AttoNATS-owned guest/JUnit files and a pinned workflow.
- Real native Atto JUnit execution: [private carrier run
  #43236453151](https://github.com/voxletra/voxletra-e2e/actions/runs/43236453151)
  **SUCCESS**. The workflow verified official GraalVM CE 25.3.4.1 download
  SHA256, exact compiler subtree, subject blob
  `538a98c2ec79a4d859cd41ac6b85fde9f62e6869`, guest contract blob
  `88bb9f1a578e8b5494df2fd9d459d54e13eb6cb4`, JUnit blob
  `0049e662e127bbe2ee2fe10e8c1b3dc353da2173`, and one JUnit test
  with zero failures/errors/skips and no detected interpreter fallback.
  The positive contract was executed by `Context.eval` with guest-origin
  `ATTO_SUBJECT_MATCH_EXECUTED_PASS` assertion.

**Status:** exact native Atto subject-match correctness gate PASS;
actual throughput/latency/allocations **NOT MEASURED**; no executable full
NATS broker/actor routing or two-client end-to-end throughput claim.
