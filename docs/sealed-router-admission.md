# P0 — Sealed Atto router state and supervisor-owned admission

Status: **contract source and independent Rust reference model added; native actor lowering NOT EXECUTED.** This is a separate milestone from the working `src/native_core_server.atto` task-owned router. Do not replace the native broker's live router with this source until the real compiler and actor runtime pass the admission gate.

## Ownership and authority invariant

1. `SubjectRouterActor` owns `state {}`: subscription count, routed-message count, generation, cap and sealed bit. Mutating loans occur only in non-suspending critical methods; reads use a read-only state loan. No loan may cross `await`, a NIO operation, or cross-actor send.
2. The router is the sole writer of its subscription index, and any shared memory transfer needs an exclusive-write borrow proof. Direct mutable state access outside state-loan callbacks is forbidden. The `ActorMail<int>` control path remains **deny-all** and cannot invoke stop, generation bumps, subscription changes, or quota releases.
3. The trusted supervisor must mint an incarnation-bound, nonforgeable CONTROL capability. Every admitted message must carry router incarnation, generation and session incarnation; admission validates all three before modifying state. **This enforcement is not yet implemented in the compiler/runtime; `critical` alone is not authorization.**
4. Epoch advancement and permanent stop revoke every older session/subscription and release quota exactly once. Stale close/UNSUB must not decrement a new epoch's subscription count. Epoch and routed-message counters fail closed on overflow, without wraparound reuse.
5. Session cleanup must retire all SIDs and prevent late deliveries after disconnect. A slow subscriber's nonparking outbound queue must never stall other actors. The native TCP implementation and its separate PR enforce the first nonparking step, but full actor supervision, forced write cancellation and heap retirement remain outstanding.

## Executable oracle (NOT Atto guest)

`tools/reference/src/sealed_router_model.rs` contains a Rust-only deterministic contract model. It exercises bounded admission, duplicate SIDs, multi-SID disconnect, revoked session replay, stale epoch fencing, private supervisor capability identity, permanent sealing and counter overflow. Cargo tests and Clippy verify **only this reference model**, not Atto-owned memory or actual sealed state lowering.

## Mandatory real compiler admission

`tests/guest/sealed_router_lifecycle.atto` is the positive actor-turn fixture. It must emit both `ATTO_SEALED_ROUTER_ACCEPTED` and `ATTO_SEALED_ROUTER_STALE_REJECTED` from real actor receive turns, then complete a real `get_done()`. The **test-only** integer mailbox drives these three turns; the production router's integer mailbox remains deny-all.

`tests/guest/negative/suspended_router_state_loan.atto` must compile-fail **specifically** because a mutable state loan is held across an `await`; rejection merely because `state {}` is not supported is not enough.

From a real pinned compiler checkout and the matching exact NATS source commit, run `ci/real-sealed-router-admission.sh` with `ATTO_COMPILER_CHECKOUT`, `ATTO_COMPILER_SHA`, `ATTO_COMPILER_TREE`, `ATTO_NATS_SOURCE_SHA`, `ATTO_NATS_SOURCE_TREE`. It requires exact stdout markers and a specific loan-across-await error, so an absent compiler, generic parser rejection, or host-only model **fails**. The current Java frontend's `SealedActorStateAdmissionTest` deliberately rejects typed actor `state {}` with a `state ownership and handle_state lowering` diagnostic. Therefore **THIS GATE IS NOT PASSING** and cannot count toward native actor proof yet.

## Required compiler/runtime changes before integration

- Parse and type-check typed `state {}`, with a compiler-owned `handle_state` intrinsic; prohibit user spoofing.
- Lower `critical-read` and `critical-write` loans into actor-owned, 32-bit-checked arena/heap state with reader/writer exclusion, generation fencing and no mutable alias leakage.
- Reject mutable loans across `await`, `select`, task capture and NIO suspension; prove cancellation and teardown revoke loans before arena reclaim.
- Implement typed capability-validated actor mail and trusted supervisor CONTROL ingress, not user `ActorMail<int>` admin commands.
- Execute the actual actor source and negative tests on Java/GraalVM, LLVM and .NET, then integrate into the already-tested native Core NATS TCP gateway and rerun the independent Rust socket probes.

**No backend parity, native sealed actor execution or production security is claimed by this PR.**
