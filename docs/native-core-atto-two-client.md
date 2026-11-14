# Native Atto Core NATS TCP vertical slice (2026-11-13)

`src/native_core_server.atto` is a *new, experimental* .atto-only implementation path, separate from the proven **independent Rust Core NATS reference TCP server**. Its intended first milestone is real two-client SUB→PUB→MSG and UNSUB ordering through the same Atto router, not NATS or JetStream feature parity.

## Architecture and ownership

- A single Atto task exclusively owns the bounded subscription list. Readers send typed tuple events through a `Channel` with 1,024 entries; the router produces MSG frames itself.
- `NioConnection.split()` yields move-only `NioReader` and `NioWriter` halves, assigned to separate session tasks. The upstream Java compiler's `AttoNioSplitAndTimerGuestTest` establishes the intended API and move discipline. That upstream unit test is **not proof that this new NATS guest compiles**.
- A session's writer owns the only outbound socket half and consumes a bounded 32-item `Channel<Bytes>`; the reader is the only owner of inbound framing state.
- Commands are single-source ordered through the router, including PING, making SUB→PING→PONG and UNSUB→PING→PONG barriers meaningful to the independent Rust client.

## Narrow implementation contract

`CONNECT` has only bounded delimiter/framing validation, **not full JSON schema validation or authorization**. `PING/PONG`, `SUB` without queue group, `UNSUB`, `PUB` without reply subject, and `MSG` are the first intended wire operations. Direct subscriptions and `*`/`>` subject matching are supported by source code. Input is binary-safe for PUB payloads. Limits: 16 accepted clients over process lifetime, 256 total subscriptions, 64 KiB payload, 4 KiB control header, 128 KiB buffered input, 32 reply messages per client.

**Known blockers** before any promotion: complete CONNECT authentication/JSON validation; queue groups and reply subjects; header support; client cleanup on all failures; slow subscriber queue rejection (the router currently awaits a full recipient queue, which can stall other clients); supervised actor state; native AOT; LLVM and .NET. The current source uses a single owner task and does **not** establish sealed actor/state compatibility.

## Bounded slow-consumer and disconnect mitigation

The `fix/native-nats-slow-consumer-session-20261113` experiment replaces router-side `await (nb writech sink, ...)` with **immediate `try writech` admission**. On a full outbox, the router closes that subscriber's channel, permanently fences its monotonically assigned session ID, and drops all related subscriptions after fan-out. PING replies also use immediate admission instead of parking the router on a saturated session. The reader closes the outbox directly after disconnect; it must never wait to enqueue a zero-length sentinel when the queue is already full. The writer catches channel closure and retires its own socket half.

`tools/tcp-interop --slow-consumer` is an **external Rust TCP client probe**, not a mock broker. It deliberately stops reading from one subscriber, publishes 160 binary 64-KiB messages to fill the bounded outbox, then verifies that a fresh subscriber can receive a message while its independent publisher still gets PONG. It also tests progress after a disconnected client. Both this probe and the older direct/two-client acceptance probes must run against a pinned **real Atto guest** before promotion.

**Security and lifecycle limits still outstanding:** no authenticated CONNECT, no TLS, no remote binding, no guaranteed hard timeout/cancellation of a kernel write already pending in the writer task, lifetime cap of 16 accepted sockets rather than 16 concurrently reusable slots, no sealed actor-state runtime, and no multi-backend/production certification. Closing an outbox prevents further router admission; it alone is *not* proof that a stalled kernel write has been forcibly cancelled.

## Real guest acceptance (not an illustrative fixture)

The fail-closed integration gate is `ci/real-native-core-gate.sh`. It requires separately available real compiler sources and all exact Git source/tree/blob identities:

```sh
export ATTO_COMPILER_CHECKOUT=/abs/path/oreslang-source.java
export ATTO_COMPILER_SHA="$(git -C "$ATTO_COMPILER_CHECKOUT" rev-parse HEAD)"
export ATTO_COMPILER_TREE="$(git -C "$ATTO_COMPILER_CHECKOUT" rev-parse 'HEAD^{tree}')"
export ATTO_NATS_SOURCE_SHA="$(git rev-parse HEAD)"
export ATTO_NATS_SOURCE_TREE="$(git rev-parse 'HEAD^{tree}')"
export ATTO_NATS_NATIVE_BLOB="$(git hash-object src/native_core_server.atto)"
export ATTO_JDK=/abs/path/jdk-25
# Optional for optimizing JIT: export ATTO_GRAAL_UP=/path/to/graal/jars...
bash ci/real-native-core-gate.sh
```

The gate packages the real compiler, launches `dev.oreslang.launcher.OresMain` running the actual .atto file, requires guest readiness, and invokes the independent Rust TCP client in both single-client and **two-client** modes. It then verifies the process is still alive and kills the process group. A positive Rust reference test, copied JSON output, a standalone host broker, or an unexecuted workflow cannot satisfy this gate.

### Executed evidence status (updated after merges)

- The Java/GraalVM compiler source `oreslang-source.java@a44be1ceefa2af4ae30ed61b8b0b0bf570b6127f` was built from its exact `src/main` Git tree `442107587c2fd09661ef9ae97a1ee246eae6aad4` in a **funded private Actions carrier**.
- [Real guest run 43523864335](https://github.com/akrion-sim/akrion-sim-e2e/actions/runs/43523864335) executed the `.atto` Core NATS TCP slice and passed independent Rust single-client and two-client routing/unsubscribe probes. This is not a host reference standing in for the Atto program.
- [Real guest run 43551944383](https://github.com/akrion-sim/akrion-sim-e2e/actions/runs/43551944383) additionally passed the 160 × 64-KiB slow-consumer isolation probe against exact PR #35 source. The verified native guest blob is `6936325e2350b9088c1b306880fb1c6d831a33d5`. Runtime support and tests do **not** establish forced cancellation of a stalled NIO write.
- The router is currently a **single Atto task owning a subscription list**, not a compiled actor with `state {}` and `critical-read`/`critical-write` loans. That separate compiler/runtime requirement and a fail-closed future test are documented in [sealed-router-admission.md](sealed-router-admission.md).
- LLVM and .NET: **NOT_EXECUTED** for this native Core NATS server; cross-backend parity, production security, JetStream and the 70% performance target are **NOT ESTABLISHED**.

Do not equate executed task-owned routing with actor-owned sealed-state lowering or infer production broker readiness.
