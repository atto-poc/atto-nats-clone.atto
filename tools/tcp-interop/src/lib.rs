//! NATS wire TCP acceptance *client*, not a broker.
//! Ordinary Rust unit tests use isolated test-only fixture sockets.
//! Only an independently verified actual Atto server process can satisfy
//! the external interoperability gate for AttoNATS.

use std::io::{BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_CONTROL_LINE: usize = 4096;
const MAX_PAYLOAD_BYTES: usize = 1_048_576;
const TIMEOUT: Duration = Duration::from_secs(3);

pub type ProbeResult<T> = Result<T, String>;

fn read_crlf_line<R: Read>(reader: &mut R) -> ProbeResult<String> {
    let mut bytes = Vec::new();
    for _ in 0..=MAX_CONTROL_LINE {
        let mut byte = [0_u8; 1];
        reader
            .read_exact(&mut byte)
            .map_err(|err| format!("socket failed before CRLF: {err}"))?;
        bytes.push(byte[0]);
        if bytes.ends_with(b"\r\n") {
            return String::from_utf8(bytes[..bytes.len() - 2].to_vec())
                .map_err(|_| "control line is not UTF-8".to_owned());
        }
        if byte[0] == b'\n' {
            return Err("bare LF is invalid".to_owned());
        }
    }
    Err("server sent oversized control line".to_owned())
}

fn validate_info(line: &str) -> ProbeResult<()> {
    let json = line
        .strip_prefix("INFO ")
        .ok_or("server did not issue NATS INFO first")?;
    if !json.starts_with('{') || !json.ends_with('}') {
        return Err("server INFO does not contain a JSON object".to_owned());
    }
    Ok(())
}

fn send(socket: &mut TcpStream, data: &[u8]) -> ProbeResult<()> {
    socket
        .write_all(data)
        .map_err(|error| format!("socket write failed: {error}"))
}

fn expect_pong<R: Read>(reader: &mut R) -> ProbeResult<()> {
    let line = read_crlf_line(reader)?;
    if line != "PONG" {
        return Err(format!("expected PONG, got {line:?}"));
    }
    Ok(())
}

fn expected_message<R: Read>(
    reader: &mut R,
    subject: &str,
    sid: u64,
    expected: &[u8],
) -> ProbeResult<()> {
    let header = read_crlf_line(reader)?;
    let parts: Vec<&str> = header.split_ascii_whitespace().collect();
    if parts.len() != 4 || parts[0] != "MSG" || parts[1] != subject {
        return Err(format!("invalid or mismatched NATS MSG header: {header:?}"));
    }
    let actual_sid: u64 = parts[2].parse().map_err(|_| "non-numeric MSG sid")?;
    let body_len: usize = parts[3].parse().map_err(|_| "non-numeric MSG length")?;
    if actual_sid != sid || body_len > MAX_PAYLOAD_BYTES || body_len != expected.len() {
        return Err("MSG SID/length did not match subscription and published bytes".into());
    }
    let mut actual = vec![0; body_len];
    reader
        .read_exact(&mut actual)
        .map_err(|error| format!("truncated MSG body: {error}"))?;
    let mut end = [0; 2];
    reader
        .read_exact(&mut end)
        .map_err(|error| format!("missing MSG trailing CRLF: {error}"))?;
    if end != *b"\r\n" || actual != expected {
        return Err("received MSG payload or terminator differed".into());
    }
    Ok(())
}

/// Tests real socket framing with binary data. Does NOT assert server identity:
/// record the server executable's exact source SHA + binary hash separately.
pub fn probe(address: SocketAddr) -> ProbeResult<()> {
    let mut writer = TcpStream::connect_timeout(&address, TIMEOUT)
        .map_err(|error| format!("could not connect to {address}: {error}"))?;
    writer
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|error| error.to_string())?;
    writer
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(writer.try_clone().map_err(|error| error.to_string())?);

    validate_info(&read_crlf_line(&mut reader)?)?;
    send(
        &mut writer,
        b"CONNECT {\"verbose\":false,\"pedantic\":true,\"headers\":true}\r\nPING\r\n",
    )?;
    expect_pong(&mut reader)?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let subject = format!("atto.hello.{}.{}", std::process::id(), nanos);
    let sid = 42_u64;
    send(
        &mut writer,
        format!("SUB {subject} {sid}\r\nPING\r\n").as_bytes(),
    )?;
    expect_pong(&mut reader)?;

    let binary_payload = [0, 13, 10, 255, 0, b'x'];
    send(
        &mut writer,
        format!("PUB {subject} {}\r\n", binary_payload.len()).as_bytes(),
    )?;
    send(&mut writer, &binary_payload)?;
    send(&mut writer, b"\r\n")?;
    expected_message(&mut reader, &subject, sid, &binary_payload)?;
    send(&mut writer, format!("UNSUB {sid}\r\n").as_bytes())?;
    Ok(())
}

