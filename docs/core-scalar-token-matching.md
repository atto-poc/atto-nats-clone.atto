# Core scalar token-ID kernel (stacked after PR #22)

The scalar match function previously lived **only in a smoke-test guest**.
This change promotes it to application source
`src/core/token_id_subjects.atto` with `use namespace core;`, and makes
`tests/guest/native_llvm_pretokenized_token_ids.atto` call that function.
It is a bounded match *candidate* primitive, not an authorization capability.

Contract: positive IDs mean validated/interned literal NATS dot tokens;
`-1` means `*`; `-2` means terminal `>` matching at least one remaining
token. Both vectors have a logical length 1–3 and MUST zero-pad all unused
slots. Publish IDs must be positive. Noncanonical or malformed input fails
closed. A future actor router must check tenant/account, authenticated
subscription admission, policy revision, connection and router generation,
current unsubscribe state and outbound quotas **after** a candidate match.

## Source and execution identity

- Application core Git blob: `3f1ab64039b072c05e04c381ddfe5d10edce689e`
- Canonical Atto guest Git blob: `4d8240cdec060f6b128321730aca02bb1cc687d7`
- `ci/check-native-llvm-token-id-blobs.sh` checks both working files against
  both committed blobs. Its success is **source-only**.
- `ci/run-native-llvm-scalar-routing.sh` fails closed unless an already
  authorized **local** LLVM compiler checkout and exact expected compiler HEAD
  are supplied. It checks the canonical source, composes the two bodies
  (removing only the first namespace line from each), compiles real LLVM IR,
  runs Clang native O0/O2 and requires actual guest exit code 42.
- Rust `tools/reference/tests/native_token_ids.rs` exhaustively compares an
  independent scalar oracle with a declarative NATS 3-token matching spec.
  These Rust tests **do not execute Atto**.

Earlier PR #22's [historical real LLVM AOT receipt](https://github.com/voxletra/voxletra-e2e/actions/runs/43242456278)
applies to the **old one-file guest blob**, *not* these new two-file blobs.
The new composed application+guest source has no compiler-backed execution
receipt yet. Its O0/O2, Java/GraalVM and current LLVM main gates are pending.
In particular, no actor `state {}` / `critical`, NIO2 two-client broker,
authenticated `SUB/PUB/MSG`, JetStream or speedup is claimed.

No private compiler source is copied to another organization by this change.
