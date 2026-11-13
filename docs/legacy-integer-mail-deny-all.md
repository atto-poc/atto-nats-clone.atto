# P0: reject unauthenticated integer actor-mail administration

## Threat model and finding (2026-11-12)

The AttoNATS foundation used ordinary `ActorMail<int>` messages to
represent privileged commands in **nine** actor scaffolds. The common
source-level contract did not attach an authenticated runtime authority
or generation-fenced capability to those integers. A sender able to
address these actor mailboxes could therefore request security-sensitive
actions such as:

- close a connection, stop a listener or manipulate connection quotas
- change queue membership, consumer-delivery state or stream leader fences
- seal a WAL writer, change a Raft term or shut down the broker supervisor

The existing `SubjectRouterActor` was already deny-all, but the other
actors had live integer dispatch. Atto's ability to enforce actor address
secrecy does **not** make arbitrary numeric messages a privileged command.

## Implemented source hardening

Every one of the ten `receive(ActorMail<int> mail)` handlers in
`src/` is now deny-all. Nine former integer dispatch handlers were
replaced with a single `return;`; the existing router denial was
preserved. The sample entrypoint no longer sends a synthetic
`broker.send(1)` administration request.

The existing `state { ... }` declarations and `critical` methods
are deliberately retained for eventual Atto compiler lowering.
This is a **safe default**, not a functioning Core NATS broker.
It reduces functionality of those original scaffolds, which was
not independently authenticated, by design.

The new independent Rust source contract test enumerates every
legacy `ActorMail<int>` source ingress; fails on an unexpected
new ingress, any handler whose executable body is not simply
`return;`, and reintroduction of the synthetic main control message.
Two intentional negative-mutation cases verify the scanner detects
forged close-session and forged Raft-term transitions.

**Evidence limit:** This test scans Atto source, does not execute it.
It is not a complete parser, authority proof, runtime access-control
mechanism or compiled guest gate. Neither arbitrary direct calls
to `critical` methods nor administrative host APIs are secured merely
by making `receive` deny-all. The compiler/runtime must enforce
authorization at the actual guest invocation boundary too.

## Required typed/runtime authority design

1. **Runtime-only lifecycle ingress:** `Stop`, `Restart`, shutdown,
   listener close and Raft/leader fencing originate from a trusted
   runtime CONTROL channel. Do not accept user-supplied numeric opcodes.
2. **Verified session identity:** A `ConnectAuthorized` event carries
   a non-forgeable connection lease, actor incarnation, tenant/account
   identity, policy revision and bounded raw-byte ownership handle.
3. **Subscription commands:** `Subscribe` and `Unsubscribe` must
   include the actual connection incarnation, session SID, authorized
   concrete subject/filter and generation-fenced index update. Every
   matched delivery is independently authorized against current policy
   at the enqueue boundary; a cached match result is not authority.
4. **Publish transaction:** Only a fully parsed, binary-safe
   `PublishComplete` message with a validated byte count and current
   account policy can enter the router. No partial-frame delivery.
5. **WAL, JetStream and Raft:** Limit authority to verified internal
   coordinator messages and installed leadership/term proofs; enforce
   idempotent, generation-fenced state changes under short non-suspending
   `critical` sections.
6. **End-to-end gate:** A real Atto guest must reject forged integer
   mail to each actor without state changes, compile the new typed
   ingress, complete a two-client authenticated PUB/SUB/MSG scenario,
   and prove unsubscribe isolation under cancellation and restart.

Do not replace `state{}` with Rust state or mutable Java host
objects to claim acceptance. Current Java `state{}` / `critical`
lowering is still blocked upstream; a passing source scan alone does
not remove that prerequisite.
