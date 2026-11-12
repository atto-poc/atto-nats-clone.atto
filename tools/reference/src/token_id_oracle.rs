//! Rust-only mirror of the bounded Atto scalar matcher. No broker/runtime authority.
//! Used to check source algorithms and measure Rust reference performance, NOT
//! to route or authorize production NATS messages. Source of truth is Atto.
pub fn matches(p: [i64; 3], plen: i64, s: [i64; 3], slen: i64) -> bool {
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

