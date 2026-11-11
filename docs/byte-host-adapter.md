# Single-guest, multi-session byte host adapter

The `tools/byte-transport` binary now launches **one** guest process for
all accepted loopback client connections. This corrects the previous per-
connection process architecture, in which a cross-client subscription
router could not share a single actor-owned in-memory state graph.

The host is still a strict **byte-only** capability boundary. It does not
parse NATS INFO/CONNECT/PUB/SUB/MSG, subjects, wildcard patterns, ACLs or
JetStream. All such broker behavior must be implemented in real Atto
guest code. The guest executable is currently absent, so there is no
working AttoNATS broker or real NATS TCP interoperability proof yet.

## Guest stdio multiplex envelope v1

Each frame is exactly:

```text
1 byte  kind: OPEN=1, DATA=2, END_INPUT=3, CLOSE=4
8 bytes connection ID, little-endian u64, never zero or reused
4 bytes payload length, little-endian u32; at most 65,536
N bytes opaque binary payload
```

Host sends OPEN, DATA, END_INPUT and CLOSE. Guest sends DATA or CLOSE.
A guest must reject unrecognized IDs, invalid frame lengths or directions,
and must route DATA using the immutable connection ID. Client input EOF
is a half-close: the guest may finish sending queued output before CLOSE.
Guest CLOSE terminates the socket output after existing queue messages drain.
Late output for retired IDs is dropped and cannot reach a subsequent client.

The guest runtime's stdin/stdout must expose raw binary frames (not
`stdio.println`); debugging output goes on stderr. No NATS wire framing
or account routing may be implemented inside this Rust host.

## Limits and trust

- Loopback listener only; 16 active clients via CLI
- 65,536 maximum bytes per envelope payload
- Bounded 256-frame shared ingress channel and 16-frame per-socket
  output queues; excess output closes the affected socket
- No inherited environment variables in the child process
- Exact guest binary SHA-256 checked before startup; symlink executable
  rejected; exact 40-hex compiler-source pin required
- Reader/writer threads use a bounded socket I/O timeout; no actor-carrier
  blocking. The host worker implementation is a development bridge,
  not a production scalable scheduler.
- Checking a binary SHA-256 **does not prove Atto provenance** and the
  current path-based hash-then-exec has a potential TOCTOU race. An
  immutable/fd-bound executable admission design is needed before
  exposing untrusted guests.

## Rust-only executable tests

```sh
cargo fmt --manifest-path tools/byte-transport/Cargo.toml --all -- --check
cargo test --manifest-path tools/byte-transport/Cargo.toml --all-targets --locked
cargo clippy --manifest-path tools/byte-transport/Cargo.toml --all-targets --locked -- -D warnings
```

`multiplex_echo_fixture` is a **Rust byte fixture only** and not an
Atto broker. The two-socket test checks separate binary streams pass
through the same child process. No NATS grammar is recognized by this
fixture.

## External Atto guest acceptance

Once a pinned and independently attested real Atto executable implements
this envelope and Core NATS state machine, launch:

```sh
cargo run --manifest-path tools/byte-transport/Cargo.toml --locked -- \
  127.0.0.1:4222 /ABSOLUTE/PATH/TO/ATTO-GUEST \
  GUEST_BINARY_SHA256 EXACT_COMPILER_SOURCE_SHA
```

Run both acceptance clients:

```sh
cargo run --manifest-path tools/tcp-interop/Cargo.toml --locked -- 127.0.0.1:4222
cargo run --manifest-path tools/tcp-interop/Cargo.toml --locked -- 127.0.0.1:4222 --two-clients
```

Both tests must succeed against an **actual Atto process**, with exact
source SHA/tree, compiler SHA, executable digest, process ID, CI job
attempt and nonzero executed steps. The single-client acceptance
probe is insufficient; an echo server can satisfy it. This project
has not yet passed either against an actual guest.

Future production migration should replace the development byte/stdio
host adapter with native capability-scoped asynchronous `std/net`
listen/accept/read/write primitives while retaining guest-owned
protocol and routing logic.
