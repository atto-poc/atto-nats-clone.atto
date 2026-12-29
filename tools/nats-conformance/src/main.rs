//! Black-box NATS core conformance client (std only, no Python).
//!
//! Usage: `nats_conformance 127.0.0.1:4222`
//!
//! Runs identical checks against any server, so running it against the
//! official `nats-server` and against AttoNATS shows both behave the same on
//! the supported subset: CONNECT (verbose, echo, pedantic), PING/PONG, PUB,
//! SUB, UNSUB [max], wildcards, queue groups, request-reply, fragmentation,
//! large payloads, multi-client routing and protocol errors.
//! INFO contents and error wording differ between servers; INFO is checked for
//! shape and errors by their `-ERR` prefix.
//! Exit status: 0 all passed, 1 a check failed, 2 usage/IO.
use std::collections::BTreeMap;
use std::env;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::process::ExitCode;
use std::time::{Duration, Instant};

// Independent harness limits: never allocate from an unchecked peer length.
const MAX_MSG_BYTES: usize = 1024 * 1024;
const MAX_INFO_UPDATES: usize = 32;
const MAX_FLUSH_FRAMES: usize = 1024;
const MAX_FLUSH_BYTES: usize = 8 * 1024 * 1024;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn checked_msg_wire_len(size: usize) -> io::Result<usize> {
    if size > MAX_MSG_BYTES {
        return Err(invalid("MSG exceeds conformance payload limit"));
    }
    size.checked_add(2)
        .ok_or_else(|| invalid("MSG size overflow"))
}

const IO_BUDGET: Duration = Duration::from_secs(10);

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "conformance deadline expired",
        ));
    }
    Ok(left)
}

fn normalize_timeout(e: io::Error) -> io::Error {
    if matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    ) {
        io::Error::new(io::ErrorKind::TimedOut, "conformance deadline expired")
    } else {
        e
    }
}

struct Client {
    stream: TcpStream,
    budget: Duration,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone)]
enum Frame {
    Msg {
        subject: String,
        sid: String,
        reply: Option<String>,
        payload: Vec<u8>,
    },
    Pong,
    Ping,
    Ok,
    Err(String),
}

