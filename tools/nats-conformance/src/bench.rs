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
use std::sync::{Arc, Barrier, Condvar, Mutex};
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

/// Read and verify every expected MSG header, payload and CRLF.
fn receive(
    r: &mut BufReader<TcpStream>,
    count: usize,
    subject: &str,
    sid: &str,
    size: usize,
    byte: u8,
    mut progress: impl FnMut(usize),
) -> io::Result<()> {
    let expected_header = format!("MSG {subject} {sid} {size}\r\n");
    let mut line = String::new();
    let mut payload = vec![0u8; size + 2];
    let mut got = 0;
    while got < count {
        line.clear();
        if (&mut *r).take(4097).read_line(&mut line)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "subscriber closed",
            ));
        }
        if line.starts_with("INFO ") && line.len() <= 4096 {
            continue;
        }
        if line != expected_header {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected MSG header",
            ));
        }
        r.read_exact(&mut payload)?;
        if !payload[..size].iter().all(|&value| value == byte) || &payload[size..] != b"\r\n" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "wrong MSG payload",
            ));
        }
        got += 1;
        progress(got);
    }
    Ok(())
}

fn arg(args: &[String], name: &str, default: usize) -> usize {
    args.windows(2)
        .find(|w| w[0] == name)
        .and_then(|w| w[1].parse().ok())
        .unwrap_or(default)
}

fn pubsub(
    addr: &str,
    pubs: usize,
    subs: usize,
    msgs: usize,
    size: usize,
    window: usize,
) -> io::Result<()> {
    if pubs == 0 || subs == 0 || msgs == 0 || size > 1000000 || (window > 0 && pubs != 1) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid pubsub workload; paced mode uses one publisher",
        ));
    }
    let subject = format!("bench.{}", std::process::id());
    let ready = Arc::new(Barrier::new(subs + 1));
    let progress = Arc::new((Mutex::new(vec![0usize; subs]), Condvar::new()));
    let mut sub_threads = Vec::new();
    for subscriber in 0..subs {
        let (addr, subject, ready) = (addr.to_string(), subject.clone(), ready.clone());
        let progress = progress.clone();
        sub_threads.push(thread::spawn(move || -> io::Result<Instant> {
            let (mut w, mut r) = open(&addr)?;
            w.write_all(format!("SUB {subject} 1\r\n").as_bytes())?;
            ping_pong(&mut w, &mut r)?;
            ready.wait();
            receive(&mut r, msgs, &subject, "1", size, b'p', |received| {
                if window > 0 && (received % window.min(64) == 0 || received == msgs) {
                    let (counts, changed) = &*progress;
                    counts.lock().expect("delivery progress poisoned")[subscriber] = received;
                    changed.notify_all();
                }
            })?;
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
        let progress = progress.clone();
        pub_threads.push(thread::spawn(move || -> io::Result<()> {
            let (mut w, mut r) = open(&addr)?;
            let mut frame = format!("PUB {subject} {}\r\n", payload.len()).into_bytes();
            frame.extend_from_slice(&payload);
            frame.extend_from_slice(b"\r\n");
            let mut batch = Vec::with_capacity(frame.len() * 256);
            let mut sent = 0;
            while sent < share {
                batch.clear();
                let mut n = (share - sent).min(256);
                if window > 0 {
                    n = n.min(window);
                    let (counts, changed) = &*progress;
                    let (_counts, timeout) = changed
                        .wait_timeout_while(
                            counts.lock().expect("delivery progress poisoned"),
                            Duration::from_secs(60),
                            |counts| sent + n > counts.iter().copied().min().unwrap() + window,
                        )
                        .expect("delivery progress poisoned");
                    if timeout.timed_out() {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "delivery window exhausted",
                        ));
                    }
                }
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
        "pubsub pubs={pubs} subs={subs} msgs={msgs} size={size} window={window} seconds={secs:.3} publish_rate={:.0} delivered_rate={:.0}",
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
        let (addr, subject, inbox, ready) = (
            addr.to_string(),
            subject.clone(),
            inbox.clone(),
            ready.clone(),
        );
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
                if parts.len() != 5
                    || parts[1] != subject
                    || parts[2] != "1"
                    || parts[3] != inbox
                    || parts[4].parse::<usize>().ok() != Some(size)
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "invalid request header",
                    ));
                }
                let mut payload = vec![0u8; size + 2];
                r.read_exact(&mut payload)?;
                if !payload[..size].iter().all(|&value| value == b'r')
                    || &payload[size..] != b"\r\n"
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "invalid request payload",
                    ));
                }
                let mut reply = format!("PUB {inbox} {size}\r\n").into_bytes();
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
        receive(&mut r, 1, &inbox, "2", size, b'r', |_| {})?;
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
            arg(&args, "--window", 0),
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
