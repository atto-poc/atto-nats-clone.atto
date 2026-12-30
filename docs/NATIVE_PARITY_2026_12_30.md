# Native core parity and performance, 2026-12-30

Actual source `src/server.atto` revision
`9cdd49ea9ceba51295b76cc6b210227fb0cf4c22` with canonical namespace and
declared package. Subsequent CI/documentation commits preserve its bytes.
The executable contains source-owned protocol parsing, subscription
matching, queue selection, binary MSG encoding, generation-fenced slot
reuse, and bounded outbox accounting. The runtime provides generic
Bytes, TCP, channels, source task scopes and timers.

| Backend | Compiler revision | Shared runtime |
|---|---|---|
| LLVM | `b32e650b58c84bc59cdf9a55a3560f6d56b81c0a` | `7120cab91f03cfa5e05005b4673d8de81ebc1805` |
| Cranelift | `c2970facb4bb3cece22f3c8db94fc2800a66258f` | `7120cab91f03cfa5e05005b4673d8de81ebc1805` |
| .NET NativeAOT | `70694d02d49e6f4b694721f4e68d2190558fa022` | same |

Actual native Linux x86-64 build and protocol execution passed all three
lanes in [52741802760](https://github.com/atto-poc/atto-nats-clone.atto/actions/runs/52741802760).
All 34 protocol tests passed locally at one and four root carriers on all
three; each also passed the independent reconnect/fanout/slow consumer
lifecycle tests. Independent affine TCP/Bytes source conformance and
ownership rejection controls passed; the LLVM actual guest and runtime
also passed ASan/UBSan at both carrier counts with leak sanitizer disabled
on macOS. Official NATS v2.10.26 passed the original 31 protocol checks
and all three extended lifecycle tests with a 4 MiB pending budget.
The three extra invalid UNSUB limit checks deliberately require
stricter rejection than observed in that official release.

## Comparative local performance

macOS ARM64, 24 fresh server trials (three per backend/carrier), each with
an unpaced 10,000-message burst, 100,000-message delivery-credit paced
workload (window 4,096), and 10,000 sequential request/replies. One
publisher, two subscribers, 32 payload bytes. The benchmark verifies
every MSG header, payload and CRLF. All 72 workloads passed, totaling
2.64 million publishes, 5.28 million subscriber deliveries and 240,000
request/replies. All native server exits were SIGTERM143 with empty stderr.
Official NATS exited 1 following its logged normal shutdown, using the
same 4 MiB pending and 1 MB payload caps and GOMAXPROCS set to 1 or 4.

| Backend | Carriers | Unpaced publishes/s | Paced publishes/s | Request/replies/s | Request p95 µs | Peak RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| LLVM | 1 | 132795 | 135560 | 13750 | 87 | 8.73 |
| LLVM | 4 | 133606 | 137031 | 13341 | 88 | 8.77 |
| Cranelift | 1 | 131295 | 134438 | 12912 | 92 | 8.64 |
| Cranelift | 4 | 131540 | 135192 | 13350 | 89 | 8.73 |
| .NET | 1 | 438118 | 503093 | 12881 | 91 | 20.44 |
| .NET | 4 | 372024 | 420217 | 2700 | 418 | 19.70 |
| Official | 1 | 4268107 | 4405804 | 27937 | 45 | 20.47 |
| Official | 4 | 3013031 | 3306869 | 23051 | 52 | 21.55 |

Medians of three trials. Subscriber delivery rate is twice the publish
rate. .NET leads Atto publish throughput; LLVM leads one-carrier
request/reply, and Cranelift and LLVM are nearly tied at four carriers.
Official NATS remains substantially faster. These results are below
the historical 70% throughput target.

The unpaced 100,000-message overload previously evicted a subscriber
under the deliberate 4 MiB bound. Paced delivery-credit limits the
healthy subscriber backlog while demonstrating sustained actual delivery.
The slow-consumer test separately proves eviction under overload.
The trials use the final .NET binary and the original LLVM and Cranelift
binaries whose emitted optimized objects were confirmed byte-identical
after the namespace-only source/compiler correction. Every trial records
the binary hash and original build pin.

Build and invoke the independent Rust clients against a running native
guest:

```sh
cargo build --release --locked --offline --manifest-path tools/nats-conformance/Cargo.toml
tools/nats-conformance/target/release/nats_conformance 127.0.0.1:4223
tools/nats-conformance/target/release/nats_lifecycle 127.0.0.1:4223
tools/nats-conformance/target/release/nats_bench pubsub 127.0.0.1:4223 --pubs 1 --subs 2 --msgs 100000 --size 32 --window 4096
tools/nats-conformance/target/release/nats_bench reqrep 127.0.0.1:4223 --requests 10000 --size 32
```

The caller must explicitly grant the compiled guest permission to listen
on 127.0.0.1:4223. This is a bounded unauthenticated local demonstration.
