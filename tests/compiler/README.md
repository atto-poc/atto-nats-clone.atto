# Canonical Java/GraalVM guest tests (mirrored, not implemented in the carrier)

All AttoNATS-specific test drivers live **here**. To execute them, use
an externally provisioned, exact-source Java compiler checkout. Mirroring
these test files and the matching `tests/guest/*.atto` fixtures into a
funded private compiler test carrier is permitted only with verified Git
blob SHA identity. The carrier is an execution environment, not another
AttoNATS product repository.

Copy `AttoNatsCompilerCarrierTest.java` and
`AttoNatsNativeNioPrefaceGuestTest.java` to the compiler test source
root `src/test/java/dev/oreslang/`, and mirror fixtures to
`guest/atto-nats/` with the exact original blobs. Then run:

```sh
mvn -B -ntp '-P!native-thread-unix' \
  '-Dtest=AttoNatsCompilerCarrierTest#ordinaryGuestExecutes' \
  -Dsurefire.failIfNoSpecifiedTests=true test

mvn -B -ntp '-P!native-thread-unix' \
  '-Dtest=AttoNatsCompilerCarrierTest#stateCriticalActorTurnExecutesAndJoins' \
  -Dsurefire.failIfNoSpecifiedTests=true test

mvn -B -ntp '-P!native-thread-unix' \
  '-Dtest=AttoNatsNativeNioPrefaceGuestTest' \
  -Dsurefire.failIfNoSpecifiedTests=true test
```

The sealed `state {}` test is **expected to FAIL** until the real
compiler's ownership/critical lowering is complete. Do not silently skip
it or count `ordinaryGuestExecutes` and the NIO preface as a full broker.
The native NIO2 test needs the not-yet-merged Java async TCP branch and
NETWORK permission. Java is used only as a compiler integration/test client,
not a NATS broker or data-plane fallback.

Require exact source head/tree, original Atto/JUnit blob hashes, nonzero
test steps, parsed JUnit counts, exact socket bytes and guest completion.
Never use cross-organization checkout tokens or assume the test carrier's
commit SHA equals the application repository's commit SHA.

### Automated local exact-head entry point

On a separately authorized local JDK25/GraalVM machine, execute
`bash ci/run-local-native-nio-junit.sh` with the exact source/tree pins
and opt-in environment listed in `docs/native-nio-preface.md`.
This does **not** authorize any private compiler-source transfer or attest
that application GitHub Actions ran a Java compiler.