/// Saturation adversary against an actual separately verified Atto server.
///
/// A subscriber that stops reading must not park the shared router when its
/// bounded outbound queue fills. Two unrelated healthy clients must still
/// complete SUB -> PUB -> MSG and PING barriers during the same process run.
/// This does not claim the slow socket has been forcibly retired by a deadline.
pub fn probe_slow_consumer_isolation(address: SocketAddr) -> ProbeResult<()> {
    let (mut slow, mut slow_inbound) = connect_and_ping(address)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| err.to_string())?
        .as_nanos();
    let slow_subject = format!("atto.slow.{nonce}");
    send(
        &mut slow,
        format!("SUB {slow_subject} 901\r\nPING\r\n").as_bytes(),
    )?;
    expect_pong(&mut slow_inbound)?;

    // Deliberately stop reading from slow_inbound. Send more than the bounded
    // outbox plus typical kernel receive buffers while an unrelated publisher
    // remains live. Reject indefinite router backpressure with socket timeouts.
    let (mut publisher, mut pub_inbound) = connect_and_ping(address)?;
    let payload = vec![b'X'; 65_536];
    let publish_header = format!("PUB {slow_subject} {}\r\n", payload.len());
    for _ in 0..160 {
        send(&mut publisher, publish_header.as_bytes())?;
        send(&mut publisher, &payload)?;
        send(&mut publisher, b"\r\n")?;
    }
    send(&mut publisher, b"PING\r\n")?;
    expect_pong(&mut pub_inbound)?;

    let (mut healthy, mut healthy_inbound) = connect_and_ping(address)?;
    let healthy_subject = format!("atto.healthy.{nonce}");
    send(
        &mut healthy,
        format!("SUB {healthy_subject} 902\r\nPING\r\n").as_bytes(),
    )?;
    expect_pong(&mut healthy_inbound)?;
    send(
        &mut publisher,
        format!("PUB {healthy_subject} 3\r\n").as_bytes(),
    )?;
    send(&mut publisher, b"a\x00z\r\nPING\r\n")?;
    expect_pong(&mut pub_inbound)?;
    expected_message(&mut healthy_inbound, &healthy_subject, 902, b"a\x00z")?;

    // A disconnected healthy subscriber must not stall later route progress.
    drop(healthy_inbound);
    drop(healthy);
    send(
        &mut publisher,
        format!("PUB {healthy_subject} 1\r\n!\r\nPING\r\n").as_bytes(),
    )?;
    expect_pong(&mut pub_inbound)?;
    drop(slow_inbound);
    drop(slow);
    Ok(())
}

fn connect_and_ping(address: SocketAddr) -> ProbeResult<(TcpStream, BufReader<TcpStream>)> {
    let mut writer = TcpStream::connect_timeout(&address, TIMEOUT)
        .map_err(|error| format!("could not connect to {address}: {error}"))?;
    writer
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|error| error.to_string())?;
    writer
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(writer.try_clone().map_err(|error| error.to_string())?);
    validate_info(&read_crlf_line(&mut reader)?)?;
    send(
        &mut writer,
        b"CONNECT {\"verbose\":false,\"pedantic\":true,\"headers\":true}\r\nPING\r\n",
    )?;
    expect_pong(&mut reader)?;
    Ok((writer, reader))
}

