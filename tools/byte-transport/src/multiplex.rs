//! Single-guest-process byte multiplexing. NO NATS protocol or broker logic.
//! Host->guest: OPEN, DATA, END_INPUT, CLOSE. Guest->host: DATA, CLOSE.
//! Opaque frames: u8 kind, u64 session (little endian), u32 byte count,
//! followed by exactly byte count raw bytes. Frame byte payloads are not parsed.
//! This is a development adapter, not a replacement for Atto-owned async I/O.
use crate::{ensure_loopback, Config};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const MAX_FRAME_BYTES: usize = 65536;
const INGRESS_QUEUE: usize = 256;
const OUTBOUND_QUEUE_PER_SESSION: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Open,
    Data,
    EndInput,
    Close,
}

impl FrameKind {
    fn from_byte(value: u8) -> io::Result<Self> {
        match value {
            1 => Ok(Self::Open),
            2 => Ok(Self::Data),
            3 => Ok(Self::EndInput),
            4 => Ok(Self::Close),
            _ => Err(invalid("invalid transport frame kind")),
        }
    }

    fn byte(self) -> u8 {
        match self {
            Self::Open => 1,
            Self::Data => 2,
            Self::EndInput => 3,
            Self::Close => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub kind: FrameKind,
    pub session: u64,
    pub bytes: Vec<u8>,
}

impl Frame {
    pub fn control(kind: FrameKind, session: u64) -> Self {
        Self {
            kind,
            session,
            bytes: Vec::new(),
        }
    }

    pub fn data(session: u64, bytes: Vec<u8>) -> Self {
        Self {
            kind: FrameKind::Data,
            session,
            bytes,
        }
    }

    fn validate(&self) -> io::Result<()> {
        if self.session == 0 || self.bytes.len() > MAX_FRAME_BYTES {
            return Err(invalid("invalid session or oversized transport payload"));
        }
        if self.kind != FrameKind::Data && !self.bytes.is_empty() {
            return Err(invalid("control frame cannot contain data"));
        }
        Ok(())
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn read_frame<R: Read>(input: &mut R) -> io::Result<Option<Frame>> {
    let mut start = [0_u8; 1];
    if input.read(&mut start)? == 0 {
        return Ok(None);
    }
    let kind = FrameKind::from_byte(start[0])?;
    let mut fixed = [0_u8; 12];
    input.read_exact(&mut fixed)?;
    let session_bytes: [u8; 8] = fixed[0..8].try_into().map_err(|_| invalid("session"))?;
    let length_bytes: [u8; 4] = fixed[8..12].try_into().map_err(|_| invalid("length"))?;
    let session = u64::from_le_bytes(session_bytes);
    let length = u32::from_le_bytes(length_bytes) as usize;
    if length > MAX_FRAME_BYTES {
        return Err(invalid("oversized transport payload"));
    }
    let mut bytes = vec![0_u8; length];
    input.read_exact(&mut bytes)?;
    let result = Frame {
        kind,
        session,
        bytes,
    };
    result.validate()?;
    Ok(Some(result))
}

pub fn write_frame<W: Write>(output: &mut W, frame: &Frame) -> io::Result<()> {
    frame.validate()?;
    output.write_all(&[frame.kind.byte()])?;
    output.write_all(&frame.session.to_le_bytes())?;
    output.write_all(&(frame.bytes.len() as u32).to_le_bytes())?;
    output.write_all(&frame.bytes)?;
    Ok(())
}

struct Session {
    outbound: SyncSender<Vec<u8>>,
    socket: TcpStream,
    // An EOF half-close may still be followed by replies. Give the guest a
    // bounded window to retire the session, then reclaim it unconditionally.
    eof_deadline: Option<Instant>,
}
type Sessions = Arc<Mutex<BTreeMap<u64, Session>>>;

fn session_count(sessions: &Sessions) -> io::Result<usize> {
    sessions
        .lock()
        .map(|guard| guard.len())
        .map_err(|_| invalid("session index poisoned"))
}

fn remove_session(sessions: &Sessions, id: u64) -> io::Result<()> {
    let removed = sessions
        .lock()
        .map_err(|_| invalid("session index poisoned"))?
        .remove(&id);
    if let Some(item) = removed {
        let _ = item.socket.shutdown(Shutdown::Read);
        // Dropping the queue sender lets the writer finish buffered frames
        // before it closes the socket output half.
    }
    Ok(())
}

fn mark_end_input(sessions: &Sessions, id: u64, timeout: Duration) -> io::Result<()> {
    if let Some(item) = sessions
        .lock()
        .map_err(|_| invalid("session index poisoned"))?
        .get_mut(&id)
    {
        item.eof_deadline = Some(Instant::now() + timeout);
    }
    // Guest CLOSE may already have retired the session. IDs are never reused.
    Ok(())
}

/// Expiration is driven by the existing accept loop, not an unbounded reaper
/// thread per connection. The guest must receive CLOSE after forced retirement
/// or the whole bridge stops: otherwise its subscriptions could survive.
fn reap_half_closed_sessions(
    sessions: &Sessions,
    guest_input: &SyncSender<Frame>,
    fatal_ingress: &Arc<AtomicBool>,
) -> io::Result<()> {
    let now = Instant::now();
    let expired: Vec<u64> = sessions
        .lock()
        .map_err(|_| invalid("session index poisoned"))?
        .iter()
        .filter_map(|(&id, item)| {
            item.eof_deadline
                .filter(|deadline| *deadline <= now)
                .map(|_| id)
        })
        .collect();

    for id in expired {
        // Guest CLOSE can race with this scan; never emit CLOSE twice and
        // never target an unrelated session (monotone, non-reused IDs).
        let retired = sessions
            .lock()
            .map_err(|_| invalid("session index poisoned"))?
            .remove(&id);
        if let Some(item) = retired {
            let _ = item.socket.shutdown(Shutdown::Both);
            drop(item);
            if guest_input
                .try_send(Frame::control(FrameKind::Close, id))
                .is_err()
            {
                fatal_ingress.store(true, Ordering::Release);
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "lost mandatory CLOSE after half-closed session deadline",
                ));
            }
        }
    }
    Ok(())
}

fn guest_output_loop<R: Read>(
    stdout: &mut R,
    sessions: &Sessions,
    guest_input: &SyncSender<Frame>,
    fatal_ingress: &Arc<AtomicBool>,
) -> io::Result<()> {
    loop {
        let frame = read_frame(stdout)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "guest stdout closed"))?;
        match frame.kind {
            FrameKind::Data => {
                let sender = sessions
                    .lock()
                    .map_err(|_| invalid("session index poisoned"))?
                    .get(&frame.session)
                    .map(|item| item.outbound.clone());
                if let Some(sender) = sender {
                    match sender.try_send(frame.bytes) {
                        Ok(()) => {}
                        Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                            // Overflow is fail-closed for the affected session
                            // rather than memory growth or a blocked guest reader.
                            remove_session(sessions, frame.session)?;
                            if guest_input
                                .try_send(Frame::control(FrameKind::Close, frame.session))
                                .is_err()
                            {
                                // Guest may otherwise retain a no-longer-live
                                // actor/subscription. Stop the entire instance.
                                fatal_ingress.store(true, Ordering::Release);
                            }
                        }
                    }
                }
                // A late frame for a retired session is discarded, not
                // forwarded to a newer session (IDs are never reused).
            }
            FrameKind::Close => remove_session(sessions, frame.session)?,
            FrameKind::Open | FrameKind::EndInput => {
                return Err(invalid("guest attempted host-only frame kind"));
            }
        }
    }
}

