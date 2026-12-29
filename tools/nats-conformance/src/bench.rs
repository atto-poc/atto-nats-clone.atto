//! NATS core load generator (std only, no Python). Same workload for any server.
//!
//! Usage:
//!   nats_bench pubsub  HOST:PORT --pubs P --subs S --msgs N --size BYTES
//!   nats_bench reqrep  HOST:PORT --requests N --size BYTES
//!
//! pubsub: S subscriber connections on one subject, P publisher connections
//! pipelining N messages total. Throughput is measured from the first publish
//! until every subscriber has received all N messages (end-to-end delivery,
//! not just publish acceptance). reqrep: one responder, one requester doing N
//! sequential request-reply round trips; reports p50/p95/p99 latency.
use std::env;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::ExitCode;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

fn open(addr: &str) -> io::Result<(TcpStream, BufReader<TcpStream>)> {
    let stream = TcpStream::connect(addr)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut info = String::new();
    reader.read_line(&mut info)?;
    if !info.starts_with("INFO ") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "missing INFO"));
    }
    let mut w = stream.try_clone()?;
    w.write_all(
        b"CONNECT {\"verbose\":false,\"pedantic\":false,\"echo\":false,\"protocol\":1}\r\n",
    )?;
    Ok((stream, reader))
}

fn ping_pong(w: &mut TcpStream, r: &mut BufReader<TcpStream>) -> io::Result<()> {
    w.write_all(b"PING\r\n")?;
    let mut line = String::new();
    loop {
        line.clear();
        r.read_line(&mut line)?;
        if line == "PONG\r\n" {
            return Ok(());
        }
        if line.is_empty() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed"));
        }
    }
}

/// Read MSG frames until `count` have arrived.
fn receive(r: &mut BufReader<TcpStream>, count: usize) -> io::Result<()> {
    let mut line = String::new();
    let mut got = 0;
    while got < count {
        line.clear();
        if r.read_line(&mut line)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "subscriber closed",
            ));
        }
        if let Some(rest) = line.strip_prefix("MSG ") {
            let size: usize = rest
                .split_whitespace()
                .last()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad MSG"))?;
            let mut payload = vec![0u8; size + 2];
            r.read_exact(&mut payload)?;
            got += 1;
        }
    }
    Ok(())
}

fn arg(args: &[String], name: &str, default: usize) -> usize {
    args.windows(2)
        .find(|w| w[0] == name)
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(default)
}

fn pubsub(addr: &str, pubs: usize, subs: usize, msgs: usize, size: usize) -> io::Result<()> {
    let subject = format!("bench.{}", std::process::id());
    let ready = Arc::new(Barrier::new(subs + 1));
    let mut sub_threads = Vec::new();
    for _ in 0..subs {
        let (addr, subject, ready) = (addr.to_string(), subject.clone(), ready.clone());
        sub_threads.push(thread::spawn(move || -> io::Result<Instant> {
            let (mut w, mut r) = open(&addr)?;
            w.write_all(format!("SUB {subject} 1\r\n").as_bytes())?;
            ping_pong(&mut w, &mut r)?;
            ready.wait();
            receive(&mut r, msgs)?;
            Ok(Instant::now())
        }));
    }
    ready.wait();
    let payload = vec![b'p'; size];
    let start = Instant::now();
    let mut pub_threads = Vec::new();
    for p in 0..pubs {
        let share = msgs / pubs + usize::from(p < msgs % pubs);
        let (addr, subject, payload) = (addr.to_string(), subject.clone(), payload.clone());
        pub_threads.push(thread::spawn(move || -> io::Result<()> {
            let (mut w, mut r) = open(&addr)?;
            let mut frame = format!("PUB {subject} {}\r\n", payload.len()).into_bytes();
            frame.extend_from_slice(&payload);
            frame.extend_from_slice(b"\r\n");
            let mut batch = Vec::with_capacity(frame.len() * 256);
            let mut sent = 0;
            while sent < share {
                batch.clear();
                let n = (share - sent).min(256);
                for _ in 0..n {
                    batch.extend_from_slice(&frame);
                }
                w.write_all(&batch)?;
                sent += n;
            }
            ping_pong(&mut w, &mut r)
        }));
    }
    for t in pub_threads {
        t.join().expect("publisher panicked")?;
    }
    let mut last = start;
    for t in sub_threads {
        last = last.max(t.join().expect("subscriber panicked")?);
    }
    let secs = last.duration_since(start).as_secs_f64();
    println!(
        "pubsub pubs={pubs} subs={subs} msgs={msgs} size={size} seconds={secs:.3} publish_rate={:.0} delivered_rate={:.0}",
        msgs as f64 / secs,
        (msgs * subs) as f64 / secs
    );
    Ok(())
}