/// Real two-client routing gate. A self-echo server, isolated per-client
/// subprocesses, or Rust fixture cannot pass this test by accident.
/// Run ONLY against a separately attested executable Atto broker.
pub fn probe_two_clients(address: SocketAddr) -> ProbeResult<()> {
    let (mut subscriber, mut inbound) = connect_and_ping(address)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let prefix = format!("atto.multiclient.{}.{}", std::process::id(), nanos);
    let subject = format!("{prefix}.one");
    let wildcard = format!("{prefix}.*");
    let sid = 707_u64;

    send(
        &mut subscriber,
        format!("SUB {wildcard} {sid}\r\nPING\r\n").as_bytes(),
    )?;
    expect_pong(&mut inbound)?;

    let (mut publisher, mut publisher_inbound) = connect_and_ping(address)?;
    let payload = [0_u8, 255_u8, 13_u8, 10_u8, b'A', b'B'];
    send(
        &mut publisher,
        format!("PUB {subject} {}\r\n", payload.len()).as_bytes(),
    )?;
    send(&mut publisher, &payload)?;
    send(&mut publisher, b"\r\nPING\r\n")?;
    expect_pong(&mut publisher_inbound)?;
    expected_message(&mut inbound, &subject, sid, &payload)?;

    // Unsubscribe must have taken effect before the second publish.
    send(
        &mut subscriber,
        format!("UNSUB {sid}\r\nPING\r\n").as_bytes(),
    )?;
    expect_pong(&mut inbound)?;
    send(
        &mut publisher,
        format!("PUB {subject} {}\r\n", payload.len()).as_bytes(),
    )?;
    send(&mut publisher, &payload)?;
    send(&mut publisher, b"\r\nPING\r\n")?;
    expect_pong(&mut publisher_inbound)?;
    send(&mut subscriber, b"PING\r\n")?;
    // An unwanted MSG must not be silently skipped to find the PONG.
    expect_pong(&mut inbound)?;
    // A broken router could enqueue the MSG only *after* this PONG.
    // Observe a bounded quiet interval, allowing legitimate INFO updates.
    expect_quiet_after_unsubscribe(&mut inbound, Duration::from_millis(250))?;
    Ok(())
}

// Bounded negative-delivery gate after UNSUB has been acknowledged by the
// subscriber PONG and the publisher has acknowledged its second PUB. An
// immediate PONG alone is insufficient: a buggy router might enqueue MSG
// slightly later, after the test has already declared success.
//
// This is a 250ms *observation window*, not a proof against arbitrarily late
// delivery. Allow valid asynchronous NATS INFO updates, but fail closed on
// any MSG, junk, truncated INFO, unsolicited PONG or disconnected peer.
fn expect_quiet_after_unsubscribe(
    reader: &mut BufReader<TcpStream>,
    quiet_window: Duration,
) -> ProbeResult<()> {
    let deadline = Instant::now() + quiet_window;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() && reader.buffer().is_empty() {
            reader
                .get_ref()
                .set_read_timeout(Some(TIMEOUT))
                .map_err(|error| error.to_string())?;
            return Ok(());
        }
        // A buffered partial INFO must be consumed/rejected even if the
        // deadline elapsed between reads.
        let wait = if remaining.is_zero() {
            Duration::from_millis(1)
        } else {
            remaining
        };
        reader
            .get_ref()
            .set_read_timeout(Some(wait))
            .map_err(|error| error.to_string())?;
        let mut first = [0_u8; 1];
        match reader.read(&mut first) {
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                reader
                    .get_ref()
                    .set_read_timeout(Some(TIMEOUT))
                    .map_err(|error| error.to_string())?;
                return Ok(());
            }
            Err(error) => return Err(format!("subscriber read error after UNSUB: {error}")),
            Ok(0) => return Err("subscriber closed during unsubscribe observation".into()),
            Ok(_) if first[0] != b'I' => {
                return Err(format!(
                    "unexpected server data after UNSUB: initial byte 0x{:02x}",
                    first[0]
                ));
            }
            Ok(_) => {
                // NATS may issue asynchronous INFO updates. Do not mistake
                // those for a late publication, but validate their shape.
                let suffix = read_crlf_line(reader)
                    .map_err(|error| format!("partial or malformed INFO after UNSUB: {error}"))?;
                validate_info(&format!("I{suffix}"))?;
            }
        }
    }
}

