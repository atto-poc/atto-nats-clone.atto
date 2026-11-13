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

### Evidence status

- Reference Rust/Java comparisons and reference Rust TCP tests: executed in prior exact-head CI.
- This new native Atto TCP program: **NOT_COMPILED / NOT_EXECUTED** until a real compiler-backed acceptance run reports a nonzero executed guest test count and passing Rust probes.
- LLVM and .NET: **NOT_EXECUTED**.
- Cross-backend parity and 70%-performance goal: **NOT_ESTABLISHED**.

Do not merge this native feature as fully working or cite source-only CI as guest execution.
