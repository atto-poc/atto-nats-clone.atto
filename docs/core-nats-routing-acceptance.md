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

The host adapter in this stacked PR now launches **one process for the
broker** and multiplexes distinct session IDs through bounded binary frames
(`tools/byte-transport/src/multiplex.rs`). This is only a socket/stdio
capability: the actual Atto guest executable, binary stdin/stdout port,
NATS protocol parser and actor router have **not** been implemented or
executed. Only Atto may interpret NATS control lines, route subjects,
enforce ACLs and own subscriptions.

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


## Host/guest transport ABI and authority separation

`src/net/multiplex_protocol.atto` now defines fail-closed shape validation
for **host-owned** OPEN, DATA, END_INPUT, CLOSE frames and **guest-owned**
DATA, CLOSE frames. No unauthenticated client command or integer actor mail
may directly invoke `SubjectRouterActor.bump_generation` or
`seal_router`: both require runtime CONTROL/supervisor authority and a
generation-fenced typed protocol not yet implemented.

The current `ActorMail<int>` routing entry is deny-all for security rather
than pretending that a sender's integer command proves its authority.
Implement typed message ADTs for `ConnectAuthorized`, `Subscribe`,
`Unsubscribe`, `PublishComplete`, and `Stop`, carrying actor/session
incarnation, ACL capability, and a bounded payload/ownership handle. The
compiler must reject direct invocation of runtime-only `external mtd` and
unsafe shared mutable buffers before any promotion to broker compatibility.

**These Atto source functions are not guest-executed.** Their source-level
presence does not prove a decoder or a working two-client router.