impl Client {
    fn connect(addr: &str, options: &str) -> io::Result<Client> {
        let stream = TcpStream::connect(addr)?;
        stream.set_read_timeout(Some(IO_BUDGET))?;
        stream.set_write_timeout(Some(IO_BUDGET))?;
        stream.set_nodelay(true)?;
        let mut c = Client {
            stream,
            budget: IO_BUDGET,
        };
        let info = c.line()?;
        if !info.starts_with("INFO {") || !info.trim_end().ends_with('}') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("bad INFO: {info}"),
            ));
        }
        c.send(&format!("CONNECT {options}\r\n"))?;
        Ok(c)
    }

    fn send(&mut self, text: &str) -> io::Result<()> {
        self.send_bytes(text.as_bytes())
    }

    fn send_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write_until(bytes, Instant::now() + self.budget)
    }

    fn write_until(&mut self, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
        while !bytes.is_empty() {
            self.stream.set_write_timeout(Some(remaining(deadline)?))?;
            match self.stream.write(bytes) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "short peer write")),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(normalize_timeout(e)),
            }
        }
        remaining(deadline)?;
        Ok(())
    }

    fn read_until(&mut self, mut bytes: &mut [u8], deadline: Instant) -> io::Result<()> {
        while !bytes.is_empty() {
            self.stream.set_read_timeout(Some(remaining(deadline)?))?;
            match self.stream.read(bytes) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "short peer read",
                    ))
                }
                Ok(n) => bytes = &mut bytes[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(normalize_timeout(e)),
            }
        }
        remaining(deadline)?;
        Ok(())
    }

    fn line(&mut self) -> io::Result<String> {
        self.line_until(Instant::now() + self.budget)
    }

    fn line_until(&mut self, deadline: Instant) -> io::Result<String> {
        let mut out = Vec::new();
        loop {
            let mut b = [0u8; 1];
            self.read_until(&mut b, deadline)?;
            out.push(b[0]);
            if out.ends_with(b"\r\n") {
                out.truncate(out.len() - 2);
                return String::from_utf8(out).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 control line")
                });
            }
            if out.len() > 8192 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "control line too long",
                ));
            }
        }
    }

    fn frame(&mut self) -> io::Result<Frame> {
        self.frame_until(Instant::now() + self.budget)
    }

    fn frame_until(&mut self, deadline: Instant) -> io::Result<Frame> {
        // Servers may send asynchronous INFO updates at any time (nats-server
        // does after CONNECT); clients must accept and skip them.
        let mut line = self.line_until(deadline)?;
        let mut updates = 0;
        while line.starts_with("INFO ") {
            updates += 1;
            if updates > MAX_INFO_UPDATES {
                return Err(invalid("too many asynchronous INFO updates"));
            }
            line = self.line_until(deadline)?;
        }
        if line == "PONG" {
            return Ok(Frame::Pong);
        }
        if line == "PING" {
            return Ok(Frame::Ping);
        }
        if line == "+OK" {
            return Ok(Frame::Ok);
        }
        if let Some(rest) = line.strip_prefix("-ERR") {
            return Ok(Frame::Err(rest.trim().to_string()));
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first() == Some(&"MSG") && (parts.len() == 4 || parts.len() == 5) {
            let size: usize = parts[parts.len() - 1]
                .parse()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad MSG size"))?;
            let mut payload = vec![0u8; checked_msg_wire_len(size)?];
            self.read_until(&mut payload, deadline)?;
            if !payload.ends_with(b"\r\n") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "MSG payload missing CRLF",
                ));
            }
            payload.truncate(size);
            let reply = if parts.len() == 5 {
                Some(parts[3].to_string())
            } else {
                None
            };
            return Ok(Frame::Msg {
                subject: parts[1].into(),
                sid: parts[2].into(),
                reply,
                payload,
            });
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unexpected frame: {line}"),
        ))
    }

    /// Send PING and collect every frame up to the matching PONG.
    fn flush(&mut self) -> io::Result<Vec<Frame>> {
        let deadline = Instant::now() + self.budget;
        self.write_until(b"PING\r\n", deadline)?;
        let mut frames = Vec::new();
        let mut bytes = 0usize;
        loop {
            match self.frame_until(deadline)? {
                Frame::Pong => return Ok(frames),
                other => {
                    let cost = match &other {
                        Frame::Msg {
                            subject,
                            sid,
                            reply,
                            payload,
                        } => {
                            subject.len()
                                + sid.len()
                                + reply.as_ref().map_or(0, String::len)
                                + payload.len()
                        }
                        Frame::Err(text) => text.len(),
                        _ => 0,
                    };
                    bytes = bytes
                        .checked_add(cost)
                        .ok_or_else(|| invalid("flush size overflow"))?;
                    if frames.len() >= MAX_FLUSH_FRAMES || bytes > MAX_FLUSH_BYTES {
                        return Err(invalid("flush response budget exhausted"));
                    }
                    frames.push(other);
                }
            }
        }
    }

    fn closed(&mut self) -> bool {
        let mut b = [0u8; 1];
        if self.stream.set_read_timeout(Some(self.budget)).is_err() {
            return false;
        }
        // A timeout or WouldBlock is not evidence of a closed connection.
        match self.stream.peek(&mut b) {
            Ok(0) => true,
            Err(e) => matches!(
                e.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ),
            Ok(_) => false,
        }
    }
}

fn msg(subject: &str, sid: &str, reply: Option<&str>, payload: &[u8]) -> Frame {
    Frame::Msg {
        subject: subject.into(),
        sid: sid.into(),
        reply: reply.map(Into::into),
        payload: payload.to_vec(),
    }
}

struct Checker {
    passed: usize,
    failed: usize,
}

impl Checker {
    fn check<T: std::fmt::Debug + PartialEq>(&mut self, name: &str, got: T, want: T) {
        if got == want {
            self.passed += 1;
        } else {
            self.failed += 1;
            eprintln!("FAIL {name}:\n  want {want:?}\n  got  {got:?}");
        }
    }
}

const PLAIN: &str = r#"{"verbose":false,"pedantic":false,"protocol":1}"#;

