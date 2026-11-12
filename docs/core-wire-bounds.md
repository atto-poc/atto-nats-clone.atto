# Core NATS: bounded Atto wire helpers (pre-router slice)

This change adds `src/net/wire_bounds.atto`, **Atto source** for strict
byte-level, bounded parsing prerequisites. It is not a Rust NATS server
and contains no host-side protocol dispatch. The existing Rust decoder
remains an independent test oracle, not the production implementation.

## Contract

- `bounded_control_line_end`: return the first control-line CRLF offset,
  `-1` for incomplete input, or `-2` for malformed/oversized lines.
  Pipelined **binary** data after CRLF remains opaque, and a bare LF/CR
  injection fails closed.
- `valid_ascii_control_bytes`: before interpreting a client control header,
  reject empty, oversized (4 KiB), NUL, CR/LF, control or non-ASCII bytes.
  This is a deliberately narrow initial header profile; complete CONNECT JSON,
  authentication and general UTF-8 support are **not** implemented.
- `parse_bounded_payload_length`: bounded ASCII decimal `PUB`/`HPUB`
  byte length; rejects signs, whitespace, overflows and lengths beyond the
  negotiated 1 MiB cap **before** integer multiplication can overflow.
  Return `-1` on failure; `0` is a valid zero-length publication.
- `valid_binary_pub_body`: verifies exactly `payload_len + CRLF`, with
  arbitrary binary bytes (NUL, 0xff and embedded CRLF) left opaque.
- `valid_hpub_dimensions`: verifies header_len is at least 12 and does not
  exceed total_len, which may not exceed 1 MiB. Full HPUB header grammar and
  authorization remain separate requirements.

These are **pure per-frame validators**. The future ConnectionActor-owned
incremental decoder must keep bounded partial input across asynchronous reads,
reject malformed or unauthenticated commands, and only dispatch a completed,
generation-fenced, ACL-authorized envelope to SubjectRouterActor. That state
must stay inside sealed `state {}`, with mutation via non-suspending
`critical` loans; never move protocol interpretation to Rust/Java.

## Evidence and local executable gate

- `tools/reference` now tests binary PUB, partial tail framing, zero-length,
  exact 1 MiB, oversized and overflowing decimal forms. These are Rust
  **reference-only** tests.
- `tests/compiler/AttoNatsWireBoundsGuestTest.java` is a real Atto guest
  acceptance test, not a Java replacement parser. It loads the exact
  `src/net/wire_bounds.atto` Git blob, executes the actual Atto helpers
  with negative vectors, and requires the guest-origin marker
  `ATTO_GUEST_EXECUTED:core-wire-bounds` from a completed main routine.
  This test is **AUTHORED, NOT_EXECUTED** until a suitable compiler is run.
- `ci/check-wire-bounds-blob.sh` enforces blob identity in source CI.
- `ci/run-local-wire-bounds-junit.sh` is an opt-in, fail-closed same-machine
  runner requiring a preauthorized compiler checkout, matching compiler and
  app commit/tree hashes, GraalVM JDK 25, source and JUnit blob identity,
  one non-skipped JUnit test, and no failures/errors.
  It copies only AttoNATS-owned helper/test files into a local ephemeral
  compiler worktree, never exports or fetches private compiler source.

On a separately authorized machine with both existing checkouts:

```sh
export ATTO_AUTHORIZED_LOCAL_COMPILER_EXECUTION=true
export ATTO_COMPILER_CHECKOUT=/absolute/preauthorized/oreslang-source.java
export ATTO_COMPILER_SHA=<compiler-40-hex-sha>
export ATTO_COMPILER_TREE=<compiler-40-hex-tree>
export ATTO_NATS_SOURCE_SHA="$(git rev-parse HEAD)"
export ATTO_NATS_TREE="$(git rev-parse HEAD^{tree})"
bash ci/run-local-wire-bounds-junit.sh
```

Until that gate passes, **do not** report this as executed Atto protocol code.
The runnable NATS server still depends on sealed actor-state/critical lowering
(Java issue #2332), verified namespace syntax (Java #2929), and native NIO2
(Java #2894). The two-client acceptance remains AttoNATS issue #7.
