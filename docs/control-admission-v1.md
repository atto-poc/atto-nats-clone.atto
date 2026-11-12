# PR17: Native Atto control syntax admission — not authentication

This change adds the canonical standalone guest
`tests/guest/native_nio_nats_control_admission.atto`
and seven compiler-backed JUnit tests. The first line is always
`use namespace guest;`.

## Executable syntax subset

* Bounded incremental byte stream over async NIO2 (4096-byte read chunks),
  with a maximum 4096-byte control line.
* PING CRLF produces a freshly allocated PONG CRLF byte buffer; incomplete
  PING produces no response.
* CONNECT is accepted **once** and **only** for exact `CONNECT {}\r\n`
  or `CONNECT {"verbose":false,"pedantic":false}\r\n`.
  These fixed byte patterns do not constitute general JSON parsing.
  They never authenticate a principal or issue an ACL capability.
* After syntactic CONNECT, SUB accepts an ASCII subject with dot tokens,
  standalone `*`, terminal `>`, optional ASCII queue group, and mandatory
  alphanumeric SID. Subject <=1024 bytes, queue/SID <=64 bytes.
* After syntactic CONNECT, UNSUB accepts an alphanumeric SID and optional
  canonical decimal `max_msgs` <=1,000,000.
* SUB/UNSUB syntax is **discarded**. There is no subscription registry,
  no reusable authorization result, no account identity, no delivery,
  no auto-unsubscribe counter, and no MSG output.
* The prior PR16 guest independently tests binary PUB framing, but this
  new control guest does **not** accept PUB or HPUB. These proofs cannot be
  combined to claim a working broker.
* A malformed token, unsupported CONNECT field/credential, duplicate CONNECT,
  SUB/UNSUB before CONNECT, overlong input or partial EOF fails closed.

This is intentionally narrower than the official NATS 2.x protocol, which
is case-insensitive, permits many CONNECT JSON options and supports optional
reply subjects, queue groups and client-generated alphanumeric SIDs.
Do not label this as full NATS client compatibility.

## Explicit security contract

A `connect_seen` flag only proves that a tiny *syntactic* CONNECT literal
was completely observed; it must **never** be treated as authenticated or
authorized. Before implementing the broker:

1. Parse general CONNECT JSON in Atto using a bounded, validated JSON parser.
2. Issue generation-fenced, opaque account/session capabilities **only after**
   explicit authentication and policy validation, default-deny otherwise.
3. Route typed SUB/UNSUB/PUB events exclusively via bounded Atto actor mailbox
   channels with sealed actor-state admission; no host-owned registry.
4. Revalidate subscription permissions on delivery and on policy revision.
5. Prove cancellation, restart fencing, queue backpressure, and two-client
   binary MSG delivery using an actual Atto guest before announcing P2.

## Verification gates

`ci/check-control-admission-blobs.sh` is only source integrity.
`AttoNatsNativeNioControlAdmissionGuestTest` requires 7 actual executed
Java JUnit tests against the canonical Atto byte source. The carrier must
attest exact app source SHA and blob hashes, preserve the existing private
compiler subtree, use SHA256-verified matching GraalVM CE 25.3.4.1, and
reject skipped/failing tests, zero-step CI, and Truffle fallback warnings.
Even a full pass is not auth, interop or actor-state evidence.
