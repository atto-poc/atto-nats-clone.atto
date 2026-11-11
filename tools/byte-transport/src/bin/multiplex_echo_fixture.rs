//! Test-only byte-echo worker with the same length-prefixed session ABI.
//! Contains NO NATS grammar, subjects, broker state, auth, or routing.
use atto_nats_byte_transport::multiplex::{
    read_frame, write_frame, Frame, FrameKind,
};
use std::io::{self, Write};

fn main() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut input = stdin.lock();
    let mut output = stdout.lock();

    while let Some(frame) = read_frame(&mut input)? {
        match frame.kind {
            FrameKind::Open => {}
            FrameKind::Data => {
                write_frame(&mut output, &Frame::data(frame.session, frame.bytes))?;
                output.flush()?;
            }
            FrameKind::EndInput | FrameKind::Close => {
                write_frame(
                    &mut output,
                    &Frame::control(FrameKind::Close, frame.session),
                )?;
                output.flush()?;
            }
        }
    }
    Ok(())
}
