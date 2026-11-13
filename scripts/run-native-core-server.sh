#!/usr/bin/env bash
# Launch actual Atto guest through Java/GraalVM compiler. Not a host router.
set -euo pipefail
compiler="$(cd "$1" && pwd -P)"
repo="$(cd "$(dirname "$0")/.." && pwd -P)"
: "$ATTO_JDK"
classpath="$(cd "$compiler" && mvn -B -q -o dependency:build-classpath -Dmdep.outputFile=/dev/stdout)"
options=(-XX:-DontCompileHugeMethods --enable-native-access=ALL-UNNAMED)
if [[ -n "${ATTO_GRAAL_UP:-}" ]]; then
  options+=(-XX:+UnlockExperimentalVMOptions -XX:+EnableJVMCI
            "--upgrade-module-path=$ATTO_GRAAL_UP")
fi
if [[ -n "${ATTO_NATIVE_THREAD_LIB:-}" ]]; then
  test -f "$ATTO_NATIVE_THREAD_LIB"
  options+=("-Dores.thread.native.path=$ATTO_NATIVE_THREAD_LIB")
fi
exec "$ATTO_JDK/bin/java" "${options[@]}" \
  -cp "$compiler/target/classes:$classpath" \
  dev.oreslang.launcher.OresMain \
  --allow=NETWORK,ACTOR_SPAWN "$repo/src/native_core_server.atto"
