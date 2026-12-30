//! Standalone Core NATS Rust reference server, NOT an Atto guest or JetStream.
//! Loopback-only, volatile, bounded connections/subscriptions/transport queues.
//! Uses the already-tested reference decoder and queue-group routing model.
//! Explicitly unsupported: authentication, TLS, accounts, persistence, cluster.
use atto_nats_reference::broker_model::{RouterModel, Subscription};
use atto_nats_reference::{Decoder, Frame};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const MAX_CLIENTS: usize = 16;
const MAX_SUBS_PER_CLIENT: usize = 128;
const MAX_SUBSCRIPTIONS: usize = MAX_CLIENTS * MAX_SUBS_PER_CLIENT;
const MAX_PAYLOAD: usize = 64 * 1024;
const MAX_HEADERS: usize = 4096;
const MAX_OUTBOUND: usize = 16;
const INFO: &[u8] = b"INFO {\"server_id\":\"rust-reference\",\"version\":\"0.1\",\"proto\":1,\"headers\":true,\"max_payload\":65536}\r\n";

struct Client {
    output: SyncSender<Vec<u8>>,
    socket: TcpStream,
}
struct ConnectionPermit(Arc<AtomicUsize>);
impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
struct Target {
    client: u64,
    sid: u64,
    delivered: u64,
    maximum: Option<u64>,
}
struct Broker {
    router: RouterModel,
    next_client: u64,
    next_sub: u64,
    clients: BTreeMap<u64, Client>,
    by_client: BTreeMap<u64, BTreeMap<u64, u64>>,
    targets: BTreeMap<u64, Target>,
}
impl Broker {
    fn new() -> Self {
        Self {
            router: RouterModel::new(MAX_SUBSCRIPTIONS),
            next_client: 1,
            next_sub: 1,
            clients: BTreeMap::new(),
            by_client: BTreeMap::new(),
            targets: BTreeMap::new(),
        }
    }
    fn register(&mut self, output: SyncSender<Vec<u8>>, socket: TcpStream) -> Option<u64> {
        if self.clients.len() >= MAX_CLIENTS {
            return None;
        }
        let id = self.next_client;
        self.next_client = id.checked_add(1)?;
        self.clients.insert(id, Client { output, socket });
        self.by_client.insert(id, BTreeMap::new());
        Some(id)
    }
    fn remove_subscription(&mut self, client: u64, sid: u64) {
        if let Some(global) = self.by_client.get_mut(&client).and_then(|m| m.remove(&sid)) {
            self.router.unsubscribe(global);
            self.targets.remove(&global);
        }
    }
    fn remove_client(&mut self, client: u64) {
        if let Some(subs) = self.by_client.remove(&client) {
            for global in subs.into_values() {
                self.router.unsubscribe(global);
                self.targets.remove(&global);
            }
        }
        if let Some(sender) = self.clients.remove(&client) {
            let _ = sender.socket.shutdown(Shutdown::Both);
        }
    }
    fn send(&mut self, client: u64, bytes: Vec<u8>) {
        let status = self.clients.get(&client).map(|c| c.output.try_send(bytes));
        if matches!(
            status,
            Some(Err(TrySendError::Full(_) | TrySendError::Disconnected(_)))
        ) {
            // Slow or detached client must not accumulate an unbounded queue.
            self.remove_client(client);
        }
    }
    fn subscribe(
        &mut self,
        client: u64,
        sid: u64,
        subject: &str,
        queue: Option<&str>,
    ) -> io::Result<()> {
        let owned = self
            .by_client
            .get(&client)
            .ok_or_else(|| invalid("unknown client"))?;
        if owned.contains_key(&sid) || owned.len() >= MAX_SUBS_PER_CLIENT {
            return Err(invalid("duplicate SID or subscription budget"));
        }
        let global = self.next_sub;
        let next = global
            .checked_add(1)
            .ok_or_else(|| invalid("subscription ID overflow"))?;
        self.router
            .subscribe(Subscription {
                id: global,
                subject: subject.to_owned(),
                queue: queue.map(str::to_owned),
            })
            .map_err(|_| invalid("subscription rejected"))?;
        self.next_sub = next;
        self.by_client
            .get_mut(&client)
            .expect("active session")
            .insert(sid, global);
        self.targets.insert(
            global,
            Target {
                client,
                sid,
                delivered: 0,
                maximum: None,
            },
        );
        Ok(())
    }
    fn unsubscribe(&mut self, client: u64, sid: u64, maximum: Option<u64>) {
        let Some(global) = self
            .by_client
            .get(&client)
            .and_then(|m| m.get(&sid))
            .copied()
        else {
            return;
        };
        match maximum {
            None => self.remove_subscription(client, sid),
            Some(maximum) => {
                let Some(target) = self.targets.get_mut(&global) else {
                    return;
                };
                target.maximum = Some(maximum);
                if target.delivered >= maximum {
                    self.remove_subscription(client, sid);
                }
            }
        }
    }
    fn publish_from(
        &mut self,
        client: u64,
        subject: &str,
        reply: Option<&str>,
        headers: &[u8],
        payload: &[u8],
    ) -> io::Result<()> {
        // A slow publisher may have been evicted by routing a previous
        // frame in the same decoded read. Local CONNECT state is not authority.
        if !self.clients.contains_key(&client) {
            return Err(invalid("evicted publisher"));
        }
        if headers.len() > MAX_HEADERS || payload.len() > MAX_PAYLOAD.saturating_sub(headers.len())
        {
            return Err(invalid("publish exceeds advertised total payload budget"));
        }
        self.publish(subject, reply, headers, payload);
        Ok(())
    }

