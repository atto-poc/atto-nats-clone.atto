// Independent RUST-ONLY contract oracle for bounded scalar NATS token IDs.
// This does not execute Atto source or establish actor-state/router readiness.
const IDS: [i32; 6] = [-3, -2, -1, 0, 1, 2];

fn canonical(parts: [i32; 3], len: i32) -> bool {
    (1..=3).contains(&len)
        && parts[..len as usize].iter().all(|v| *v != 0)
        && parts[len as usize..].iter().all(|v| *v == 0)
}

fn fast_match(p: [i32; 3], plen: i32, s: [i32; 3], slen: i32) -> bool {
    if !(1..=3).contains(&plen) || !(1..=3).contains(&slen) {
        return false;
    }
    if (plen < 2 && (p[1] != 0 || p[2] != 0))
        || (plen < 3 && p[2] != 0)
        || (slen < 2 && (s[1] != 0 || s[2] != 0))
        || (slen < 3 && s[2] != 0)
    {
        return false;
    }
    if s[0] <= 0 || (slen > 1 && s[1] <= 0) || (slen > 2 && s[2] <= 0) {
        return false;
    }
    if p[0] == -2 {
        return plen == 1 && slen >= 1;
    }
    if p[0] == 0 || p[0] < -2 || (p[0] != -1 && p[0] != s[0]) {
        return false;
    }
    if plen == 1 {
        return slen == 1;
    }
    if p[1] == -2 {
        return plen == 2 && slen > 1;
    }
    if p[1] == 0 || p[1] < -2 || (p[1] != -1 && p[1] != s[1]) || slen < 2 {
        return false;
    }
    if plen == 2 {
        return slen == 2;
    }
    if p[2] == -2 {
        return slen > 2;
    }
    if p[2] == 0 || p[2] < -2 || (p[2] != -1 && p[2] != s[2]) {
        return false;
    }
    slen == 3
}

fn spec_match(p: [i32; 3], plen: i32, s: [i32; 3], slen: i32) -> bool {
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
