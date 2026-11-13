//! Real TCP blackbox for the independent Rust Core NATS reference only.
//! Never use this result as proof that an Atto compiler/guest executed.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Running {
    child: Child,
    address: SocketAddr,
}
impl Running {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_core_reference_server"))
            .arg("127.0.0.1:0")
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("launch independent Rust reference");
        let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let mut first = String::new();
        stdout
            .read_line(&mut first)
            .expect("read reference readiness");
        let address = first
            .trim()
            .strip_prefix("NATS_RUST_REFERENCE=")
            .expect("reference readiness marker")
            .parse()
            .expect("numeric loopback address");
        Self { child, address }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
struct Client {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
}
impl Client {
    fn connect(addr: SocketAddr) -> Self {
        let writer = TcpStream::connect(addr).expect("connect reference");
        writer
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        writer
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let reader = BufReader::new(writer.try_clone().unwrap());
        let mut client = Self { writer, reader };
        let info = client.line();
        assert!(info.starts_with("INFO {"), "{info}");
        client.send(b"CONNECT {\"verbose\":false,\"headers\":true}\r\nPING\r\n");
        assert_eq!(client.line(), "PONG");
        client
    }
    fn send(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).expect("send NATS");
    }
    fn line(&mut self) -> String {
        let mut bytes = Vec::new();
        self.reader
            .read_until(b'\n', &mut bytes)
            .expect("read NATS line");
        assert!(bytes.ends_with(b"\r\n"), "expected CRLF");
        bytes.truncate(bytes.len() - 2);
        String::from_utf8(bytes).expect("UTF-8 command header")
    }
    fn barrier(&mut self) {
        self.send(b"PING\r\n");
        assert_eq!(self.line(), "PONG");
    }
    fn message(&mut self, sid: u64, payload: &[u8]) {
        let line = self.line();
        let words: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(words.first().copied(), Some("MSG"), "{line}");
        assert_eq!(words.get(1).copied(), Some("events.created"));
        assert_eq!(words.get(2).unwrap().parse::<u64>(), Ok(sid));
        let size: usize = words.last().unwrap().parse().unwrap();
        assert_eq!(size, payload.len());
        let mut bytes = vec![0; size + 2];
        self.reader.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes[..size], payload);
        assert_eq!(&bytes[size..], b"\r\n");
    }
}
#[test]
fn rust_reference_delivers_across_clients_and_rotates_eligible_queue_group() {
    let server = Running::start();
    let mut a = Client::connect(server.address);
    let mut b = Client::connect(server.address);
    let mut publisher = Client::connect(server.address);
    a.send(b"SUB events.* 1\r\nSUB events.created workers 3\r\n");
    a.barrier();
    b.send(b"SUB events.created workers 4\r\n");
    b.barrier();

    let payload = [0, 13, 10, 255, 0, b'x'];
    publisher.send(b"PUB events.created 6\r\n");
    publisher.send(&payload);
    publisher.send(b"\r\n");
    publisher.barrier();
    a.message(1, &payload);
    a.message(3, &payload);

    publisher.send(b"PUB events.created 6\r\n");
    publisher.send(&payload);
    publisher.send(b"\r\n");
    publisher.barrier();
    a.message(1, &payload);
    b.message(4, &payload);

    a.send(b"UNSUB 1\r\nUNSUB 3\r\n");
    a.barrier();
    b.send(b"UNSUB 4\r\n");
    b.barrier();
    publisher.send(b"PUB events.created 6\r\n");
    publisher.send(&payload);
    publisher.send(b"\r\n");
    publisher.barrier();
    a.barrier(); // No stray MSG may precede PONG.
    b.barrier();
}
#[test]
fn malformed_connections_are_independent_and_publish_has_size_ceiling() {
    let server = Running::start();
    let mut good = Client::connect(server.address);
    {
        let mut bad = Client::connect(server.address);
        bad.send(b"UNRECOGNIZED 12\r\n");
        let mut byte = [0];
        assert_eq!(
            bad.reader.read(&mut byte).unwrap(),
            0,
            "unknown command must close"
        );
    }
    good.barrier();
    {
        let mut oversized = Client::connect(server.address);
        oversized.send(b"PUB events.created 65537\r\n");
        oversized.send(&vec![0; 65_537]);
        oversized.send(b"\r\n");
        let mut byte = [0];
        assert_eq!(
            oversized.reader.read(&mut byte).unwrap(),
            0,
            "oversized body closes"
        );
    }
    good.barrier();
}
