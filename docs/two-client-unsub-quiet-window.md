# Two-client NATS unsubscribe observation hardening

The independent Rust client in `tools/tcp-interop/src/lib.rs` is an
**acceptance probe**, never a NATS broker or proof that an Atto guest ran.

## Finding

The old `probe_two_clients` sent SUB, confirmed a PONG on the subscriber,
published a binary message from a second client, checked exact MSG delivery,
then sent UNSUB and used two PING/PONG barriers to check that the next
publication was not delivered. It returned success immediately after the
last subscriber PONG. A faulty asynchronous router could enqueue the
second MSG slightly **after** that PONG. This is a false-positive window.

## Fix

Following the existing barriers, retain the subscriber socket for a
bounded **250 ms quiet observation window**. During the window:

- A delivered `MSG`, unsolicited `PONG`, `-ERR`, any other frame,
  partial INFO, or a disconnected peer fails closed.
- Well-formed asynchronous `INFO {...}\r\n` announcements are tolerated
  without treating them as subscription delivery.
- Timeouts with no buffered unexpected bytes pass; a partially buffered
  announcement cannot be ignored just because the deadline elapsed.
- Restore the normal socket read timeout after a successful quiet interval.
- Read length and buffering remain bounded by the existing 4096-byte
  CRLF line reader. The window is bounded by elapsed wall-clock time, and
  the INFO parser still only validates the existing shape, not full JSON.

Three Rust loopback-socket fixtures verify (1) a delayed MSG **after**
an apparently correct PONG is rejected, (2) INFO followed by a live
quiet peer is accepted, and (3) premature EOF is rejected.

## Important limitations

250 ms is an observation window, **not a mathematical proof** that
delivery cannot occur afterward. A real compiler/runtime receipt, exact
Atto broker binary SHA-256 and source tree, authenticated sessions,
generation-fenced router enqueue, eventual-delivery bounds, and official
NATS client interoperability are separate gates.

This patch intentionally leaves all Atto `state{}`, `critical`,
session capability, and network parsing source unchanged.
The Rust tests demonstrate only the probe's own fail-closed behavior.
No two-client Atto guest was executed by this change.
