# P0 actor-owned subscription index: fixed-capacity, source-only contract

This change introduces `src/core/sealed_subscription_index_v1.atto` as
the first explicit **native Atto state{}** subscription registry. It does
not replace the existing default-deny `SubjectRouterActor` ingress, create a
network service, or enable unauthenticated user mailbox commands.

## Current Atto source implementation

- Two fixed subscription slots, both inside the sealed actor `state{}`.
  Each stores session ID, connection-generation, SID and subject filter.
  No host-owned registry, shared global map or uncontrolled allocations.
- Short `critical[write]` callbacks for insertion, exact unsubscribe,
  idempotent generation-fenced disconnect and retirement; one
  `critical[read]` callback for observational count.
- Filter and SID bounds, unique SIDs within one connection incarnation,
  capacity limit of 2, stale-router and stale-connection rejection,
  exactly-once slot clearing, and read-only retirement with generation bump.
- Every scalar identity passed to an internal method is **untrusted input**;
  matching an integer generation is never authorization. A separate opaque
  authenticated account/session capability is mandatory before dispatch.
- Actor `receive(ActorMail<int>)` remains **deny-all**. These methods
  MUST NOT be wired to user, network or host callbacks until verified
  authenticated actor dispatcher capabilities and per-delivery ACL checks
  exist. No MSG is emitted.

This fixed-size index is intentionally a small, auditable native Atto
baseline; it is NOT a full, dynamic trie or queue-group router. The actual
wire-protocol guests from PRs #16, #17 and #18 run independently and do
not yet exchange typed channel messages with this actor.

## Evidence boundary and compiler blocker

`tools/reference/src/sealed_index_v1.rs` contains nine Rust-only tests for
capacity, scoped SIDs, session generations, stale router revisions, disconnect
idempotence, wildcard candidate snapshots, bad patterns and retirement. It
is **not** the broker; stale candidates must never be used as a delivery
capability without a fresh enqueue-time authorization check.

`ci/check-sealed-index-v1-blobs.sh` verifies byte-exact Git blobs and
fail-closed source shape. The primary AttoNATS Actions Rust test gate proves
only this model and source consistency. No actual sealed-state Atto execution
is claimed.

**Blocking Java compiler/runtime integration:** [#2332] requires compiler
critical-mode lowering from Java draft [#2245] to the authenticated,
generation-fenced `ActorStateRwLoans` gate in [#2296]. The previously
approved Java carrier tree does not contain even the lexical
`ActorStateLoanView` evaluator from #2245. Copying private compiler trees
into new GitHub organizations is not authorized until security issue #962
is closed. Exact-head source CI alone cannot prove RW lifetime semantics.

Before promoting this index, run the nine pinned cross-backend
`actor-critical-modes` fixtures and a dedicated native Atto index guest:
successful insert/read/unsubscribe; stale session generation; STOP with live
loan and task pins; writer fairness; denied direct state access; no
suspension/escaping closure; exact guest-completion receipts. Then implement
runtime-only typed `Subscribe`/`Unsubscribe`/`Disconnect` requests
and bounded channel admission, and prove two independent actual NATS clients
exchange the exact binary MSG without any Java/Rust routing.

[#2332]: https://github.com/ores-truffle-oreslang/oreslang-source.java/issues/2332
[#2245]: https://github.com/ores-truffle-oreslang/oreslang-source.java/pull/2245
[#2296]: https://github.com/ores-truffle-oreslang/oreslang-source.java/pull/2296
