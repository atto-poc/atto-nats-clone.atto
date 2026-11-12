# P0 AttoNATS pretokenized matching: Java/GraalVM and native LLVM AOT

## Exact implementation scope

`src/core/pretokenized_subjects.atto` is a native Atto class for comparing
previously validated dot-separated subject token arrays. Each input is prepared
once, not re-split per candidate. The pure, synchronous
`NatsSubjectTokens.matches_prevalidated()` method uses checked array
`size/get`, immutable String content equality and the NATS * / terminal >
rules. For a pre-tokenized subject path, comparing to one pre-tokenized
subscription costs O(filter token count), not O(input byte length) re-tokenization
on each subscriber. This is an algorithmic opportunity, NOT benchmark proof.

The method is **not** a validator, authenticated subscription index, actor-state
method or authority to send messages. It cannot be safely called on untrusted,
mutable or partially validated arrays. A future actor-owned subscription
registry must validate syntax/ACL/budgets at ingress once, freeze or exclusively
own token arrays, and enforce live session + router generations and ACL at
delivery. Underlying actor `state{}` compiler lowering remains blocked in LLVM
and Java; never expose the helper as a public USER mailbox route.

The canonical `src/core/pretokenized_subjects.atto` and
`tests/guest/pretokenized_nats_match.atto` have first-line `use namespace`
headers. Each test backend composes the exact checked remaining Atto **body**
of both files; Java prefixes one `use namespace core;`, while LLVM currently
cannot execute source namespace headers and receives no such prefix. This
**transparent source normalization** must not be marketed as full verbatim
source parity or proof of native namespace support.

## Expected hashes and bounds

- Class source blob: `1363e61ae08a1f960157345c33010cc0ebfc7068`
- Test guest blob: `3923f6c2f7d72c652cec0b76c6bef3b04c37ee09`
- Java/JUnit blob: `404ee061f329ee7fb16348e5d7eace9733ec47c5`
- Test loop: 256 repetitions of 11 truth-table checks for exact subjects,
  `*`, terminal `>`, empty paths, mismatches and nonterminal `>` negative.
- The test inputs are pre-tokenized **and do not benchmark TCP, auth, routing,
  subscription index, async delivery or scheduler work**.

## Real compiler / native execution gates

**Java/GraalVM:** On an already approved compiler snapshot, copy ONLY the
byte-exact application-owned guest files and JUnit, then execute the real test:

```sh
mvn -B -ntp '-P!native-thread-unix' \
 '-Dtest=AttoNatsPretokenizedMatchGuestTest' \
 '-Dsurefire.failIfNoSpecifiedTests=true' '-DfailIfNoTests=true' test
```

Require digest-verified compatible GraalVM, exact source/compiler receipts,
one executed JUnit test with zero skips, and native Atto-origin
`ATTO_NATS_TOKEN_MATCH_PASS`.

**LLVM:** On a host where the PRIVATE LLVM repository is already legitimately
checked out, build its native `oreslang-llvmc` and
`oreslang-no-gc-ir-audit`, then set exact commit and run from AttoNATS:

```sh
ATTO_NATS_LLVM_CHECKOUT=/authorized/oreslang-source.llvm \
ATTO_NATS_LLVM_EXPECTED_SHA=<exact-40-hex-commit> \
bash ci/run-native-llvm-token-match.sh
```

The executable script verifies the unchanged canonical Atto Git blobs, documents
the *only* namespace-header normalization, runs native source -> LLVM IR ->
no-GC IR audit -> Clang -O0 and -O2 standalone binaries, and compares **exact
stdout plus exit status**; it fails if a backend is absent, a pin mismatches
or a binary does not actually execute. LLVM tests are not satisfied by source-
only workflows, by Rust/host reference models, or by a Clang-only C++ surrogate.

When the Oreslang source org Actions has no runner minutes, do not claim
zero-step jobs as tests. LLVM private source MUST NOT be exported to a new
carrier without the destination being approved on the protected source
allowlist, the correct review, and the exact-tree/receipt policy. There is
no cross-organization checkout token in this workflow. A pre-provisioned,
authorized LLVM build can run the script without copying private compiler
source anywhere.

## Performance acceptance after real actor integration

1. Route actual two-client NATS PUB/SUB/MSG through bounded actor-owned
   subscription indexes on Java/GraalVM and LLVM native AOT.
2. Validate exact binary payloads, SIDs, wildcard cardinality, queue groups,
   unsubscribe isolation, slow consumers, stale generations and STOP/restart.
3. Compare same host, identical payload distributions, 1/8/64/1024 subscriber
   fanout, O0/O2, warmup, CPU, allocation/GC, p50/p95/p99 and throughput.
4. Only then compare native AttoNATS against upstream nats-server with
   authenticated production-meaningful flows. No numerical speedup is asserted.

## Executed receipts — 2026-11-12

- **PASS** [AttoNATS source CI #43239010592](https://github.com/atto-poc/atto-nats-clone.atto/actions/runs/43239010592)
  at exact app source head `36aea5983ebd86a0f6d86870e9eff771467e1242`.
  This is source blob verification, Rust/reference tests, formatting and
  strict Clippy; the workflow explicitly does not run AttoNATS native LLVM.
- **PASS** [real Java/GraalVM compiler and Atto class guest #43239287468](https://github.com/voxletra/voxletra-e2e/actions/runs/43239287468)
  on carrier commit `7ef29fa4624a76d6066d3959999f37fd14deef06`.
  Canonical core/guest/JUnit Git blobs match exactly. The private compiler
  `src/main`, parser and POM blobs were independently verified unchanged,
  GraalVM CE 25.3.4.1 artifact SHA256 checked, and real
  `AttoNatsPretokenizedMatchGuestTest` JUnit executed with 1 test and
  zero failures/errors/skips; the guest printed
  `ATTO_NATS_TOKEN_MATCH_PASS`.
- **NOT EXECUTED: LLVM O0/O2 native compiler/AOT gate.** The backend-owned
  corresponding runner is staged in [LLVM PR #1709](https://github.com/ores-truffle-oreslang/oreslang-source.llvm/pull/1709).
  Source-org LLVM Actions remain pre-run/zero-step; the compiler has not yet
  emitted and executed native O0/O2 code for these exact AttoNATS bodies.
  No private compiler export was attempted.

**Status:** Java/GraalVM correctness PASS for the prevalidated token
comparison; LLVM native AOT PENDING actual runner; full broker, actor-state
and any network performance improvement NOT VERIFIED.
