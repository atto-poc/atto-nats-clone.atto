# Atto-native NIO2 INFO/PING/PONG smoke

`tests/guest/native_nio_nats_preface.atto` is a small real AttoLang
guest for the upstream Java/GraalVM async NIO2 branch. It binds only to
127.0.0.1, accepts exactly one client, sends NATS `INFO`, reads at most
six bytes across fragmented TCP reads, and writes `PONG` for exactly
`PING\r\n`. All socket I/O is awaitable via `network.listen_async`,
`listener.accept_async`, `read_bytes_async` and `write_bytes_async`.

This is NOT a NATS server. CONNECT is rejected, not authenticated. It has no CONNECT authentication, SUB/PUB/MSG,
multi-client routing, actor-owned state, JetStream, or TLS. The persistent
broker actors must still use the required `state {}` and `critical`
semantics; the Java parser currently denies these pending sealed state
lowering. No Rust code handles the actual guest's NATS commands.

Use the Rust client `cargo run --manifest-path tools/tcp-interop/Cargo.toml
--locked -- 127.0.0.1:4222 --preface` only with a separately proven real
Atto guest. A Rust test fixture is not native compiler proof.

The Atto source contains `__PORT__`; the real compiler-backed JUnit
harness replaces it with a kernel-selected loopback port and checks a
socket exchange plus guest termination. Compiler source Git tree, guest
blob and nonzero executed test receipts must accompany any PASS claim.

## Executable evidence boundary (2026-11-11)

The canonical `.atto` guest and the Java JUnit client were changed after the
previous GraalVM receipt. Those prior results do **not** prove the new source.
The expanded JUnit test demands the original INFO, one deliberately split PING,
two pipelined PINGs, exact PONG counts, a malformed PING causing EOF and guest
termination. Java `Socket` and `Thread.sleep` are permitted in the external
JUnit client only; the Atto server uses solely `network.listen_async` and
awaitable NIO2 read/write/close operations.

The Rust `--preface` probe now checks three PONGs, and its Rust-only fixture
is deliberately labeled **not** an Atto execution. Only a pinned actual Atto
compiler and matching guest/test blobs on an authorized runner can certify the
NIO2 guest; the draft PR stays open if that execution is unavailable.

### Canonical guest identity

Source Git blob (unchanged by `__PORT__` substitution): `a90be21ff21bc9944d90129dd119c072ee05c0f9`.
The Java test recomputes the original Git blob digest **before** substituting
the ephemeral port; `ci/check-native-guest-blob.sh` checks that the exact
same expected blob is pinned in the canonical Java test on every PR run.
These SHA consistency checks are source-only, **not** compiler execution.
