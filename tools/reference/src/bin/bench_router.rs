//! Deterministic model-only throughput baseline, NOT a TCP/Atto benchmark.
//! Workload: 256 direct and 256 queue-group subscribers, 5-token subject.
//! Both Rust and Java references must produce the same checksum.
use atto_nats_reference::broker_model::{RouterModel, Subscription};
use std::time::Instant;

fn make_router() -> RouterModel {
    let mut router = RouterModel::new(512);
    for id in 1..=512 {
        router
            .subscribe(Subscription {
                id,
                subject: "events.orders.created".into(),
                queue: (id > 256).then(|| "workers".into()),
            })
            .expect("valid subscription");
    }
    router
}
fn execute(router: &mut RouterModel, iterations: usize) -> (u64, u64) {
    let mut checksum = 0xcbf29ce484222325_u64;
    let mut deliveries = 0_u64;
    for _ in 0..iterations {
        let recipients = router.recipients("events.orders.created");
        assert_eq!(
            recipients.len(),
            257,
            "missing delivery or queue group duplicate"
        );
        deliveries += recipients.len() as u64;
        for id in recipients {
            checksum ^= id;
            checksum = checksum.wrapping_mul(0x100000001b3);
        }
    }
    (deliveries, checksum)
}
fn main() {
    let count = std::env::args()
        .nth(1)
        .map(|s| s.parse::<usize>().expect("iterations"))
        .unwrap_or(5_000);
    assert!(
        (1..=100_000).contains(&count),
        "iterations must be in 1..=100000"
    );
    execute(&mut make_router(), 2_000);
    let start = Instant::now();
    let (deliveries, checksum) = execute(&mut make_router(), count);
    let elapsed = start.elapsed().as_nanos();
    println!("LANG=rust SCOPE=ROUTER_MODEL_ONLY MESSAGES={count} DELIVERIES={deliveries} CHECKSUM={checksum} ELAPSED_NS={elapsed} ATTO_GUEST=NOT_EXECUTED");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_fixture_checksum_is_repeatable_and_queue_balanced() {
        let expected = execute(&mut make_router(), 513);
        assert_eq!(expected, execute(&mut make_router(), 513));
        assert_eq!(expected.0, 513 * 257);
    }
}
