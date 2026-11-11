//! Real Rust socket tests for single-process, multi-session byte transport.
//! NO NATS broker or Atto executable is asserted here.
use atto_nats_byte_transport::multiplex::serve_multiplex;
use atto_nats_byte_transport::Config;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

#[test]
fn one_guest_process_relays_two_independent_binary_sessions() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let config = Config {
        guest_binary: PathBuf::from(env!("CARGO_BIN_EXE_multiplex_echo_fixture")),
        guest_args: Vec::new(),
        max_active_sessions: 2,
        session_timeout: Duration::from_secs(5),
        max_accepts: Some(2),
    };
    let server = thread::spawn(move || serve_multiplex(listener, config));

    let mut first = TcpStream::connect(address).unwrap();
    let mut second = TcpStream::connect(address).unwrap();
    first
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    second
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let a = vec![0_u8, 255_u8, b'\n', b'X'];
    let mut b = vec![b'Y', b'\r', 0, 255];
    b.extend((0..4096).map(|i| (i % 251) as u8));

    first.write_all(&a).unwrap();
    second.write_all(&b).unwrap();
    first.shutdown(Shutdown::Write).unwrap();
    second.shutdown(Shutdown::Write).unwrap();

    let mut actual_a = Vec::new();
    let mut actual_b = Vec::new();
    first.read_to_end(&mut actual_a).unwrap();
    second.read_to_end(&mut actual_b).unwrap();
    assert_eq!(actual_a, a);
    assert_eq!(actual_b, b);
    server.join().unwrap().unwrap();
}
