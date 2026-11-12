//! Byte-framing oracle tests only. Not compiled Atto or broker delivery.
use atto_nats_reference::{Decoder, Error, Frame};

#[test]
fn binary_pub_with_embedded_ping_matches_every_tcp_split() {
    let wire = b"PUB events.created 8\r\nPING\r\n\0\xff\r\nPING\r\n";
    for split in 0..=wire.len() {
        let mut decoder = Decoder::new();
        let mut frames = decoder.push(&wire[..split]).unwrap();
        frames.extend(decoder.push(&wire[split..]).unwrap());
        assert_eq!(frames.len(), 2, "split at byte {split}");
        assert_eq!(
            frames[0],
            Frame::Publish {
                subject: "events.created".into(),
                reply: None,
                headers: vec![],
                payload: b"PING\r\n\0\xff".to_vec(),
            }
        );
        assert_eq!(frames[1], Frame::Control(b"PING\r\n".to_vec()));
        assert_eq!(decoder.buffered_bytes(), 0);
    }
}

#[test]
fn zero_length_pub_and_binary_crlf_are_not_commands() {
    let mut decoder = Decoder::new();
    let frames = decoder
        .push(b"PUB x 0\r\n\r\nPUB x 3\r\n\0\r\n\r\nPING\r\n")
        .unwrap();
    assert_eq!(frames.len(), 3);
    assert!(matches!(
        &frames[0],
        Frame::Publish { payload, .. } if payload.is_empty()
    ));
    assert!(matches!(
        &frames[1],
        Frame::Publish { payload, .. } if payload == b"\0\r\n"
    ));
    assert_eq!(frames[2], Frame::Control(b"PING\r\n".to_vec()));
}

#[test]
fn malformed_pub_frames_poison_decoder_instead_of_dispatching() {
    for input in [
        b"PUB foo 1048577\r\n".as_slice(),
        b"PUB foo.* 1\r\nx\r\n",
        b"PUB foo..bar 1\r\nx\r\n",
        b"PUB foo -1\r\n",
        b"PUB foo 2\r\nabZZ",
    ] {
        let mut decoder = Decoder::new();
        assert!(decoder.push(input).is_err());
        assert_eq!(decoder.push(b"PING\r\n"), Err(Error::Poisoned));
        assert_eq!(decoder.buffered_bytes(), 0);
    }
}

#[test]
fn incomplete_pub_body_is_not_dispatched_as_a_complete_frame() {
    let mut decoder = Decoder::new();
    assert!(decoder.push(b"PUB foo 5\r\nx").unwrap().is_empty());
    assert_eq!(decoder.buffered_bytes(), b"PUB foo 5\r\nx".len());
}
