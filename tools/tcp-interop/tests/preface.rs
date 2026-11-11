//! Verifies Rust probe behavior against a synthetic TCP fixture ONLY.
use atto_nats_tcp_interop::probe_preface_ping;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

#[test]
fn fragmented_and_pipelined_ping_and_initial_info_are_verified() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket
            .write_all(b"INFO {\"server_id\":\"rust-test-fixture\"}\r\n")
            .unwrap();
        let mut received = [0_u8; 18];
        socket.read_exact(&mut received).unwrap();
        assert_eq!(&received, b"PING\r\nPING\r\nPING\r\n");
        socket.write_all(b"PONG\r\nPONG\r\nPONG\r\n").unwrap();
    });
    probe_preface_ping(addr).unwrap();
    server.join().unwrap();
}

#[test]
fn incompatible_info_is_rejected() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"HELLO\r\n").unwrap();
    });
    assert!(probe_preface_ping(addr).is_err());
    server.join().unwrap();
}

#[test]
fn missing_pipelined_pongs_fail_the_probe() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket.write_all(b"INFO {}\r\n").unwrap();
        let mut input = [0_u8; 18];
        socket.read_exact(&mut input).unwrap();
        assert_eq!(&input, b"PING\r\nPING\r\nPING\r\n");
        socket.write_all(b"PONG\r\nPONG\r\n").unwrap();
        // Close without sending the third required PONG.
    });
    assert!(probe_preface_ping(addr).is_err());
    server.join().unwrap();
}
