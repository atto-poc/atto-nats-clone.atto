// Independent RUST-ONLY contract oracle for bounded scalar NATS token IDs.
// This does not execute Atto source or establish actor-state/router readiness.
use atto_nats_reference::token_id_oracle::matches as fast_match;

const IDS: [i64; 6] = [-3, -2, -1, 0, 1, 2];

fn canonical(parts: [i64; 3], len: i64) -> bool {
    (1..=3).contains(&len)
        && parts[..len as usize].iter().all(|v| *v != 0)
        && parts[len as usize..].iter().all(|v| *v == 0)
}

fn spec_match(p: [i64; 3], plen: i64, s: [i64; 3], slen: i64) -> bool {
    if !canonical(p, plen) || !canonical(s, slen) {
        return false;
    }
    let n = plen as usize;
    let m = slen as usize;
    if !s[..m].iter().all(|v| *v > 0) {
        return false;
    }
    for (i, pattern) in p[..n].iter().enumerate() {
        match *pattern {
            -2 => return i + 1 == n && i < m, // terminal > requires remaining token
            -1 if i < m => {}                 // * consumes one positive token
            literal if literal > 0 && i < m && literal == s[i] => {}
            _ => return false,
        }
    }
    n == m
}

#[test]
fn exhaustive_fixed_three_token_contract_against_independent_spec() {
    let mut cases = 0u64;
    for &p0 in &IDS {
        for &p1 in &IDS {
            for &p2 in &IDS {
                for &s0 in &IDS {
                    for &s1 in &IDS {
                        for &s2 in &IDS {
                            for plen in 0..=4 {
                                for slen in 0..=4 {
                                    let p = [p0, p1, p2];
                                    let s = [s0, s1, s2];
                                    assert_eq!(
                                        fast_match(p, plen, s, slen),
                                        spec_match(p, plen, s, slen),
                                        "p={p:?} plen={plen} s={s:?} slen={slen}"
                                    );
                                    cases += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 1_166_400);
}

#[test]
fn wildcard_semantics_and_noncanonical_padding() {
    assert!(fast_match([-2, 0, 0], 1, [7, 0, 0], 1));
    assert!(fast_match([7, -2, 0], 2, [7, 8, 0], 2));
    assert!(!fast_match([7, -2, 0], 2, [7, 0, 0], 1));
    assert!(fast_match([7, -1, 9], 3, [7, 8, 9], 3));
    assert!(!fast_match([7, 8, 0], 1, [7, 0, 0], 1));
    assert!(!fast_match([7, 0, 0], 1, [7, 8, 0], 1));
    assert!(!fast_match([7, 0, -2], 1, [7, 0, 0], 1));
}

#[test]
fn boundary_and_reproducible_adversarial_identity_cases() {
    const VALUES: [i64; 10] = [i64::MIN, -1000, -3, -2, -1, 0, 1, 2, 1_000_000, i64::MAX];
    let mut seed: u64 = 0x5ead_1234_9fed_cafe;
    for _ in 0..200_000 {
        let mut pick = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            VALUES[(seed >> 32) as usize % VALUES.len()]
        };
        let p = [pick(), pick(), pick()];
        let s = [pick(), pick(), pick()];
        let plen = pick().rem_euclid(6);
        let slen = pick().rem_euclid(6);
        assert_eq!(
            fast_match(p, plen, s, slen),
            spec_match(p, plen, s, slen),
            "p={p:?} plen={plen} s={s:?} slen={slen}"
        );
    }
}

#[test]
fn negative_mutation_receipt_inactive_slot_smuggling() {
    // An old matcher without canonical-padding enforcement incorrectly
    // treated this malformed pattern as a valid exact one-token match.
    let malformed = [101, 202, 0];
    let subject = [101, 0, 0];
    assert!(!spec_match(malformed, 1, subject, 1));
    assert!(!fast_match(malformed, 1, subject, 1));
    // A deliberately mutated implementation (ignore inactive slots) fails.
    let unsafe_mutant_accepts = malformed[0] == subject[0];
    assert!(unsafe_mutant_accepts);
    assert_ne!(fast_match(malformed, 1, subject, 1), unsafe_mutant_accepts);
}
