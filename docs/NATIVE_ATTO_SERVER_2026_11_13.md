# Native AttoLang NATS core server: executed evidence, 2026-11-13

`src/server.atto` is a NATS core server written in AttoLang. The runtime provides only the spec chapter 26 primitives: async TCP with split read/write halves, `Bytes`, channels and timers. Everything protocol-level is AttoLang code:

- line framing;
- `CONNECT`/`PUB`/`SUB`/`UNSUB`/`PING` parsing;
- subject validation and wildcard matching;
- queue-group selection;
- `MSG` encoding.

There is no host-language bridge or oracle in the path.

## Architecture

- **Per connection:** the accept loop splits each connection into a read half and a write half. A reader task parses the client's protocol. A writer task drains that client's bounded outbox, coalescing everything already queued into one write, as nats-server does.
- **Router:** one task exclusively owns all subscriptions and per-client flags; there is no shared mutable memory. Readers send it requests in order, and it writes `MSG`/`PONG`/`+OK`/`-ERR` frames to the outboxes.
- **Ordering:** `PING` goes through the router, so a `PONG` never overtakes messages caused by the same client's earlier publishes. That is the flush guarantee clients rely on.
- **Failure handling:** the server runs in a supervised task scope, so a failing session can't cancel the router or other sessions. A failed write (peer gone, or a slow consumer past the 10 s write deadline) drops that client at the router and drains its outbox, so the router never blocks on a dead client. A read error is handled like end of stream.
- **Supported:**
  - `INFO`;
  - `CONNECT` with `verbose` (default true, as nats-server), `echo`, and `pedantic` (PUB subject validation, as nats-server);
  - `PUB`, `SUB` with queue groups, `UNSUB [max]`, `PING`/`PONG`;
  - wildcards `*` and `>`;
  - request-reply through reply subjects;
  - max payload 1,000,000 bytes.
- **Not supported:** headers (`HPUB`), auth/TLS, clustering, JetStream.
- **Known gap:** there's no try-send primitive yet. A consumer that is slow but still within its write deadline back-pressures the router, where nats-server would buffer per client and disconnect it.

## Compiler

Java/GraalVM backend, `oreslang-source.java` main plus two fixes found while writing this server:

| PR | Fix |
| --- | --- |
| #3069 | Destructured `Tuple[...]` elements keep their own Copy/Move kind |
| #3074 | Remove the implicit 10 s socket read timeout, which failed every idle session |

Runtime: Labs OpenJDK 25 (jvmci-25.3) with Graal 25.3.4.1, Truffle optimizing runtime active, `-XX:-DontCompileHugeMethods`.

## Conformance

`tools/nats-conformance` is a std-only Rust crate. `nats_conformance` runs 31 black-box checks:

- verbose and default CONNECT;
- exact `MSG` framing, empty payloads, wildcard matching, cross-client delivery;
- request-reply;
- queue groups: each message delivered exactly once, load spread, plain subscribers see every message;
- `UNSUB` and auto-`UNSUB` after max, `echo:false`;
- fragmented frames, a 500 KB payload containing CR/LF, 200 pipelined messages kept in order;
- framing traps (vectors mined from earlier PRs #16 and #28): a payload containing `PING\r\n`, a zero-length message followed by a binary CRLF payload;
- subject edge cases: `>` needs at least one token, `*` matches one token, a literal `cr*` token;
- error replies.

```sh
cargo build --release --offline --manifest-path tools/nats-conformance/Cargo.toml
tools/nats-conformance/target/release/nats_conformance 127.0.0.1:4222   # nats-server 2.15.3: 31 passed, 0 failed
tools/nats-conformance/target/release/nats_conformance 127.0.0.1:4223   # AttoNATS:          31 passed, 0 failed
```

## Throughput and latency

`tools/nats-conformance/target/release/nats_bench`: loopback, same machine, 16-byte payloads. Throughput counts end-to-end delivery (timed until every subscriber has every message), not publish acceptance. Results:

Java main `239151bcc9`, nats-server 2.15.3 measured in the same session. Median of 3 trials:

| Workload | nats-server | AttoNATS (Java JIT) | Ratio |
| --- | ---: | ---: | ---: |
| 1 publisher → 1 subscriber, delivered msg/s | 3,797,305 | 16,826 | 0.44% |
| 1 publisher → 5 subscribers, delivered msg/s | 3,446,450 | 23,878 | 0.69% |
| 4 publishers → 4 subscribers, delivered msg/s | 5,548,877 | 21,818 | 0.39% |
| Request-reply round trips/s | 23,763 | 4,110 | 17.3% |
| Request-reply latency p50 / p99 | 41 / 54 µs | 237 / 306 µs | — |

```sh
nats_bench pubsub 127.0.0.1:PORT --pubs P --subs S --msgs N --size 16
nats_bench reqrep 127.0.0.1:PORT --requests N --size 16
```

**The 70% target is not met.** Request-reply round trips track the Redis result (about 17%), which is the Java backend's tree-walking evaluator ceiling. Fan-out is two orders of magnitude lower: nats-server routes a message with a few native instructions per subscriber, while each AttoNATS message passes through about five interpreted steps (reader parse, router match, channel, writer, write). The structural fix is the evaluator rewrite (frame slots and Truffle nodes); AttoLang-level batching only helps at the margin.

## Parity gaps for this program

- **LLVM main:** no `while`/`loop` beyond counted `for`, no `List`/`string`/`Bytes`, no `async`/`await`, no channels or tasks.
- **.NET main:** compiles one checked-i64 function only.
