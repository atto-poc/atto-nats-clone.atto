# PR18 — Native Atto ephemeral CONNECT credential admission (test-only)

The canonical source `tests/guest/native_nio_nats_ephemeral_auth.atto`
contains no credential, only `__EXPECTED_AUTH_TOKEN_BYTES__`. The eight
Java tests verify its immutable Git blob **before** injecting a fresh random
256-bit token into the compiler guest. This synthetic secret is never
committed, logged or serialized to NATS message output. Only a loopback
test socket is opened.

## Executable scope

- Bounded native Atto byte-state parser for **strict flat ASCII JSON
  subset** in `CONNECT {...}\r\n`: key order can change; spaces are
  permitted; supported keys are `auth_token`, `verbose`, `pedantic`.
- Exactly one `auth_token` is required. Its value must be a 64-byte,
  lowercase hexadecimal string matching the per-test ephemeral token.
  The full 64-character input is compared before acceptance; missing,
  wrong, duplicate, truncated, malformed or escaped tokens fail closed.
- Optional `verbose` and `pedantic` accept literal JSON booleans,
  not string/numeric booleans. Duplicate keys and unknown fields fail
  closed. `{}\r\n` no longer enables SUB.
- After a correct token, the existing bounded SUB/UNSUB **syntax** handlers
  may run; the request is then discarded, never registered or delivered.
  PING remains functional before CONNECT but **does not authenticate**.
- Control line <=4096 bytes; subject <=1024 bytes; queues and SIDs <=64
  bytes; UNSUB max_msgs <=1,000,000. No host-owned JSON parser, token
  matching or mutable NATS subscription state.

## Not yet production authentication

The credential is currently compiled as a test literal, not loaded through
a protected Atto runtime secret capability, and the guest has no TLS,
account identity, rate limiting, secret rotation, cancellation/supervisor
fencing, opaque generation-checked session tickets, general JSON decoding
(including escaped keys, Unicode, nested options, arrays and arbitrary
additional NATS CONNECT options), subject ACLs or actor-owned subscription
state. It is **not** a full Zorde JSON parser or an interoperable broker.

**Do not deploy**, merge into a public-facing NATS service, or claim the
sealed actor-state compiler blocker is solved. This is an executable
native-Atto credential-matching admission proof, not production auth.

## Gate

`ci/check-ephemeral-connect-auth-blobs.sh` verifies canonical source
only. The real private compiler gate must execute all eight JUnit tests,
the seven prior control syntax tests, five PUB tests, two NIO preface
tests, and seven namespace tests at exact Git blobs. Use SHA256-verified
GraalVM CE 25.3.4.1 and reject all skips/failures/fallback warnings.

Next steps: integrate Zorde's full bounded JSON contract into native Atto,
load secrets via protected runtime configuration, mint actor-lifecycle-
fenced capabilities, and enforce default-deny ACLs in the router.
