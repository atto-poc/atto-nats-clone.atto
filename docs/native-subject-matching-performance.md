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

**Status:** source optimization proposed; compiler and guest execution not yet
demonstrated for this exact edited source; no verified speedup.
