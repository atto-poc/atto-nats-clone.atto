# Typed AttoNATS ingress v1 — untrusted request boundary

**Status:** source-only contract, NOT_EXECUTED as an Atto guest. This work
stacks on the deny-all integer-mail safety fix in PR #25. It is not a
functioning NATS server, session authenticator, or authorization capability.

## What is implemented in Atto source

`src/core/typed_ingress_v1.atto` declares immutable typed data classes:

- `UntrustedSessionClaim`: session ID, incarnation, account ID, policy revision
- `UntrustedConnect`: claimed session and protocol-version candidate
- `UntrustedSubscribe`: claimed session, SID, filter, interned queue group ID
- `UntrustedUnsubscribe`: claimed session, SID, max-delivery count
- `UntrustedPublishComplete`: claimed session, subject, opaque body-handle
  claim, declared and received byte lengths

These types **do not confer privilege**. They are publicly constructible;
attackers may forge every field. The word `Untrusted` is intentional.

The associated pure preflight functions check positive identity values,
exact match to an independently obtained live session/account/incarnation/
policy revision, NATS subject/filter syntax via existing core helpers,
positive subscription IDs, nonnegative queue IDs, bounded payload and
UNSUB limits, and exact body-length accounting.

An integer `opaque_body_handle` in an untrusted request is NOT proof of
borrow-checked ownership or payload provenance. It is a claim only.
Neither successful preflight nor equality against attacker-supplied
"expected" fields may authorize routing.

## Hard boundary before real broker activation

1. **Trusted source of expected identity:** a runtime-minted, unforgeable
   connection/actor-incarnation lease, stored exclusively inside the owning
   `ConnectionActor` state. Never extract expected values from the request.
2. **Authenticate CONNECT:** parse and verify credentials, account policy,
   max payload, feature flags; produce `ConnectAuthorized` solely through a
   runtime-only/privileged constructor. Do not accept a public class with
   that name as proof.
3. **Checked `critical` ingress:** compare trusted identity + current
   policy revision inside actor-owned `state{}`; atomically register SID
   and live subscription index with bounded quotas.
4. **PublishComplete:** only after byte parser validated full binary body,
   trailing CRLF and actual length. Validate runtime-issued owned body
   handle, immutable payload lifetime and session generation; independently
   reauthorize the concrete subject **at enqueue**.
5. **Unsubscribe:** compare active SID, session generation and route
   index generation; ensure no future delivery can observe the old lease.
6. **Runtime-only STOP/term:** not representable by any client-callable
   type. CONTROL channel and leadership messages must be minted by runtime,
   never by `ActorMail<int>` or a public `Untrusted*` value.
7. **Compiler:** implement guest-visible ADT/actor-mail lowering and
   capability provenance in Java/LLVM/NativeAOT, then execute the full
   source guest and two independent authenticated NATS clients.

## Rust test scope

`tools/reference/tests/typed_ingress_v1.rs` checks a source-contract
inventory of five Atto types and preflight entry points, includes
negative mutation counterexamples, and runs an **independent Rust-only**
identity/length reference test. It is NOT a generated test of the Atto
implementation and cannot prove its semantics or security. The Atto
file currently remains uncompiled and unexecuted.

The existing actor mailboxes remain **deny-all**. This module deliberately
does not install a privileged handler, to prevent a new authentication
bypass while compiler state and runtime capability enforcement are missing.