fn start_socket_workers(
    socket: TcpStream,
    id: u64,
    timeout: Duration,
    sessions: &Sessions,
    guest_input: &SyncSender<Frame>,
    fatal_ingress: &Arc<AtomicBool>,
) -> io::Result<()> {
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))?;
    let mut inbound = socket.try_clone()?;
    let mut outbound = socket.try_clone()?;
    let (tx, rx): (SyncSender<Vec<u8>>, Receiver<Vec<u8>>) =
        mpsc::sync_channel(OUTBOUND_QUEUE_PER_SESSION);

    sessions
        .lock()
        .map_err(|_| invalid("session index poisoned"))?
        .insert(
            id,
            Session {
                outbound: tx,
                socket,
                eof_deadline: None,
            },
        );

    // Never block the accept loop on a guest that stopped reading stdin.
    // An OPEN frame MUST be admitted before workers begin reading the
    // socket, or the session is torn down and the entire host fails closed.
    if let Err(error) = guest_input.try_send(Frame::control(FrameKind::Open, id)) {
        remove_session(sessions, id)?;
        return Err(match error {
            TrySendError::Full(_) => io::Error::new(
                io::ErrorKind::WouldBlock,
                "guest ingress saturated while admitting a session",
            ),
            TrySendError::Disconnected(_) => {
                io::Error::new(io::ErrorKind::BrokenPipe, "guest input closed")
            }
        });
    }

    thread::spawn(move || {
        for chunk in rx {
            if outbound.write_all(&chunk).is_err() {
                break;
            }
        }
        let _ = outbound.shutdown(Shutdown::Write);
    });

    let guest_input = guest_input.clone();
    let sessions = Arc::clone(sessions);
    let fatal_ingress = Arc::clone(fatal_ingress);
    thread::spawn(move || {
        let mut buffer = [0_u8; 8192];
        loop {
            match inbound.read(&mut buffer) {
                Ok(0) => {
                    // A lost END_INPUT would leave a guest session open
                    // indefinitely. Fail the whole bridge rather than
                    // claiming a safely closed session.
                    if guest_input
                        .try_send(Frame::control(FrameKind::EndInput, id))
                        .is_err()
                        || mark_end_input(&sessions, id, timeout).is_err()
                    {
                        fatal_ingress.store(true, Ordering::Release);
                        let _ = remove_session(&sessions, id);
                    }
                    break;
                }
                Ok(count) => {
                    // Bounded fail-closed admission: no worker may block
                    // forever on a guest that is not consuming stdin.
                    if guest_input
                        .try_send(Frame::data(id, buffer[..count].to_vec()))
                        .is_err()
                    {
                        let _ = remove_session(&sessions, id);
                        if guest_input
                            .try_send(Frame::control(FrameKind::Close, id))
                            .is_err()
                        {
                            fatal_ingress.store(true, Ordering::Release);
                        }
                        break;
                    }
                }
                Err(_) => {
                    if guest_input
                        .try_send(Frame::control(FrameKind::Close, id))
                        .is_err()
                    {
                        fatal_ingress.store(true, Ordering::Release);
                    }
                    let _ = remove_session(&sessions, id);
                    break;
                }
            }
        }
    });
    Ok(())
}

