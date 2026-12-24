# NATS UNSUB [max] validation

The complete Atto Core server in `src/server.atto` accepts `UNSUB <sid> [max]`. A supplied `max` is an **ASCII nonnegative decimal**, at most ten digits long. A missing max means immediate unsubscribe; zero explicitly means immediate unsubscribe. Nondecimal, negative and overlong tokens must not mutate subscriptions.

Previously, `parse_count` returned `-1` on malformed input, but the router interpreted any count below the delivered count as a request to remove the subscription. The reader now rejects malformed max values and emits `-ERR` through the existing error-and-close path **before** sending a router UNSUB operation.

`tools/nats-conformance/src/main.rs` checks negative, nonnumeric and overlong values over the TCP wire. These tests must be run against both an independent official NATS reference and the exact, compiled `src/server.atto` program. They are not source-level unit tests and do not validate the smaller `src/native_core_server.atto` slice (which currently supports only immediate `UNSUB <sid>`).

**Evidence pending:** no new compiled-Atto or official-nats-server conformance run has been executed for this patch. Existing 31-check historical results do not establish correctness of this change.
