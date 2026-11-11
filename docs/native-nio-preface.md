# Atto-native NIO2 INFO/PING/PONG smoke

`tests/guest/native_nio_nats_preface.atto` is a small real AttoLang
guest for the upstream Java/GraalVM async NIO2 branch. It binds only to
127.0.0.1, accepts exactly one client, sends NATS `INFO`, reads at most
six bytes across fragmented TCP reads, and writes `PONG` for exactly
`PING\r\n`. All socket I/O is awaitable via `network.listen_async`,
`listener.accept_async`, `read_bytes_async` and `write_bytes_async`.

This is NOT a NATS server. It has no CONNECT authentication, SUB/PUB/MSG,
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
