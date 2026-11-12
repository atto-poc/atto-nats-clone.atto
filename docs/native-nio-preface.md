# Atto-native NIO2 INFO/PING/PONG smoke

`tests/guest/native_nio_nats_preface.atto` is a small real AttoLang
guest for the upstream Java/GraalVM async NIO2 branch. It binds only to
127.0.0.1, accepts exactly one client, sends NATS `INFO`, reads at most
six bytes across fragmented TCP reads, and writes `PONG` for exactly
`PING\r\n`. All socket I/O is awaitable via `network.listen_async`,
`listener.accept_async`, `read_bytes_async` and `write_bytes_async`.

This is NOT a NATS server. CONNECT is rejected, not authenticated. It has no CONNECT authentication, SUB/PUB/MSG,
multi-client routing, actor-owned state, JetStream, or TLS. The persistent
broker actors must still use the required `state {}` and `critical`
semantics; the Java parser currently denies these pending sealed state
lowering. No Rust code handles the actual guest's NATS commands.

Use the Rust client `cargo run --manifest-path tools/tcp-interop/Cargo.toml
--locked -- 127.0.0.1:4222 --preface` only with a separately proven real
Atto guest. A Rust test fixture is not native compiler proof.

The Atto source contains `__PORT__`; the real compiler-backed JUnit
harness replaces it with a kernel-selected loopback port and checks a
socket exchange plus guest termination. Compiler source Git tree, guest
blob and nonzero executed test receipts must accompany any PASS claim.

## Executable evidence boundary (2026-11-11)

The canonical `.atto` guest and the Java JUnit client were changed after the
previous GraalVM receipt. Those prior results do **not** prove the new source.
The expanded JUnit test demands the original INFO, one deliberately split PING,
two pipelined PINGs, exact PONG counts, a malformed PING causing EOF and guest
termination. Java `Socket` and `Thread.sleep` are permitted in the external
JUnit client only; the Atto server uses solely `network.listen_async` and
awaitable NIO2 read/write/close operations.

The Rust `--preface` probe now checks three PONGs, and its Rust-only fixture
is deliberately labeled **not** an Atto execution. Only a pinned actual Atto
compiler and matching guest/test blobs on an authorized runner can certify the
NIO2 guest; the draft PR stays open if that execution is unavailable.

### Canonical guest identity

Source Git blob (unchanged by `__PORT__` substitution): `25249bf44d0026da71c0b58263314d61ac8c7535`.
The Java test recomputes the original Git blob digest **before** substituting
the ephemeral port; `ci/check-native-guest-blob.sh` checks that the exact
same expected blob is pinned in the canonical Java test on every PR run.
These SHA consistency checks are source-only, **not** compiler execution.

## Exact native NIO compiler/guest admission (local authorized checkout)

`ci/run-local-native-nio-junit.sh` provides an **opt-in**, fail-closed
GraalVM JDK 25 test that compiles and executes the actual canonical Atto
NIO2 guest in the candidate Java compiler. It is **not** called by
GitHub Actions: the app workflow verifies only its shell syntax and that
an unauthorized invocation rejects before touching private compiler code.

The operator must already have an authorized **local** `oreslang-source.java`
checkout containing the NIO2 implementation (currently draft Java #2894,
not Java main), with exact Git SHA and tree authenticated. Run on the same
trusted machine that owns both checkouts, with no cross-organization
GitHub checkout/token, private-source export, ad-hoc carrier, or upload.
Before invoking:

```sh
export ATTO_AUTHORIZED_LOCAL_COMPILER_EXECUTION=true
export ATTO_COMPILER_CHECKOUT=/absolute/authorized/oreslang-source.java
export ATTO_COMPILER_SHA=<current-40-hex-compiler-head>
export ATTO_COMPILER_TREE=<current-40-hex-compiler-tree>
export ATTO_NATS_SOURCE_SHA="$(git rev-parse HEAD)"
export ATTO_NATS_TREE="$(git rev-parse HEAD^{tree})"
bash ci/run-local-native-nio-junit.sh
```

The script checks Git SHA and tree identity on **both** repositories,
enforces `use namespace guest;` on line one, compares the original
canonical .atto Git blob with the JUnit hardcoded pin, checks Java 25 /
GraalVM, creates a temporary **same-machine** compiler worktree,
copies only the two authorized AttoNATS-owned test files into it,
runs the exact Java JUnit test with Maven, and requires a nonempty
Surefire XML with ≥1 executed test and zero skips/failures/errors.
The temporary worktree is removed on exit. A source-only CI pass is
**never** converted into a Java compiler execution receipt.
The script does not mint permissions to mirror private Java source:
source CI exposure issue #962 and runner issue #963 remain separate blockers.

### EOF-in-partial-frame compiler regression

The canonical Java JUnit suite now contains **two** required real-guest
executions. In addition to split/pipelined PING and malformed close,
`partialPingOnClientEofClosesWithoutPong` sends a partial PING and then
half-closes the client write direction. The Atto async socket must return
EOF, close without emitting a phantom PONG, and terminate promptly.
The authorized local Maven gate fails closed unless at least two tests
actually run with zero errors/failures/skips. This is **not** a broker test.

### Compiler-backed ownership correction

The first real post-namespace carrier execution reached the Atto ownership
checker and rejected moving one outer `pong` List from a repeating loop.
This change constructs a fresh scoped List per completed six-byte PING and
moves that unique buffer into `write_bytes_async`. Do **not** weaken the
compiler ownership rule, silently copy guest buffers or strip the
`use namespace guest;` header. The next exact-source carrier run must prove
both JUnit cases complete.