/// NATS INFO and split PING/PONG preface probe only, not broker interop.
pub fn probe_preface_ping(address: SocketAddr) -> ProbeResult<()> {
    let mut writer = TcpStream::connect_timeout(&address, TIMEOUT)
        .map_err(|error| format!("could not connect to {address}: {error}"))?;
    writer
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|error| error.to_string())?;
    writer
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(writer.try_clone().map_err(|error| error.to_string())?);
    validate_info(&read_crlf_line(&mut reader)?)?;
    send(&mut writer, b"PI")?;
    send(&mut writer, b"NG\r\n")?;
    expect_pong(&mut reader)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn line_reader_rejects_lf_and_oversized_lines() {
        assert!(read_crlf_line(&mut Cursor::new(b"PING\n")).is_err());
        assert!(read_crlf_line(&mut Cursor::new(vec![b'x'; 4099])).is_err());
        assert_eq!(
            read_crlf_line(&mut Cursor::new(b"PONG\r\n")).unwrap(),
            "PONG"
        );
    }

    #[test]
    fn bad_info_never_passes_as_server_ready() {
        assert!(validate_info("INFO {}").is_ok());
        assert!(validate_info("INF0 {}").is_err());
        assert!(validate_info("INFO garbage").is_err());
    }

    #[test]
    fn mismatched_sid_and_malformed_binary_message_fail_closed() {
        let mut wrong_sid = Cursor::new(b"MSG subject 5 1\r\nx\r\n");
        assert!(expected_message(&mut wrong_sid, "subject", 2, b"x").is_err());
        let mut bad_ending = Cursor::new(b"MSG subject 2 1\r\nxXX");
        assert!(expected_message(&mut bad_ending, "subject", 2, b"x").is_err());
    }

    #[test]
    fn post_unsub_window_catches_delayed_msg_after_valid_pong() {
        // Rust fixture tests only the TCP probe's rejection semantics.
        // It does NOT execute or simulate a real Atto broker.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.write_all(b"PONG\r\n").unwrap();
            thread::sleep(Duration::from_millis(20));
            socket.write_all(b"MSG foo 42 1\r\nx\r\n").unwrap();
        });
        let socket = TcpStream::connect(address).unwrap();
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        let mut inbound = BufReader::new(socket);
        expect_pong(&mut inbound).unwrap();
        assert!(expect_quiet_after_unsubscribe(&mut inbound, Duration::from_millis(120)).is_err());
        server.join().unwrap();
    }

    #[test]
    fn post_unsub_window_accepts_valid_info_and_live_quiet_peer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.write_all(b"PONG\r\nINFO {}\r\n").unwrap();
            thread::sleep(Duration::from_millis(130));
        });
        let socket = TcpStream::connect(address).unwrap();
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        let mut inbound = BufReader::new(socket);
        expect_pong(&mut inbound).unwrap();
        expect_quiet_after_unsubscribe(&mut inbound, Duration::from_millis(50)).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn post_unsub_window_rejects_peer_eof() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.write_all(b"PONG\r\n").unwrap();
        });
        let socket = TcpStream::connect(address).unwrap();
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        let mut inbound = BufReader::new(socket);
        expect_pong(&mut inbound).unwrap();
        assert!(expect_quiet_after_unsubscribe(&mut inbound, Duration::from_millis(120)).is_err());
        server.join().unwrap();
    }

    #[test]
    fn probe_harness_succeeds_against_fixture_only() {
        // This Rust-only fixture verifies probe correctness. It is NOT an
        // Atto broker and does NOT count as Atto guest interoperability.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(TIMEOUT)).unwrap();
            socket
                .write_all(b"INFO {\"server_id\":\"rust-test-fixture\"}\r\n")
                .unwrap();
            assert!(read_crlf_line(&mut socket)
                .unwrap()
                .starts_with("CONNECT {"));
            assert_eq!(read_crlf_line(&mut socket).unwrap(), "PING");
            socket.write_all(b"PONG\r\n").unwrap();
            let sub = read_crlf_line(&mut socket).unwrap();
            let values: Vec<&str> = sub.split_ascii_whitespace().collect();
            assert_eq!(values.len(), 3);
            assert_eq!(values[0], "SUB");
            assert_eq!(values[2], "42");
            let subject = values[1].to_owned();
            assert_eq!(read_crlf_line(&mut socket).unwrap(), "PING");
            socket.write_all(b"PONG\r\n").unwrap();
            assert_eq!(
                read_crlf_line(&mut socket).unwrap(),
                format!("PUB {subject} 6")
            );
            let mut body = [0; 6];
            socket.read_exact(&mut body).unwrap();
            assert_eq!(body, [0, 13, 10, 255, 0, b'x']);
            let mut end = [0; 2];
            socket.read_exact(&mut end).unwrap();
            assert_eq!(end, *b"\r\n");
            socket
                .write_all(format!("MSG {subject} 42 6\r\n").as_bytes())
                .unwrap();
            socket.write_all(&body).unwrap();
            socket.write_all(b"\r\n").unwrap();
            assert_eq!(read_crlf_line(&mut socket).unwrap(), "UNSUB 42");
        });
        probe(addr).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn probe_fails_against_protocol_incompatible_fixture() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"HELLO\r\n").unwrap();
        });
        assert!(probe(addr).is_err());
        server.join().unwrap();
    }
}