    fn publish(&mut self, subject: &str, reply: Option<&str>, headers: &[u8], payload: &[u8]) {
        let selected = self.router.recipients(subject);
        let mut expire = Vec::new();
        let mut disconnect = Vec::new();
        for id in selected {
            let Some(target) = self.targets.get_mut(&id) else {
                continue;
            };
            let prefix = if headers.is_empty() {
                match reply {
                    Some(reply) => {
                        format!("MSG {subject} {} {reply} {}\r\n", target.sid, payload.len())
                    }
                    None => format!("MSG {subject} {} {}\r\n", target.sid, payload.len()),
                }
            } else {
                match reply {
                    Some(reply) => format!(
                        "HMSG {subject} {} {reply} {} {}\r\n",
                        target.sid,
                        headers.len(),
                        headers.len() + payload.len()
                    ),
                    None => format!(
                        "HMSG {subject} {} {} {}\r\n",
                        target.sid,
                        headers.len(),
                        headers.len() + payload.len()
                    ),
                }
            };
            let mut bytes = Vec::with_capacity(prefix.len() + headers.len() + payload.len() + 2);
            bytes.extend_from_slice(prefix.as_bytes());
            bytes.extend_from_slice(headers);
            bytes.extend_from_slice(payload);
            bytes.extend_from_slice(b"\r\n");
            if let Some(out) = self.clients.get(&target.client) {
                if out.output.try_send(bytes).is_err() {
                    disconnect.push(target.client);
                }
            }
            target.delivered += 1;
            if target.maximum.is_some_and(|max| target.delivered >= max) {
                expire.push((target.client, target.sid));
            }
        }
        for (client, sid) in expire {
            self.remove_subscription(client, sid);
        }
        disconnect.sort_unstable();
        disconnect.dedup();
        for client in disconnect {
            self.remove_client(client);
        }
    }
}
fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}
fn writer(mut socket: TcpStream, receiver: Receiver<Vec<u8>>) {
    for message in receiver {
        if socket.write_all(&message).is_err() {
            break;
        }
    }
    let _ = socket.shutdown(Shutdown::Both);
}
fn handle_control(
    broker: &Arc<Mutex<Broker>>,
    client: u64,
    raw: &[u8],
    connected: &mut bool,
) -> io::Result<()> {
    let line = std::str::from_utf8(raw).map_err(|_| invalid("invalid control UTF-8"))?;
    let fields: Vec<&str> = line.split_ascii_whitespace().collect();
    match fields.first().copied() {
        Some("CONNECT") => {
            if *connected {
                return Err(invalid("duplicate CONNECT"));
            }
            *connected = true;
        }
        Some("PING") => broker
            .lock()
            .map_err(|_| invalid("poisoned broker"))?
            .send(client, b"PONG\r\n".to_vec()),
        Some("PONG") => {}
        Some("SUB") if *connected => {
            let (subject, queue, sid) = match fields.as_slice() {
                [_, subject, sid] => (*subject, None, *sid),
                [_, subject, queue, sid] => (*subject, Some(*queue), *sid),
                _ => return Err(invalid("invalid SUB")),
            };
            let sid = sid.parse().map_err(|_| invalid("invalid SID"))?;
            broker
                .lock()
                .map_err(|_| invalid("poisoned broker"))?
                .subscribe(client, sid, subject, queue)?;
        }
        Some("UNSUB") if *connected => {
            let sid: u64 = fields[1].parse().map_err(|_| invalid("invalid SID"))?;
            let maximum = fields
                .get(2)
                .map(|s| s.parse::<u64>().map_err(|_| invalid("invalid max")))
                .transpose()?;
            broker
                .lock()
                .map_err(|_| invalid("poisoned broker"))?
                .unsubscribe(client, sid, maximum);
        }
        _ => return Err(invalid("unrecognized or unauthenticated client command")),
    }
    Ok(())
}
fn serve_client(mut socket: TcpStream, broker: Arc<Mutex<Broker>>) -> io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(30)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    socket.set_nodelay(true)?;
    let outbound = socket.try_clone()?;
    let control = socket.try_clone()?;
    let (tx, rx) = sync_channel(MAX_OUTBOUND);
    let id = {
        let mut state = broker.lock().map_err(|_| invalid("poisoned broker"))?;
        state.register(tx, control)
    };
    let Some(id) = id else {
        return Err(invalid("connection limit"));
    };
    let writer = thread::spawn(move || writer(outbound, rx));
    let answer = (|| {
        let mut decoder = Decoder::new();
        let mut chunk = [0_u8; 8192];
        let mut connected = false;
        loop {
            let received = socket.read(&mut chunk)?;
            if received == 0 {
                break;
            }
            for frame in decoder
                .push(&chunk[..received])
                .map_err(|_| invalid("NATS decode failed"))?
            {
                match frame {
                    Frame::Control(line) => handle_control(&broker, id, &line, &mut connected)?,
                    Frame::Publish {
                        subject,
                        reply,
                        headers,
                        payload,
                    } => {
                        if !connected {
                            return Err(invalid("publish not authorized or oversized"));
                        }
                        broker
                            .lock()
                            .map_err(|_| invalid("poisoned broker"))?
                            .publish_from(id, &subject, reply.as_deref(), &headers, &payload)?;
                    }
                }
            }
        }
        Ok(())
    })();
    broker
        .lock()
        .map_err(|_| invalid("poisoned broker"))?
        .remove_client(id);
    let _ = writer.join();
    answer
}
fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: core_reference_server 127.0.0.1:PORT",
        ));
    }
    let address: SocketAddr = args[1]
        .parse()
        .map_err(|_| invalid("numeric bind address required"))?;
    if !address.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "loopback only",
        ));
    }
    let listener = TcpListener::bind(address)?;
    println!("NATS_RUST_REFERENCE={}", listener.local_addr()?);
    io::stdout().flush()?;
    let broker = Arc::new(Mutex::new(Broker::new()));
    let active = Arc::new(AtomicUsize::new(0));
    for connection in listener.incoming() {
        let socket = connection?;
        // Reserve capacity BEFORE allocating any connection worker.
        // Failing INFO writes and all later exits release this RAII permit.
        if active
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_CLIENTS).then_some(n + 1)
            })
            .is_err()
        {
            let _ = socket.shutdown(Shutdown::Both);
            continue;
        }
        let permit = ConnectionPermit(Arc::clone(&active));
        let broker = Arc::clone(&broker);
        thread::spawn(move || {
            let _permit = permit;
            // INFO must precede all command responses on this connection.
            let mut info = socket.try_clone().ok();
            if let Some(ref mut output) = info {
                if output.write_all(INFO).is_err() {
                    return;
                }
            } else {
                return;
            }
            let _ = serve_client(socket, broker);
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn socket_pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (socket, _) = listener.accept().unwrap();
        (socket, peer)
    }

    #[test]
    fn evicted_publisher_cannot_route_later_buffered_frames() {
        let mut broker = Broker::new();
        let (slow, _slow_peer) = socket_pair();
        let (fast, _fast_peer) = socket_pair();
        let (slow_tx, _slow_rx) = sync_channel(1);
        let (fast_tx, fast_rx) = sync_channel(4);
        let publisher = broker.register(slow_tx, slow).unwrap();
        let subscriber = broker.register(fast_tx, fast).unwrap();
        broker
            .subscribe(publisher, 1, "events.created", None)
            .unwrap();
        broker
            .subscribe(subscriber, 2, "events.created", None)
            .unwrap();
        // Fill the publisher's output deterministically. Its first publication
        // is authorized, but self-delivery overflows and evicts that session.
        broker.send(publisher, b"PONG\r\n".to_vec());
        broker
            .publish_from(publisher, "events.created", None, b"", b"a")
            .unwrap();
        assert!(!broker.clients.contains_key(&publisher));
        assert!(!broker.by_client.contains_key(&publisher));
        assert_eq!(
            fast_rx.try_recv().unwrap(),
            b"MSG events.created 2 1\r\na\r\n"
        );
        assert!(broker
            .publish_from(publisher, "events.created", None, b"", b"b")
            .is_err());
        assert!(fast_rx.try_recv().is_err());
        // Healthy peers still progress after the eviction.
        broker
            .publish_from(subscriber, "events.created", None, b"", b"c")
            .unwrap();
        assert_eq!(
            fast_rx.try_recv().unwrap(),
            b"MSG events.created 2 1\r\nc\r\n"
        );
    }
    #[test]
    fn total_message_budget_is_checked_before_routing() {
        let mut broker = Broker::new();
        let (socket, _peer) = socket_pair();
        let (tx, rx) = sync_channel(4);
        let id = broker.register(tx, socket).unwrap();
        broker.subscribe(id, 1, "events.created", None).unwrap();
        let headers = b"NATS/1.0\r\n\r\n";
        let max = vec![0; MAX_PAYLOAD - headers.len()];
        broker
            .publish_from(id, "events.created", None, headers, &max)
            .unwrap();
        assert!(rx.try_recv().unwrap().starts_with(b"HMSG "));
        let excess = vec![0; MAX_PAYLOAD - headers.len() + 1];
        assert!(broker
            .publish_from(id, "events.created", None, headers, &excess)
            .is_err());
        assert!(rx.try_recv().is_err());
        assert!(broker
            .publish_from(id, "events.created", None, &vec![0; MAX_HEADERS + 1], b"a")
            .is_err());
        assert!(rx.try_recv().is_err());
        broker
            .publish_from(id, "events.created", None, b"", &vec![0; MAX_PAYLOAD])
            .unwrap();
        assert!(rx.try_recv().unwrap().starts_with(b"MSG "));
    }
}
