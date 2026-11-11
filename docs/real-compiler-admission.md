# P0: Real Java compiler-to-Atto guest admission

This is a **different, stronger gate** than the 50 Rust model/fixture tests.
Run `ci/real-compiler-admission.sh` from a trustworthy checkout of
`atto-poc/atto-nats-clone.atto`. The user already owns both repositories:
no cross-org checkout tokens, test-org credentials, or GitHub API tokens
are passed to the source/compiler process.

Requirements: real Java 25 and Maven, exact pinned source commit/tree for
both repositories, and an independently reviewed compiler build receipt.

```sh
export ATTO_COMPILER_CHECKOUT=/absolute/path/to/oreslang-source.java
export ATTO_COMPILER_SHA=6d8eb70048eafc9a84c5aebe9c1bb06104f16e76
export ATTO_COMPILER_TREE=<verified 40-hex source tree>
export ATTO_NATS_SOURCE_SHA="$(git rev-parse HEAD)"
export ATTO_NATS_TREE="$(git rev-parse HEAD^{tree})"
bash ci/real-compiler-admission.sh
```

Two independently distinguished executable checks:

1. The known-good `tests/guest/ordinary_guest.atto` must compile and
   execute in the Java language engine and print exactly
   `ATTO_GUEST_EXECUTED:ordinary-main`. This is a runtime control test.
2. `tests/guest/actor_state_critical.atto` must execute a real
   actor mailbox turn, mutate `state { let int count = 0; }` in a
   non-suspending `critical` method, read it under the actor state loan,
   print exactly `ATTO_GUEST_EXECUTED:state-critical` **inside** the actor,
   and complete `await worker.get_done()` in main.

**The pinned Java backend currently contains a deny-by-default frontend test**
`SealedActorStateAdmissionTest.typedStateSchemaDoesNotBecomeAnOrdinaryActorField`,
which rejects ordinary actor `state {}` with the diagnostic
`state ownership and handle_state lowering`. This project must not
weaken the user-specified syntax or substitute host-only scalar state for it.
A real failing compiler execution is valuable blocker evidence but **not** a pass.

Follow-on work in the compiler backend must connect parsing, type checking,
borrow/loan enforcement, MIR/lowering, actor-owned state, critical write/read,
runtime revocation, generation fencing, and actual receive/await completion.
After the actor gate passes, implement binary multiplexed stdin/stdout to
complete the two-client NATS acceptance gate. Never confuse the `mvn`
plugin's own output with a guest stdout marker; this is why the script
requires the exact marker on its own stdout line, but independent proof of
runner/source identity is still required.

No Atto guest/actor proof has passed merely because this script exists.