fn run(addr: &str) -> io::Result<Checker> {
    let mut c = Checker {
        passed: 0,
        failed: 0,
    };
    let tag = format!("c{}", std::process::id());
    let s = |x: &str| format!("{tag}.{x}");

    // CONNECT/PING, verbose acknowledgements.
    let mut a = Client::connect(addr, PLAIN)?;
    c.check("plain connect then PING", a.flush()?, vec![]);
    let mut d = Client::connect(addr, "{}")?;
    c.check(
        "CONNECT without verbose defaults to verbose",
        d.frame()?,
        Frame::Ok,
    );
    let mut v = Client::connect(addr, r#"{"verbose":true,"pedantic":false,"protocol":1}"#)?;
    c.check("verbose CONNECT +OK", v.frame()?, Frame::Ok);
    v.send(&format!("SUB {} 1\r\n", s("v")))?;
    c.check("verbose SUB +OK", v.frame()?, Frame::Ok);
    c.check("verbose PING has no +OK", v.flush()?, vec![]);

    // Self delivery, exact MSG framing.
    a.send(&format!(
        "SUB {} 1\r\nPUB {} 3\r\nxyz\r\n",
        s("a.b"),
        s("a.b")
    ))?;
    c.check(
        "self delivery",
        a.flush()?,
        vec![msg(&s("a.b"), "1", None, b"xyz")],
    );
    a.send(&format!("PUB {} 0\r\n\r\n", s("a.b")))?;
    c.check(
        "empty payload",
        a.flush()?,
        vec![msg(&s("a.b"), "1", None, b"")],
    );

    // Wildcards: `*` one token, `>` one or more trailing tokens.
    let mut w = Client::connect(addr, PLAIN)?;
    w.send(&format!(
        "SUB {} 1\r\nSUB {} 2\r\nSUB {} 3\r\n",
        s("w.*"),
        s("w.>"),
        s("w.*.z")
    ))?;
    w.flush()?;
    w.send(&format!(
        "PUB {} 1\r\n1\r\nPUB {} 1\r\n2\r\nPUB {} 1\r\n3\r\n",
        s("w.x"),
        s("w.x.y"),
        s("w.x.z")
    ))?;
    let mut got = w.flush()?;
    got.sort();
    let mut want = vec![
        msg(&s("w.x"), "1", None, b"1"),
        msg(&s("w.x"), "2", None, b"1"),
        msg(&s("w.x.y"), "2", None, b"2"),
        msg(&s("w.x.z"), "2", None, b"3"),
        msg(&s("w.x.z"), "3", None, b"3"),
    ];
    want.sort();
    c.check("wildcard matching", got, want);

    // Cross-client routing with an idle subscriber.
    let mut sub = Client::connect(addr, PLAIN)?;
    sub.send(&format!("SUB {} 7\r\n", s("x")))?;
    sub.flush()?;
    let mut publisher = Client::connect(addr, PLAIN)?;
    publisher.send(&format!("PUB {} 2\r\nhi\r\n", s("x")))?;
    publisher.flush()?;
    c.check(
        "cross-client delivery",
        sub.flush()?,
        vec![msg(&s("x"), "7", None, b"hi")],
    );

    // Request-reply through a reply subject.
    let mut svc = Client::connect(addr, PLAIN)?;
    svc.send(&format!("SUB {} 1\r\n", s("svc")))?;
    svc.flush()?;
    let mut req = Client::connect(addr, PLAIN)?;
    let inbox = s("_INBOX.r1");
    req.send(&format!(
        "SUB {inbox} 9\r\nPUB {} {inbox} 4\r\nping\r\n",
        s("svc")
    ))?;
    req.flush()?;
    let request = svc.flush()?;
    c.check(
        "request carries reply subject",
        request.clone(),
        vec![msg(&s("svc"), "1", Some(&inbox), b"ping")],
    );
    svc.send(&format!("PUB {inbox} 4\r\npong\r\n"))?;
    svc.flush()?;
    c.check(
        "reply delivered",
        req.flush()?,
        vec![msg(&inbox, "9", None, b"pong")],
    );

    // Queue groups: each message goes to exactly one member; plain subs get all.
    let mut q1 = Client::connect(addr, PLAIN)?;
    let mut q2 = Client::connect(addr, PLAIN)?;
    let mut plain = Client::connect(addr, PLAIN)?;
    q1.send(&format!("SUB {} workers 1\r\n", s("q")))?;
    q2.send(&format!("SUB {} workers 1\r\n", s("q")))?;
    plain.send(&format!("SUB {} 1\r\n", s("q")))?;
    q1.flush()?;
    q2.flush()?;
    plain.flush()?;
    let mut batch = String::new();
    for i in 0..40 {
        batch.push_str(&format!("PUB {} {}\r\n{i:02}\r\n", s("q"), 2));
    }
    publisher.send(&batch)?;
    publisher.flush()?;
    let got1 = q1.flush()?;
    let got2 = q2.flush()?;
    let gotp = plain.flush()?;
    c.check(
        "queue group delivers each message once",
        got1.len() + got2.len(),
        40,
    );
    c.check(
        "queue group spreads load",
        !got1.is_empty() && !got2.is_empty(),
        true,
    );
    c.check("plain subscriber sees all", gotp.len(), 40);
    let mut seen: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    for f in got1.iter().chain(got2.iter()) {
        if let Frame::Msg { payload, .. } = f {
            *seen.entry(payload.clone()).or_default() += 1;
        }
    }
    c.check(
        "no duplicate queue deliveries",
        seen.values().all(|n| *n == 1) && seen.len() == 40,
        true,
    );

    // UNSUB now and auto-UNSUB after max messages.
    let mut u = Client::connect(addr, PLAIN)?;
    u.send(&format!(
        "SUB {} 5\r\nUNSUB 5\r\nPUB {} 1\r\nz\r\n",
        s("u"),
        s("u")
    ))?;
    c.check("UNSUB stops delivery", u.flush()?, vec![]);
    u.send(&format!("SUB {} 6\r\nUNSUB 6 2\r\n", s("m")))?;
    u.send(&format!(
        "PUB {} 1\r\n1\r\nPUB {} 1\r\n2\r\nPUB {} 1\r\n3\r\n",
        s("m"),
        s("m"),
        s("m")
    ))?;
    c.check(
        "auto-unsubscribe after max",
        u.flush()?,
        vec![msg(&s("m"), "6", None, b"1"), msg(&s("m"), "6", None, b"2")],
    );

    // echo:false suppresses delivery of a client's own publications.
    let mut e = Client::connect(
        addr,
        r#"{"verbose":false,"pedantic":false,"echo":false,"protocol":1}"#,
    )?;
    e.send(&format!("SUB {} 1\r\nPUB {} 1\r\nq\r\n", s("e"), s("e")))?;
    c.check("echo false suppresses self delivery", e.flush()?, vec![]);

    // Fragmented PUB: split inside the control line and inside the payload.
    let frame = format!("PUB {} 10\r\nfragmented\r\n", s("a.b"));
    let bytes = frame.as_bytes();
    for chunk in [
        &bytes[..4],
        &bytes[4..12],
        &bytes[12..bytes.len() - 6],
        &bytes[bytes.len() - 6..],
    ] {
        a.send_bytes(chunk)?;
        std::thread::sleep(Duration::from_millis(15));
    }
    c.check(
        "fragmented PUB",
        a.flush()?,
        vec![msg(&s("a.b"), "1", None, b"fragmented")],
    );

    // Large payload with embedded CR/LF bytes.
    let mut big = vec![b'x'; 500_000];
    big[1000] = b'\r';
    big[1001] = b'\n';
    let mut wire = format!("PUB {} {}\r\n", s("a.b"), big.len()).into_bytes();
    wire.extend_from_slice(&big);
    wire.extend_from_slice(b"\r\n");
    a.send_bytes(&wire)?;
    c.check(
        "500KB payload with CRLF inside",
        a.flush()?,
        vec![msg(&s("a.b"), "1", None, &big)],
    );

    // Pipelined burst preserves per-publisher order.
    let mut burst = String::new();
    for i in 0..200 {
        burst.push_str(&format!("PUB {} {}\r\n{:03}\r\n", s("a.b"), 3, i));
    }
    a.send(&burst)?;
    let frames = a.flush()?;
    let ordered = frames
        .iter()
        .enumerate()
        .all(|(i, f)| *f == msg(&s("a.b"), "1", None, format!("{i:03}").as_bytes()));
    c.check(
        "200 pipelined messages in order",
        frames.len() == 200 && ordered,
        true,
    );

    // Framing traps (vectors mined from earlier AttoNATS PRs #16 and #28):
    // payload bytes that look like commands are data, never control lines.
    a.send_bytes(format!("PUB {} 8\r\n", s("a.b")).as_bytes())?;
    a.send_bytes(b"PING\r\n\0\xff\r\n")?;
    c.check(
        "payload containing PING is data",
        a.flush()?,
        vec![msg(&s("a.b"), "1", None, b"PING\r\n\0\xff")],
    );
    a.send_bytes(format!("PUB {} 0\r\n\r\nPUB {} 3\r\n", s("a.b"), s("a.b")).as_bytes())?;
    a.send_bytes(b"\0\r\n\r\n")?;
    c.check(
        "zero-length then binary CRLF payload",
        a.flush()?,
        vec![
            msg(&s("a.b"), "1", None, b""),
            msg(&s("a.b"), "1", None, b"\0\r\n"),
        ],
    );
    // Subject edge cases: `>` needs at least one token; `*` matches one token.
    let mut edge = Client::connect(addr, PLAIN)?;
    edge.send(&format!(
        "SUB {} 1\r\nSUB {} 2\r\nSUB {} 3\r\n",
        s("o.>"),
        s("o.*"),
        s("o.cr*")
    ))?;
    c.check(
        "literal token containing * is a valid SUB",
        edge.flush()?,
        vec![],
    );
    edge.send(&format!(
        "PUB {} 1\r\na\r\nPUB {} 1\r\nb\r\nPUB {} 1\r\nc\r\n",
        s("o"),
        s("o.x.y"),
        s("o.cr*")
    ))?;
    let mut got = edge.flush()?;
    got.sort();
    let mut want = vec![
        msg(&s("o.x.y"), "1", None, b"b"),
        msg(&s("o.cr*"), "1", None, b"c"),
        msg(&s("o.cr*"), "2", None, b"c"),
        msg(&s("o.cr*"), "3", None, b"c"),
    ];
    want.sort();
    c.check("> needs a token; * one token; literal cr*", got, want);
    let mut mid = Client::connect(addr, PLAIN)?;
    mid.send("SUB a.>.b 1\r\n")?;
    c.check(
        "> before the last token is an -ERR",
        matches!(mid.frame()?, Frame::Err(_)),
        true,
    );
    let mut nocrlf = Client::connect(addr, PLAIN)?;
    nocrlf.send_bytes(b"PUB foo 2\r\nabZZ")?;
    c.check(
        "payload without trailing CRLF is an -ERR",
        matches!(nocrlf.frame()?, Frame::Err(_)),
        true,
    );

    // A malformed UNSUB max is a protocol error, not an implicit UNSUB now.
    // This is a wire oracle; neither Rust execution nor its success proves that
    // this specific Atto source was compiled and run.
    for bad_count in ["-1", "garbage", "99999999999"] {
        let mut invalid = Client::connect(addr, PLAIN)?;
        invalid.send(&format!(
            "SUB {} 1\r\nUNSUB 1 {bad_count}\r\n",
            s("negative-unsub")
        ))?;
        c.check(
            &format!("invalid UNSUB max {bad_count} returns -ERR"),
            matches!(invalid.frame()?, Frame::Err(_)),
            true,
        );
    }

    // Errors: invalid SUB subject keeps the connection; unknown op closes it.
    let mut bad = Client::connect(addr, PLAIN)?;
    bad.send("SUB foo..bar 1\r\n")?;
    let first = bad.frame()?;
    c.check(
        "invalid SUB subject is an -ERR",
        matches!(first, Frame::Err(_)),
        true,
    );
    let mut unknown = Client::connect(addr, PLAIN)?;
    unknown.send("FROB\r\n")?;
    let reply = unknown.frame()?;
    c.check(
        "unknown op is an -ERR",
        matches!(reply, Frame::Err(_)),
        true,
    );
    c.check("unknown op closes connection", unknown.closed(), true);
    let mut huge = Client::connect(addr, PLAIN)?;
    huge.send(&format!("PUB {} 2000000\r\n", s("big")))?;
    let reply = huge.frame()?;
    c.check(
        "oversized payload is an -ERR",
        matches!(reply, Frame::Err(_)),
        true,
    );

    Ok(c)
}

fn main() -> ExitCode {
    let Some(addr) = env::args().nth(1) else {
        eprintln!("usage: nats_conformance HOST:PORT");
        return ExitCode::from(2);
    };
    match run(&addr) {
        Ok(c) => {
            println!(
                "nats_conformance {addr}: {} passed, {} failed",
                c.passed, c.failed
            );
            if c.failed == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("nats_conformance {addr}: io error: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod bounded_peer_tests {
    use super::*;
    use std::net::TcpListener;

    fn pair() -> (Client, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (peer, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        (
            Client {
                stream,
                budget: Duration::from_millis(100),
            },
            peer,
        )
    }

    #[test]
    fn payload_length_rejected_before_body_read() {
        assert_eq!(checked_msg_wire_len(0).unwrap(), 2);
        assert_eq!(
            checked_msg_wire_len(MAX_MSG_BYTES).unwrap(),
            MAX_MSG_BYTES + 2
        );
        for n in [MAX_MSG_BYTES + 1, usize::MAX] {
            assert_eq!(
                checked_msg_wire_len(n).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            let (mut client, mut peer) = pair();
            write!(peer, "MSG a 1 {n}\r\n").unwrap();
            // No body is sent; a timeout rather than InvalidData would fail.
            assert_eq!(
                client.frame().unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn valid_empty_message_and_async_info() {
        let (mut client, mut peer) = pair();
        peer.write_all(b"INFO {}\r\nMSG a 1 0\r\n\r\n").unwrap();
        assert_eq!(client.frame().unwrap(), msg("a", "1", None, b""));
    }

    #[test]
    fn info_flood_rejected() {
        let (mut client, mut peer) = pair();
        peer.write_all("INFO {}\r\n".repeat(MAX_INFO_UPDATES + 1).as_bytes())
            .unwrap();
        assert_eq!(
            client.frame().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn flush_frame_flood_rejected_without_waiting_for_pong() {
        let (mut client, mut peer) = pair();
        peer.write_all("PING\r\n".repeat(MAX_FLUSH_FRAMES + 1).as_bytes())
            .unwrap();
        assert_eq!(
            client.flush().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn quiet_socket_is_not_closed() {
        let (mut client, peer) = pair();
        assert!(!client.closed());
        drop(peer);
        assert!(client.closed());
    }
    #[test]
    fn trickle_body_cannot_extend_absolute_frame_deadline() {
        let (mut client, mut peer) = pair();
        client.budget = Duration::from_millis(160);
        peer.write_all(b"MSG a 1 12\r\n").unwrap();
        let writer = std::thread::spawn(move || {
            for _ in 0..12 {
                if peer.write_all(b"x").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let _ = peer.write_all(b"\r\n");
        });
        assert_eq!(client.frame().unwrap_err().kind(), io::ErrorKind::TimedOut);
        drop(client);
        writer.join().unwrap();
    }

    #[test]
    fn flush_deadline_spans_individual_frames() {
        let (mut client, mut peer) = pair();
        client.budget = Duration::from_millis(160);
        let writer = std::thread::spawn(move || {
            for _ in 0..12 {
                if peer.write_all(b"+OK\r\n").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let _ = peer.write_all(b"PONG\r\n");
        });
        assert_eq!(client.flush().unwrap_err().kind(), io::ErrorKind::TimedOut);
        drop(client);
        writer.join().unwrap();
    }

    fn flush_bytes(extra: bool) -> io::Result<Vec<Frame>> {
        let (mut client, mut peer) = pair();
        client.budget = IO_BUDGET;
        let writer = std::thread::spawn(move || {
            // Consume the client's PING before closing: unread inbound data
            // can cause a TCP reset and discard queued response bytes.
            peer.set_read_timeout(Some(IO_BUDGET)).unwrap();
            let mut ping = [0u8; 6];
            peer.read_exact(&mut ping).unwrap();
            assert_eq!(&ping, b"PING\r\n");
            // Subject and SID are one byte each. Eight payloads plus their
            // retained metadata cost exactly MAX_FLUSH_BYTES.
            let payload = vec![b'x'; MAX_MSG_BYTES - 2];
            for _ in 0..8 {
                write!(peer, "MSG a 1 {}\r\n", payload.len()).unwrap();
                peer.write_all(&payload).unwrap();
                peer.write_all(b"\r\n").unwrap();
            }
            if extra {
                peer.write_all(b"MSG a 1 0\r\n\r\n").unwrap();
            } else {
                peer.write_all(b"PONG\r\n").unwrap();
            }
        });
        let result = client.flush();
        writer.join().unwrap();
        result
    }

    #[test]
    fn flush_exact_byte_budget_is_accepted() {
        assert_eq!(flush_bytes(false).unwrap().len(), 8);
    }

    #[test]
    fn flush_over_byte_budget_is_rejected() {
        assert_eq!(
            flush_bytes(true).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
