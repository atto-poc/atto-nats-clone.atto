//! Independent Rust-only negative semantics and source-contract checks for
//! untrusted *typed* Atto ingress. This DOES NOT execute the Atto guest.
use std::path::Path;

const CLASS_NAMES: [&str; 5] = [
    "UntrustedSessionClaim",
    "UntrustedConnect",
    "UntrustedSubscribe",
    "UntrustedUnsubscribe",
    "UntrustedPublishComplete",
];

#[derive(Clone, Copy, Debug)]
struct Identity {
    session: i64,
    incarnation: i64,
    account: i64,
    policy_revision: i64,
}

fn ref_match(claim: Identity, live: Identity) -> bool {
    live.session > 0
        && live.incarnation > 0
        && live.account > 0
        && live.policy_revision > 0
        && claim.session == live.session
        && claim.incarnation == live.incarnation
        && claim.account == live.account
        && claim.policy_revision == live.policy_revision
}

fn ref_publish_shape(declared: i64, received: i64, handle: i64) -> bool {
    handle > 0 && (0..=1_048_576).contains(&declared) && declared == received
}

fn source() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/core/typed_ingress_v1.atto");
    std::fs::read_to_string(path).expect("canonical Atto typed ingress source")
}

#[test]
fn source_defines_only_untrusted_data_and_pure_preflight_functions() {
    let src = source();
    assert!(src.starts_with("use namespace core;"));
    for class in CLASS_NAMES {
        assert!(
            src.contains(&format!("pub define class {class} as")),
            "missing typed request {class}"
        );
    }
    for function in [
        "session_claim_matches_live",
        "preflight_connect",
        "preflight_subscribe",
        "preflight_unsubscribe",
        "preflight_publish_complete",
    ] {
        assert!(
            src.contains(&format!("pub fnc {function}(")),
            "missing typed preflight {function}"
        );
    }
    for critical in [
        "receive(ActorMail<",
        "\n  critical ",
        "handle_state(",
        ".send(",
        "ConnectAuthorized as",
        "Stop as",
        "runtime_mint(",
    ] {
        assert!(
            !src.contains(critical),
            "untrusted request module crossed authority boundary: {critical}"
        );
    }
    for marker in [
        "request.sid <= 0",
        "request.queue_group_id < 0",
        "valid_subscribe_pattern(request.filter)",
        "request.max_messages <= 1048576",
        "valid_publish_subject(request.subject)",
        "request.opaque_body_handle <= 0",
        "request.declared_bytes > 1048576",
        "request.received_bytes != request.declared_bytes",
    ] {
        assert!(src.contains(marker), "missing fail-closed guard: {marker}");
    }
}

#[test]
fn independent_reference_rejects_all_stale_identity_mutations() {
    let live = Identity {
        session: 42,
        incarnation: 7,
        account: 3,
        policy_revision: 11,
    };
    assert!(ref_match(live, live));
    for forged in [
        Identity {
            session: 43,
            ..live
        },
        Identity {
            incarnation: 6,
            ..live
        },
        Identity { account: 4, ..live },
        Identity {
            policy_revision: 10,
            ..live
        },
        Identity { session: 0, ..live },
        Identity {
            incarnation: 0,
            ..live
        },
        Identity { account: 0, ..live },
        Identity {
            policy_revision: 0,
            ..live
        },
    ] {
        assert!(
            !ref_match(forged, live),
            "accepted stale/invalid {forged:?}"
        );
    }
    for malformed_live in [
        Identity { session: 0, ..live },
        Identity {
            incarnation: 0,
            ..live
        },
        Identity { account: 0, ..live },
        Identity {
            policy_revision: 0,
            ..live
        },
    ] {
        assert!(!ref_match(malformed_live, malformed_live));
    }
}

#[test]
fn independent_reference_publish_shape_rejects_truncation_and_overflow() {
    for length in [0, 1, 65_536, 1_048_576] {
        assert!(ref_publish_shape(length, length, 9));
        assert!(!ref_publish_shape(length, length, 0));
        assert!(!ref_publish_shape(length, length, -1));
        assert!(!ref_publish_shape(length, length + 1, 9));
    }
    for length in [-1, -2, 1_048_577, i64::MAX] {
        assert!(!ref_publish_shape(length, length, 9));
    }
}

#[test]
fn negative_mutation_missing_policy_or_length_guard_is_detectable() {
    let live = Identity {
        session: 1,
        incarnation: 1,
        account: 1,
        policy_revision: 5,
    };
    let stale = Identity {
        policy_revision: 4,
        ..live
    };
    assert!(!ref_match(stale, live));
    let broken_match_that_ignores_revision = |claim: Identity, trusted: Identity| {
        claim.session == trusted.session
            && claim.incarnation == trusted.incarnation
            && claim.account == trusted.account
    };
    assert!(broken_match_that_ignores_revision(stale, live));
    assert!(!ref_publish_shape(4, 3, 1));
    let broken_publish_ignoring_received_length =
        |declared: i64| (0..=1_048_576).contains(&declared);
    assert!(broken_publish_ignoring_received_length(4));
}
