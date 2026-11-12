//! Source-only safety guard: old integer actor mail must never authorize
//! privileged broker transitions. NOT an Atto guest/compiler execution test.
use std::path::{Path, PathBuf};

const LEGACY_INT_ACTORS: [&str; 10] = [
    "src/main.atto",
    "src/net/listener.atto",
    "src/net/connection.atto",
    "src/core/router.atto",
    "src/core/queue_groups.atto",
    "src/jetstream/stream.atto",
    "src/jetstream/consumer.atto",
    "src/storage/wal.atto",
    "src/cluster/raft.atto",
    "src/security/quotas.atto",
];

const MAIL_MARKER: &str = "receive(ActorMail<int> mail): void {";

fn mail_body(source: &str) -> Option<&str> {
    let (_, rest) = source.split_once(MAIL_MARKER)?;
    if rest.contains(MAIL_MARKER) {
        return None;
    }
    let (body, _) = rest.split_once("\n  }\nend")?;
    Some(body)
}

fn executable_tokens(body: &str) -> String {
    body.lines()
        .map(|line| line.split_once("//").map_or(line, |(code, _)| code).trim())
        .collect::<Vec<_>>()
        .join("")
}

fn walk_atto(root: &Path, paths: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root).expect("read Atto source directory") {
        let path = entry.expect("read Atto source entry").path();
        if path.is_dir() {
            walk_atto(&path, paths);
        } else if path.extension().is_some_and(|ext| ext == "atto") {
            paths.push(path);
        }
    }
}

#[test]
fn every_integer_user_mail_ingress_is_deny_all() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut source_paths = Vec::new();
    walk_atto(&repo.join("src"), &mut source_paths);
    let mut inspected = 0;
    for path in source_paths {
        let source = std::fs::read_to_string(&path).expect("read actor source");
        if source.contains(MAIL_MARKER) {
            let relative = path.strip_prefix(&repo).unwrap().to_str().unwrap();
            assert!(
                LEGACY_INT_ACTORS.contains(&relative),
                "unreviewed integer user-mail handler: {relative}"
            );
            assert!(
                source.contains("state {") && source.contains("critical "),
                "actor state/critical scaffold missing in {relative}"
            );
            let body = mail_body(&source).expect("one lexical integer mailbox handler");
            assert_eq!(
                executable_tokens(body),
                "return;",
                "privileged user-mail transition in {relative}"
            );
            inspected += 1;
        }
    }
    assert_eq!(inspected, LEGACY_INT_ACTORS.len());
}

#[test]
fn negative_mutation_user_mail_admin_transition_is_detected() {
    let safe = "receive(ActorMail<int> mail): void {\n    // deny all\n    return;\n  }\nend";
    let forged_stop = "receive(ActorMail<int> mail): void {\n    if mail.value == -1 then\n      self.close_session();\n    fi\n    return;\n  }\nend";
    let forged_term = "receive(ActorMail<int> mail): void {\n    self.observe_higher_term(mail.value);\n    return;\n  }\nend";
    assert_eq!(executable_tokens(mail_body(safe).unwrap()), "return;");
    for malicious in [forged_stop, forged_term] {
        assert_ne!(
            executable_tokens(mail_body(malicious).unwrap()),
            "return;",
            "source-only guard failed to notice unsafe mutation"
        );
    }
}

#[test]
fn main_does_not_forge_broker_control_mail() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/main.atto");
    let source = std::fs::read_to_string(repo).unwrap();
    assert!(
        !source.contains("broker.send("),
        "main must not send arbitrary user-mail administration commands"
    );
}