/// One guest process owns all accepted sessions and can route between actors.
/// The host never parses NATS; only tags binary session frames.
///
/// The caller/CLI must verify the guest executable digest and provenance first.
pub fn serve_multiplex(listener: TcpListener, cfg: Config) -> io::Result<()> {
    cfg.validate()?;
    ensure_loopback(listener.local_addr()?)?;
    listener.set_nonblocking(true)?;

    let mut child = Command::new(&cfg.guest_binary)
        .args(&cfg.guest_args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| invalid("guest stdin absent"))?;
    let mut output = child
        .stdout
        .take()
        .ok_or_else(|| invalid("guest stdout absent"))?;
    let sessions: Sessions = Arc::new(Mutex::new(BTreeMap::new()));
    let fatal_ingress = Arc::new(AtomicBool::new(false));
    let (in_tx, in_rx): (SyncSender<Frame>, Receiver<Frame>) = mpsc::sync_channel(INGRESS_QUEUE);
    let input_pump = thread::spawn(move || -> io::Result<()> {
        for frame in in_rx {
            write_frame(&mut input, &frame)?;
            input.flush()?;
        }
        Ok(())
    });

    let (done_tx, done_rx) = mpsc::channel();
    let out_sessions = Arc::clone(&sessions);
    let out_input = in_tx.clone();
    let out_fatal = Arc::clone(&fatal_ingress);
    let output_pump = thread::spawn(move || {
        let result = guest_output_loop(&mut output, &out_sessions, &out_input, &out_fatal);
        let _ = done_tx.send(result);
    });

    let mut accepted = 0_usize;
    let mut next_session = 1_u64;
    let result = loop {
        if fatal_ingress.load(Ordering::Acquire) {
            break Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "lost mandatory guest session close/end-input event",
            ));
        }
        if let Err(error) = reap_half_closed_sessions(&sessions, &in_tx, &fatal_ingress) {
            break Err(error);
        }
        match done_rx.try_recv() {
            Ok(Ok(())) => {
                break Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "guest output stopped without shutdown",
                ));
            }
            Ok(Err(error)) => break Err(error),
            Err(TryRecvError::Disconnected) => {
                break Err(invalid("guest output monitor failed"));
            }
            Err(TryRecvError::Empty) => {}
        }
        if cfg.max_accepts.is_some_and(|limit| accepted >= limit) {
            match session_count(&sessions) {
                Ok(0) => break Ok(()),
                Ok(_) => {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(error) => break Err(error),
            }
        }
        match listener.accept() {
            Ok((socket, _)) => {
                accepted += 1;
                let active = match session_count(&sessions) {
                    Ok(count) => count,
                    Err(error) => break Err(error),
                };
                if active >= cfg.max_active_sessions {
                    let _ = socket.shutdown(Shutdown::Both);
                    continue;
                }
                let id = next_session;
                next_session = match next_session.checked_add(1) {
                    Some(value) => value,
                    None => break Err(invalid("session ID exhausted")),
                };
                if let Err(error) = start_socket_workers(
                    socket,
                    id,
                    cfg.session_timeout,
                    &sessions,
                    &in_tx,
                    &fatal_ingress,
                ) {
                    break Err(error);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => break Err(error),
        }
    };
    if let Ok(mut guard) = sessions.lock() {
        for session in guard.values() {
            let _ = session.socket.shutdown(Shutdown::Both);
        }
        guard.clear();
    }
    drop(in_tx);
    let _ = child.kill();
    let _ = child.wait();
    let _ = input_pump.join();
    let _ = output_pump.join();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn framed_bytes_are_binary_safe() {
        let data = vec![0, 255, b'\r', b'\n', 0, b'x'];
        let frame = Frame::data(53, data);
        let mut encoded = Vec::new();
        write_frame(&mut encoded, &frame).unwrap();
        assert_eq!(read_frame(&mut Cursor::new(encoded)).unwrap(), Some(frame));
    }

    #[test]
    fn a_saturated_guest_ingress_never_blocks_socket_admission() {
        let (tx, _rx) = mpsc::sync_channel(1);
        tx.try_send(Frame::control(FrameKind::Open, 99)).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let _client = TcpStream::connect(addr).unwrap();
        let (socket, _) = listener.accept().unwrap();
        let sessions: Sessions = Arc::new(Mutex::new(BTreeMap::new()));
        let fatal = Arc::new(AtomicBool::new(false));
        let result =
            start_socket_workers(socket, 100, Duration::from_secs(1), &sessions, &tx, &fatal);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert_eq!(session_count(&sessions).unwrap(), 0);
    }

    #[test]
    fn guest_rejects_unauthorized_directional_frame_kinds() {
        let (tx, _rx) = mpsc::sync_channel(1);
        let sessions: Sessions = Arc::new(Mutex::new(BTreeMap::new()));
        let fatal = Arc::new(AtomicBool::new(false));
        let mut guest_output = Vec::new();
        write_frame(&mut guest_output, &Frame::control(FrameKind::Open, 1)).unwrap();
        assert_eq!(
            guest_output_loop(&mut Cursor::new(guest_output), &sessions, &tx, &fatal)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn outbound_overflow_with_lost_close_fails_entire_guest_instance() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server_socket, _) = listener.accept().unwrap();
        let (queue_tx, _queue_rx) = mpsc::sync_channel(0);
        let sessions: Sessions = Arc::new(Mutex::new(BTreeMap::new()));
        sessions.lock().unwrap().insert(
            42,
            Session {
                outbound: queue_tx,
                socket: server_socket,
                eof_deadline: None,
            },
        );
        let (guest_tx, _guest_rx) = mpsc::sync_channel(1);
        guest_tx
            .try_send(Frame::control(FrameKind::Open, 1))
            .unwrap();
        let fatal = Arc::new(AtomicBool::new(false));
        let mut guest_output = Vec::new();
        write_frame(&mut guest_output, &Frame::data(42, vec![0, 255])).unwrap();
        let _ = guest_output_loop(&mut Cursor::new(guest_output), &sessions, &guest_tx, &fatal);
        assert!(fatal.load(Ordering::Acquire));
        assert_eq!(session_count(&sessions).unwrap(), 0);
    }

    #[test]
    fn half_closed_client_is_reaped_after_bounded_reply_grace() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (socket, _) = listener.accept().unwrap();
        let sessions: Sessions = Arc::new(Mutex::new(BTreeMap::new()));
        let fatal = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(8);
        start_socket_workers(
            socket,
            123,
            Duration::from_millis(30),
            &sessions,
            &tx,
            &fatal,
        )
        .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(1)).unwrap().kind,
            FrameKind::Open
        );
        client.shutdown(Shutdown::Write).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(1)).unwrap().kind,
            FrameKind::EndInput
        );
        for _ in 0..100 {
            if sessions
                .lock()
                .unwrap()
                .get(&123)
                .and_then(|session| session.eof_deadline)
                .is_some()
            {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        let has_deadline = sessions
            .lock()
            .unwrap()
            .get(&123)
            .unwrap()
            .eof_deadline
            .is_some();
        assert!(has_deadline);
        // Test the boundary deterministically without depending on scheduler
        // timing: the guest does not send CLOSE on END_INPUT.
        sessions.lock().unwrap().get_mut(&123).unwrap().eof_deadline =
            Some(Instant::now() + Duration::from_secs(30));
        reap_half_closed_sessions(&sessions, &tx, &fatal).unwrap();
        assert_eq!(session_count(&sessions).unwrap(), 1);
        sessions.lock().unwrap().get_mut(&123).unwrap().eof_deadline =
            Some(Instant::now() - Duration::from_millis(1));
        reap_half_closed_sessions(&sessions, &tx, &fatal).unwrap();
        assert_eq!(session_count(&sessions).unwrap(), 0);
        let close = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(close, Frame::control(FrameKind::Close, 123));
        assert!(!fatal.load(Ordering::Acquire));
    }

    #[test]
    fn undeliverable_expiry_close_fails_entire_bridge() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (socket, _) = listener.accept().unwrap();
        let sessions: Sessions = Arc::new(Mutex::new(BTreeMap::new()));
        let (outbound, _rx) = mpsc::sync_channel(1);
        sessions.lock().unwrap().insert(
            999,
            Session {
                outbound,
                socket,
                eof_deadline: Some(Instant::now() - Duration::from_millis(1)),
            },
        );
        let (guest_tx, _guest_rx) = mpsc::sync_channel(0);
        let fatal = Arc::new(AtomicBool::new(false));
        let err = reap_half_closed_sessions(&sessions, &guest_tx, &fatal).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(session_count(&sessions).unwrap(), 0);
        assert!(fatal.load(Ordering::Acquire));
    }

    #[test]
    fn malformed_frames_fail_closed() {
        assert!(write_frame(&mut Vec::new(), &Frame::data(0, vec![1])).is_err());
        assert!(write_frame(
            &mut Vec::new(),
            &Frame {
                kind: FrameKind::Open,
                session: 7,
                bytes: vec![1]
            }
        )
        .is_err());
        let mut oversized = vec![2_u8];
        oversized.extend_from_slice(&1_u64.to_le_bytes());
        oversized.extend_from_slice(&((MAX_FRAME_BYTES + 1) as u32).to_le_bytes());
        assert!(read_frame(&mut Cursor::new(oversized)).is_err());
        assert!(read_frame(&mut Cursor::new(vec![2, 1, 2])).is_err());
        assert!(read_frame(&mut Cursor::new(Vec::<u8>::new()))
            .unwrap()
            .is_none());
    }
}
