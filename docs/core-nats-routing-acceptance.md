# Core NATS real guest-to-wire acceptance

The immutable Atto source helpers in `src/core/subjects.atto` now specify
tokenized NATS subject matching. `src/net/protocol.atto` gates recognized
client control line shapes. These source helpers **have not been compiled or
run as guest programs** and they are not full parsers. The Rust independent
oracle must still be checked against Atto guest output, not just read as
a source fixture.

## Why two clients are required

The previous byte-only Rust host adapter spawns **one guest process per
connection**. Even with a correct single-client PING/MSG echo, it cannot
route across two independent clients via a common in-memory actor unless
a separate (unimplemented) cross-process coordinator exists.

The next host transport iteration must launch **one Atto guest process for
the broker** and multiplex distinct session IDs over binary byte frames,
or expose a native raw TCP listener capability within the Atto runtime.
Only the Atto guest may interpret NATS control lines, route subjects,
enforce ACLs, and own subscriptions.

## Acceptance gates

1. Pinned exact compiler source SHA and executable SHA-256, with independent
   release provenance and zero-step CI rejection.
2. Actual Atto guest actor state and non-reentrant critical methods
   executed, with supervised completion (a printed main marker alone
   does not establish actor turn completion).
3. **External Rust two-client probe**:
   `cargo run --manifest-path tools/tcp-interop/Cargo.toml --locked -- 127.0.0.1:4222 --two-clients`
4. Independent subscriber sees a binary `PUB` from another connection,
   delivered on wildcard `SUB atto.multiclient.*` matching with
   exact subject/SID/length/body. The probe then unsubscribes and proves
   a subsequent publication is **not** delivered.
5. Test isolated ACL denial, bad CONNECT JSON, split TCP reads, multiple
   publishers, queue groups and request/reply against the actual Atto
   guest. These are not yet satisfied.

The Rust probe itself is not a server. It also cannot establish
server identity: a stock NATS server would pass. The runner must
record the Atto broker executable source/compiler SHA, binary hash,
PID and guest execution receipts independently.
