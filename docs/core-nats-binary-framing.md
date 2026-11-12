# Core NATS byte-framing P0: narrow native Atto guest

The canonical source `tests/guest/native_nio_nats_pub_framing.atto`
is a **single-client network fixture** implemented in Atto source, not
an authenticated or multi-client NATS broker.

## Implemented source contract

- First line remains `use namespace guest;`.
- Callback-driven `network.listen_async`, `accept_async`,
  `read_bytes_async(4096)` and `write_bytes_async`, with no blocking
  socket operations in the Atto guest.
- Byte-state parsing for PING and `PUB <subject> <length>\r\n`
  followed by precisely `length` opaque binary bytes plus CRLF.
  Body values including NUL, 0xff, embedded PING and CRLF never
  become protocol commands.
- Subject is intentionally a **strict printable ASCII subset**, max
  1,024 bytes, without wildcards or empty dot components. Only
  canonical nonnegative decimal lengths at most 1,048,576 are accepted.
  No payload buffer is accumulated: counters advance per byte.
- A malformed header, oversize body, wildcard subject, bad terminator,
  unrecognized command or early EOF closes the session. PING uses a
  fresh owned reply buffer for every async write.
- **No** CONNECT authentication, SUB/UNSUB routing, HPUB, server-side
  message storage, shared state or persistent session lifecycle.
  The fixture **never emits MSG or PUB delivery**. Its acceptance is
  not Core NATS interoperability or zero-copy Bytes performance proof.

## Testing and evidence separation

`tests/compiler/AttoNatsNativeNioPubFramingGuestTest.java`
requires five genuine compiler-backed tests: binary body with embedded
PING across fragmentation; pipelined zero/nonzero payloads; invalid
terminator; oversize/invalid subjects/unsupported commands; partial body
EOF. It hashes the canonical .atto Git blob before port substitution and
runs under NETWORK-only capability. The runner must record compiler
commit/tree, exact guest and JUnit blobs, executed JUnit/Surefire XML,
zero skips/errors/failures, GraalVM 25.3.4.1 matched runtime and **no**
Truffle fallback warning. Absence of fallback warnings does not prove
hot code was optimized or that a NATS broker exists.

`ci/check-core-pub-framing-blobs.sh` is a **source-only** consistency gate
in application GitHub Actions. `tools/reference/tests/core_pub_framing.rs`
independently exercises split byte semantics; Rust tests do NOT prove
actual Atto guest execution. No new complete private compiler-source
mirrors are authorized by this PR.

## Next integration

Extract the verified byte-state parser into an owned connection task,
add strict CONNECT authentication and typed SUB/UNSUB envelopes, and
route only completed, authorized PUB messages through a sealed-state
SubjectRouterActor. Require genuine two-client delivery and stop/restart
conformance before claiming the Core NATS milestone.
