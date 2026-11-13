//! Source-only fail-closed regression gate for unauthenticated integer DATA mail.
//! This is NOT a compiler, runtime authorization proof, or broker test.
//! Real CONTROL messages require independent authenticated actor capabilities.
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const INGRESS: &str = "receive(ActorMail<int> mail): void {";
const SOURCES: [&str; 3] = [
    "src/main.atto",
    "src/net/listener.atto",
    "src/net/connection.atto",
];

fn without_line_comments(source: &str) -> String {
    source
        .lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn check_ingress(source: &str) -> Result<(), &'static str> {
    // This deliberately admits only the exact current, reviewed signature.
    // Unrecognized lexical forms fail closed until the native Atto parser
    // and typed capability analysis replace this temporary source-only gate.
    let stripped = without_line_comments(source);
    // Reject *every* alternate receive declaration, including a renamed mail
    // parameter or whitespace variant that would evade the exact signature.
    // This is conservative until the compiler supplies authenticated AST.
    let receiver_count = stripped
        .match_indices("receive")
        .filter(|(offset, word)| {
            let pos = *offset;
            let bytes = stripped.as_bytes();
            let left =
                pos == 0 || (!bytes[pos - 1].is_ascii_alphanumeric() && bytes[pos - 1] != b'_');
            let end = pos + word.len();
            let right =
                end == bytes.len() || (!bytes[end].is_ascii_alphanumeric() && bytes[end] != b'_');
            left && right
        })
        .count();
    if receiver_count != 1 {
        return Err("unexpected or duplicate DATA receiver");
    }
    let mut matches = stripped.match_indices(INGRESS);
    let (start, _) = matches.next().ok_or("missing integer DATA ingress")?;
    if matches.next().is_some() {
        return Err("multiple integer DATA ingress declarations");
    }

    let body_start = start + INGRESS.len();
    let mut depth = 1_usize;
    let mut body_end = None;
    for (offset, byte) in stripped.as_bytes()[body_start..].iter().enumerate() {
        match *byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    body_end = Some(body_start + offset);
                    break;
                }
            }
            _ => {}
        }
    }
    let end = body_end.ok_or("unclosed integer DATA ingress")?;
    let normalized: Vec<u8> = stripped.as_bytes()[body_start..end]
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if normalized.as_slice() != &b"return;"[..] {
        return Err("integer DATA ingress has executable control effects");
    }
    Ok(())
}

fn main() -> ExitCode {
    for path in SOURCES {
        let source = match fs::read_to_string(Path::new(path)) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("NATS_INTEGER_DATA_CONTROL=DENIED: {path}: {error}");
                return ExitCode::FAILURE;
            }
        };
        if let Err(error) = check_ingress(&source) {
            eprintln!("NATS_INTEGER_DATA_CONTROL=DENIED: {path}: {error}");
            return ExitCode::FAILURE;
        }
    }
    println!("NATS_INTEGER_DATA_CONTROL=DENIED (Rust source-only gate)");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::check_ingress;

    fn source(body: &str) -> String {
        format!("define actor Test as\n  receive(ActorMail<int> mail): void {{\n    {body}\n  }}\nend\n")
    }

    #[test]
    fn exact_return_only_is_allowed() {
        assert!(check_ingress(&source("return;")).is_ok());
        assert!(check_ingress(&source("// harmless comment\nreturn;")).is_ok());
        // "received" and "receiver" identifiers are not receive methods.
        assert!(check_ingress(
            &(source("return;") + "\nlet int received_commands = 0;\nlet int receiver_id = 1;")
        )
        .is_ok());
    }

    #[test]
    fn all_integer_control_actions_are_rejected() {
        for body in [
            "self.stop_listener(); return;",
            "if mail.value == 3 then self.close_session(); fi return;",
            "self.handle_state(|s| -> { s.closed = true; }); return;",
            "self.send(1); return;",
            "await self.get_done(); return;",
            "return; self.restart();",
            "return; { self.stop(); }",
        ] {
            assert!(check_ingress(&source(body)).is_err(), "accepted {body}");
        }
    }

    #[test]
    fn malformed_or_ambiguous_declarations_fail_closed() {
        assert!(check_ingress("define actor A as end").is_err());
        assert!(check_ingress(&(source("return;") + &source("return;"))).is_err());
        assert!(check_ingress(
            &(source("return;") + "\nreceive(ActorMail<int> other): void { self.stop(); }")
        )
        .is_err());
        assert!(check_ingress(
            &(source("return;") + "\nreceive (ActorMail<int> x): void { self.stop(); }")
        )
        .is_err());
        assert!(check_ingress(&source("return; {")).is_err());
        assert!(check_ingress(&source("/* disguise */ return;")).is_err());
        assert!(check_ingress(&source("return; // comment\nself.stop();")).is_err());
    }
}