fn reqrep(addr: &str, requests: usize, size: usize) -> io::Result<()> {
    let subject = format!("svc.{}", std::process::id());
    let inbox = format!("_INBOX.{}", std::process::id());
    let ready = Arc::new(Barrier::new(2));
    let responder = {
        let (addr, subject, ready) = (addr.to_string(), subject.clone(), ready.clone());
        thread::spawn(move || -> io::Result<()> {
            let (mut w, mut r) = open(&addr)?;
            w.write_all(format!("SUB {subject} 1\r\n").as_bytes())?;
            ping_pong(&mut w, &mut r)?;
            ready.wait();
            let mut line = String::new();
            for _ in 0..requests {
                line.clear();
                r.read_line(&mut line)?;
                while !line.starts_with("MSG ") {
                    line.clear();
                    if r.read_line(&mut line)? == 0 {
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "requester closed",
                        ));
                    }
                }
                let parts: Vec<&str> = line.split_whitespace().collect();
                let len: usize = parts.last().and_then(|s| s.parse().ok()).unwrap_or(0);
                let mut payload = vec![0u8; len + 2];
                r.read_exact(&mut payload)?;
                let mut reply = format!("PUB {} {len}\r\n", parts[3]).into_bytes();
                reply.extend_from_slice(&payload);
                w.write_all(&reply)?;
            }
            Ok(())
        })
    };
    let (mut w, mut r) = open(addr)?;
    w.write_all(format!("SUB {inbox} 2\r\n").as_bytes())?;
    ping_pong(&mut w, &mut r)?;
    ready.wait();
    let payload = vec![b'r'; size];
    let mut frame = format!("PUB {subject} {inbox} {size}\r\n").into_bytes();
    frame.extend_from_slice(&payload);
    frame.extend_from_slice(b"\r\n");
    let mut samples = Vec::with_capacity(requests);
    let start = Instant::now();
    for _ in 0..requests {
        let t0 = Instant::now();
        w.write_all(&frame)?;
        receive(&mut r, 1)?;
        samples.push(t0.elapsed());
    }
    let total = start.elapsed().as_secs_f64();
    responder.join().expect("responder panicked")?;
    samples.sort();
    let pct =
        |p: f64| samples[((samples.len() as f64 * p) as usize).min(samples.len() - 1)].as_micros();
    println!(
        "reqrep requests={requests} size={size} rate={:.0} p50_us={} p95_us={} p99_us={}",
        requests as f64 / total,
        pct(0.50),
        pct(0.95),
        pct(0.99)
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: nats_bench (pubsub|reqrep) HOST:PORT [options]");
        return ExitCode::from(2);
    }
    let result = match args[1].as_str() {
        "pubsub" => pubsub(
            &args[2],
            arg(&args, "--pubs", 1),
            arg(&args, "--subs", 1),
            arg(&args, "--msgs", 100_000),
            arg(&args, "--size", 16),
        ),
        "reqrep" => reqrep(
            &args[2],
            arg(&args, "--requests", 10_000),
            arg(&args, "--size", 16),
        ),
        _ => {
            eprintln!("unknown mode {}", args[1]);
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nats_bench: {e}");
            ExitCode::from(1)
        }
    }
}
