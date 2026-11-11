# Subject ACL and revocation gate (Rust model only)

## Scope
This change adds a dependency-free **Rust reference model**, not an AttoLang
listener, user database, authentication engine or NATS-certified authorization
implementation. It intentionally does not put a Rust ACL implementation in
the broker. The real broker must implement equivalent checks in AttoLang.

## Required invariants
- Default-deny for publish, subscribe and deliveries, separately.
- Negative rules override broad allow rules on the **concrete subject**.
- A wildcard SUB admission is insufficient: reauthorize each delivered
  concrete subject, including after queue selection and subject routing.
- Leases are scoped to a policy/account identity and monotonically increasing
  revision. Revocation invalidates all existing leases, not just cached allows.
- Reject invalid subjects and rules and cap permission-rule allocation.
- Do not expose an unauthenticated public TCP listener, or treat these
  unit tests as real enforcement in the Atto broker.

## Native-Atto acceptance gates (NOT_EXECUTED)
1. Authenticate the account before CONNECT is accepted; deny-before-auth.
2. Implement a critical, actor-owned immutable policy snapshot with
   revision/generation fencing and bounded fail-closed policy updates.
3. Integrate concrete-subject checks before enqueue; no privileged read
   borrow or mutable actor-state authority may escape a supervisor.
4. Race tests: update rules while wildcard subscriptions are live; stale
   revisions must neither enqueue nor leak messages.
5. Official NATS client negative tests, on an **Atto compiler-executed**
   server: unauthorized PUB/SUB, wildcard exclusions, account cross-talk,
   auth revocation, queue-group disconnect and mailbox saturation.
6. Repeat after restart/actor replacement and during cancellation; then
   collect exact-head nonzero-step LLVM/Java/NativeAOT receipts.

## Known limitations
Subscription admission is conservative: a wildcard filter needs an exact
matching allow-pattern entry; concrete subjects may be narrower than the
allow pattern. This is a defensible model policy, **not a claim of exact
NATS authorization interoperability**. The account identifier here is an
ordinary number, not a secure unforgeable runtime credential. Runtime
authentication, physical isolation, cryptographic identity and enforcement
are still pending.
