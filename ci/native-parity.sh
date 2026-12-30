#!/usr/bin/env bash
# Build a real guest from a SHA-verified public compiler, then exercise TCP.
set -euo pipefail
test "$(git rev-parse HEAD)" = "$DEMO_REVISION"
git rev-parse HEAD HEAD^{tree}
fetch_exact() {
    local repo="$1" revision="$2" tree="$3" destination="$4"
    git init -q "$destination"
    git -C "$destination" remote add origin "https://github.com/atto-lang/$repo.git"
    git -C "$destination" fetch -q --depth=1 origin "$revision"
    git -C "$destination" checkout -q --detach FETCH_HEAD
    test "$(git -C "$destination" rev-parse HEAD)" = "$revision"
    test "$(git -C "$destination" rev-parse HEAD^{tree})" = "$tree"
    test -z "$(git -C "$destination" status --porcelain)"
}
compiler_root="$RUNNER_TEMP/compiler"
output="$RUNNER_TEMP/nats"
mkdir -p "$output"
fetch_exact "$COMPILER_REPOSITORY" "$COMPILER_REVISION" "$COMPILER_TREE" "$compiler_root"
runtime_root="$compiler_root"
if [[ "$BACKEND" == cranelift ]]; then
    runtime_root="$RUNNER_TEMP/runtime"
    fetch_exact atto-source.llvm "$RUNTIME_REVISION" "$RUNTIME_TREE" "$runtime_root"
fi
source="$GITHUB_WORKSPACE/src/server.atto"
case "$BACKEND" in
    cranelift)
        (cd "$compiler_root" && cargo build --locked --bin orescranelift)
        compiler="$compiler_root/target/debug/orescranelift"
        "$compiler" check-nominal-source-v1 "$source"
        "$compiler" emit-hosted-nominal-object-v1 "$source" > "$output/guest.o"
        bash "$runtime_root/scripts/build-native-source-cli.sh" "$output/guest.o" "$output/native"
        cat "$output/native/build-receipt.json"
        binary="$output/native/native-cli"
        ;;
    llvm)
        (cd "$compiler_root" && cargo build --locked --manifest-path nominal-compiler/Cargo.toml --bin atto-llvm)
        compiler="$compiler_root/nominal-compiler/target/debug/atto-llvm"
        "$compiler" --check-nominal-source-v1 "$source"
        "$compiler" --emit-nominal-llvm-v1 "$source" -o "$output/guest.ll"
        clang -O2 -x ir -c "$output/guest.ll" -o "$output/guest.o"
        bash "$runtime_root/scripts/build-native-source-cli.sh" "$output/guest.o" "$output/native"
        cat "$output/native/build-receipt.json"
        binary="$output/native/native-cli"
        ;;
    net)
        sudo apt-get update
        sudo apt-get install -y --no-install-recommends libsqlite3-dev
        (cd "$compiler_root" && dotnet run -c Release --project verification/Ores.Net.Tests)
        project="$compiler_root/compiler/Ores.Net.Compiler"
        runtime="$compiler_root/runtime/Ores.Net.Runtime.Http/Ores.Net.Runtime.Http.csproj"
        mkdir -p "$output/generated"
        (cd "$compiler_root" && dotnet build "$project" -c Release)
        (cd "$compiler_root" && dotnet run --project "$project" -c Release --no-build -- \
            emit-owned-nominal-modules-csharp "$source" --root "$GITHUB_WORKSPACE" \
            --out "$output/generated/NominalProgram.g.cs") > "$output/source-receipt.json"
        cat "$output/source-receipt.json"
        grep -q 'public static async Task<long> RunAsync()' "$output/generated/NominalProgram.g.cs"
        cat > "$output/generated/Program.cs" <<'CS'
return checked((int)await Oreslang.Generated.NominalProgram.RunAsync());
CS
        cat > "$output/generated/AttoGuest.csproj" <<XML
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net10.0</TargetFramework>
    <PublishAot>true</PublishAot>
    <SelfContained>true</SelfContained>
    <StripSymbols>true</StripSymbols>
  </PropertyGroup>
  <ItemGroup><ProjectReference Include="$runtime" /></ItemGroup>
</Project>
XML
        sha256sum "$output/generated/NominalProgram.g.cs"
        dotnet publish "$output/generated/AttoGuest.csproj" -c Release -r linux-x64 -o "$output/native"
        binary="$output/native/AttoGuest"
        ;;
    *) echo "Unknown backend: $BACKEND" >&2; exit 2 ;;
esac
test -x "$binary"
sha256sum "$binary"
cargo build --release --locked --offline --manifest-path tools/nats-conformance/Cargo.toml
client="$GITHUB_WORKSPACE/tools/nats-conformance/target/release"
pid=
stop_guest() {
    if [[ -n "$pid" ]]; then
        kill -TERM "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
}
trap stop_guest EXIT
for carriers in 1 4; do
    ATTO_ROOT_CARRIERS="$carriers" "$binary" --allow-net-listen=127.0.0.1:4223 \
        > "$output/server-$carriers.stdout" 2> "$output/server-$carriers.stderr" &
    pid=$!
    ready=0
    for attempt in {1..100}; do
        if nc -z 127.0.0.1 4223; then ready=1; break; fi
        kill -0 "$pid"
        sleep .1
    done
    test "$ready" = 1
    "$client/nats_conformance" 127.0.0.1:4223
    "$client/nats_lifecycle" 127.0.0.1:4223
    "$client/nats_bench" pubsub 127.0.0.1:4223 --pubs 1 --subs 2 --msgs 10000 --size 32
    "$client/nats_bench" pubsub 127.0.0.1:4223 --pubs 1 --subs 2 --msgs 100000 --size 32 --window 4096
    "$client/nats_bench" reqrep 127.0.0.1:4223 --requests 1000 --size 32
    kill -TERM "$pid"
    status=0
    wait "$pid" || status=$?
    pid=
    test "$status" = 143
    test ! -s "$output/server-$carriers.stderr"
done
