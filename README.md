# AttoNATS

AttoLang-first implementation of a NATS Core + JetStream-compatible broker.

**Status: engineering bootstrap, NOT production-ready or NATS-compatible yet.**
This repository intentionally contains the complete implementation workspace:
AttoLang source, protocol models, tests, runtime adapters, CI, documentation,
cluster manifests, and benchmarks. The AttoLang compiler remains an external
dependency from `ores-truffle-oreslang`.

## Architectural rules
- Actor-owned `state { ... }` is the sole location for mutable broker state.
- Every state mutation is entered through a non-suspending `critical` method.
- Never `await` while holding a critical state guard or mutable state loan.
- All network and storage operations are async, bounded and capability-gated.
- Separate Core NATS transient fan-out from JetStream committed persistence.
- One ordered stream log per stream. Partitioning means separate streams.
- No PubAck before durable local/replicated commit requirements are satisfied.
- No successful replicated writes after quorum loss; fence stale leaders.
- No Python in code, tests, workflows or tooling. Use Rust for helpers.
- Each milestone must provide executed guest evidence, not source-only claims.

See `docs/architecture.md`, `docs/roadmap.md` and `docs/compatibility.md`
on the working branch.
