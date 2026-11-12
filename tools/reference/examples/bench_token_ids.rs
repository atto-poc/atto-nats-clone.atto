//! Synthetic, reproducible RUST-REFERENCE-ONLY subject-candidate microbenchmark.
//! Never report these timings as AttoLang, broker, or wire PUB/SUB throughput.
use atto_nats_reference::{subject_matches, token_id_oracle::matches};
use std::hint::black_box;
use std::time::Instant;

struct Case {
    pattern: String,
    subject: String,
    p: [i64; 3],
    plen: i64,
    s: [i64; 3],
    slen: i64,
}

fn corpus(subscribers: usize) -> Vec<Case> {
    (0..subscribers)
        .map(|i| {
            let token = 10_000 + i as i64;
            let (pattern, p, plen) = match i % 8 {
                0 => (format!("orders.item{i}.eu"), [11, token, 15], 3),
                1 => ("orders.*.eu".into(), [11, -1, 15], 3),
                2 => ("orders.>".into(), [11, -2, 0], 2),
                3 => (">".into(), [-2, 0, 0], 1),
                4 => (format!("payments.item{i}.eu"), [12, token, 15], 3),
                5 => (format!("orders.item{i}.us"), [11, token, 16], 3),
                6 => (format!("orders.item{i}"), [11, token, 0], 2),
                _ => ("orders.*.us".into(), [11, -1, 16], 3),
            };
            Case {
                pattern,
                subject: format!("orders.item{i}.eu"),
                p,
                plen,
                s: [11, token, 15],
                slen: 3,
            }
        })
        .collect()
}

fn measure<F: Fn(&Case) -> bool>(cases: &[Case], expected_per_scan: u64, op: F) -> f64 {
    const TRIALS: usize = 5;
    const TARGET_COMPARISONS: usize = 250_000;
    let passes = TARGET_COMPARISONS.div_ceil(cases.len()).max(4);
    let comparisons = (passes * cases.len()) as f64;
    let mut ns_per_candidate = [0.0_f64; TRIALS];
    for (trial, slot) in ns_per_candidate.iter_mut().enumerate() {
        // Cycle the input ordering between trials to temper tiny-cache effects.
        let offset = (trial * 17) % cases.len();
        let started = Instant::now();
        let mut hits = 0_u64;
        for _ in 0..passes {
            for i in 0..cases.len() {
                let case = black_box(&cases[(i + offset) % cases.len()]);
                hits += u64::from(black_box(op(case)));
            }
        }
        *slot = started.elapsed().as_nanos() as f64 / comparisons;
        assert_eq!(hits, expected_per_scan * passes as u64);
        black_box(hits);
    }
    ns_per_candidate.sort_by(f64::total_cmp);
    ns_per_candidate[TRIALS / 2]
}

fn main() {
    println!("EVIDENCE_SCOPE=RUST_REFERENCE_ONLY_NOT_ATTO_COMPILER_OR_BROKER");
    println!(
        "HOST_PLATFORM={}-{}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!("RUST_BENCH_INPUT=precomputed_prevalidated_exact_star_gt_and_miss");
    println!("SUBSCRIBERS,STRING_VALIDATION_NS_PER_CANDIDATE,SCALAR_CACHED_NS_PER_CANDIDATE,RUST_ONLY_RATIO,EXPECTED_MATCHES_PER_SCAN");
    for subscribers in [1, 8, 64, 1024] {
        let cases = corpus(subscribers);
        let expected = cases
            .iter()
            .filter(|c| {
                let baseline = subject_matches(&c.pattern, &c.subject);
                let cached = matches(c.p, c.plen, c.s, c.slen);
                assert_eq!(
                    baseline, cached,
                    "semantic mismatch p={} s={}",
                    c.pattern, c.subject
                );
                baseline
            })
            .count() as u64;
        let string_ns = measure(&cases, expected, |c| {
            subject_matches(&c.pattern, &c.subject)
        });
        let scalar_ns = measure(&cases, expected, |c| matches(c.p, c.plen, c.s, c.slen));
        println!(
            "{subscribers},{string_ns:.2},{scalar_ns:.2},{:.2},{expected}",
            string_ns / scalar_ns
        );
    }
    println!("COMPARISON_EXCLUDES_INGRESS_VALIDATION_INTERNING_AUTH_ACL_ENQUEUE_IO=true");
    println!("ATTO_COMPILER_EXECUTED=false");
    println!("ATTO_NATIVE_PERF_MEASURED=false");
    println!("ATTO_BROKER_THROUGHPUT_MEASURED=false");
}
