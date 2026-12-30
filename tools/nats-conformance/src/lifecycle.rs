//! Independent native TCP lifecycle and slow-consumer integration probes.
use std::env;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::ExitCode;
use std::time::{Duration, Instant};

struct Client {
    write: TcpStream,
    read: BufReader<TcpStream>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl Client {
    fn connect(address: &str) -> io::Result<Self> {
        let write = TcpStream::connect(address)?;
        write.set_nodelay(true)?;
        write.set_read_timeout(Some(Duration::from_secs(20)))?;
        write.set_write_timeout(Some(Duration::from_secs(20)))?;
        let mut client = Self {
            read: BufReader::new(write.try_clone()?),
            write,
        };
        if !client.line()?.starts_with("INFO ") {
            return Err(invalid("missing INFO"));
        }
        client.send(b"CONNECT {\"verbose\":false,\"echo\":false,\"protocol\":1}\r\n")?;
        client.flush()?;
        Ok(client)
    }

    fn line(&mut self) -> io::Result<String> {
        let mut line = String::new();
        if (&mut self.read).take(4097).read_line(&mut line)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed"));
        }
        if line.len() > 4096 {
            return Err(invalid("oversized control line"));
        }
        Ok(line)
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write.write_all(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.send(b"PING\r\n")?;
        if self.line()? != "PONG\r\n" {
            return Err(invalid("expected PONG"));
        }
        Ok(())
    }

    fn subscribe(&mut self, subject: &str) -> io::Result<()> {
        self.send(format!("SUB {subject} 1\r\n").as_bytes())?;
        self.flush()
    }

    fn publish(&mut self, subject: &str, payload: &[u8]) -> io::Result<()> {
        self.send(format!("PUB {subject} {}\r\n", payload.len()).as_bytes())?;
        self.send(payload)?;
        self.send(b"\r\n")
    }

    fn expect(&mut self, subject: &str, payload: &[u8]) -> io::Result<()> {
        let wanted = format!("MSG {subject} 1 {}\r\n", payload.len());
        if self.line()? != wanted {
            return Err(invalid("wrong MSG header"));
        }
        let mut bytes = vec![0; payload.len() + 2];
        self.read.read_exact(&mut bytes)?;
        if &bytes[..payload.len()] != payload || &bytes[payload.len()..] != b"\r\n" {
            return Err(invalid("wrong MSG payload"));
        }
        Ok(())
    }
}

fn reconnect(address: &str) -> io::Result<()> {
    // More sequential connections than the demo's active session cap.
    // Reuse the SID and subject across exact client generations.
    let mut publisher = Client::connect(address)?;
    let subject = "lifecycle.reconnect";
    for _ in 0..80 {
        let mut client = Client::connect(address)?;
        client.subscribe(subject)?;
        publisher.publish(subject, b"current")?;
        publisher.flush()?;
        client.expect(subject, b"current")?;
        client.flush()?;
        client.write.shutdown(Shutdown::Both)?;
    }
    println!("PASS 80 reconnect generations and exact single delivery");
    Ok(())
}

fn concurrent(address: &str) -> io::Result<()> {
    let subject = "lifecycle.concurrent";
    let payload = [0, 1, 255, 13, 10, 128];
    let mut readers = Vec::new();
    for _ in 0..24 {
        let mut client = Client::connect(address)?;
        client.subscribe(subject)?;
        readers.push(client);
    }
    let mut publisher = Client::connect(address)?;
    publisher.publish(subject, &payload)?;
    publisher.flush()?;
    for client in &mut readers {
        client.expect(subject, &payload)?;
        client.flush()?;
    }
    println!("PASS 24 concurrent subscribers and exact binary fanout");
    Ok(())
}

fn slow(address: &str) -> io::Result<()> {
    let subject = "lifecycle.slow";
    let mut stalled = Client::connect(address)?;
    stalled.subscribe(subject)?;
    let mut publisher = Client::connect(address)?;
    let mut healthy = Client::connect(address)?;
    healthy.subscribe("lifecycle.healthy")?;
    let payload = vec![0x5a; 128 * 1024];
    // The peer intentionally stops reading. Flood past the configured 4 MiB
    // source outbox budget and typical TCP send/receive buffering.
    for i in 0..96 {
        publisher.publish(subject, &payload)?;
        if i % 8 == 7 {
            publisher.flush()?;
            healthy.flush()?;
        }
    }
    publisher.publish("lifecycle.healthy", b"alive")?;
    publisher.flush()?;
    healthy.expect("lifecycle.healthy", b"alive")?;
    healthy.flush()?;
    stalled
        .read
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(3)))?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut buffer = [0u8; 64 * 1024];
    let mut received = 0;
    loop {
        if Instant::now() >= deadline || received > 24 * 1024 * 1024 {
            return Err(invalid("stalled client did not retire"));
        }
        match stalled.read.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => received += n,
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => break,
            Err(e) => return Err(e),
        }
    }
    println!(
        "PASS slow consumer evicted while healthy client remained live (drained {received} bytes)"
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 || args.len() > 3 {
        eprintln!("usage: nats_lifecycle HOST:PORT [--skip-slow]");
        return ExitCode::from(2);
    }
    let result = reconnect(&args[1])
        .and_then(|_| concurrent(&args[1]))
        .and_then(|_| {
            if args.get(2).map(String::as_str) == Some("--skip-slow") {
                Ok(())
            } else {
                slow(&args[1])
            }
        });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lifecycle probe failed: {error}");
            ExitCode::FAILURE
        }
    }
}
