use atto_nats_reference::broker_model::{ModelError, RouterModel, Subscription};

fn sub(id: u64, pattern: &str, group: Option<&str>) -> Subscription {
    Subscription {
        id,
        subject: pattern.to_string(),
        queue: group.map(str::to_string),
    }
}

#[test]
fn model_admission_matches_wire_sid_and_queue_group_guards() {
    let mut router = RouterModel::new(2);
    for malformed in [
        sub(0, "orders.created", None),
        sub(1, "orders.created", Some("")),
        sub(1, "orders.created", Some("foo*")),
        sub(1, "orders.created", Some("foo>")),
        sub(1, "orders.created", Some("foo\nbar")),
        sub(1, "orders.created", Some("foo bar")),
        sub(1, "orders..created", Some("workers")),
    ] {
        assert_eq!(router.subscribe(malformed), Err(ModelError::InvalidAck));
        assert!(router.recipients("orders.created").is_empty());
    }
    router
        .subscribe(sub(1, "orders.*", Some("workers")))
        .unwrap();
    router.subscribe(sub(2, "orders.created", None)).unwrap();
    assert_eq!(router.recipients("orders.created"), vec![1, 2]);
    assert_eq!(
        router.subscribe(sub(3, "orders.created", None)),
        Err(ModelError::Saturated)
    );
    assert_eq!(
        router.subscribe(sub(2, "orders.created", None)),
        Err(ModelError::InvalidAck)
    );
}

#[test]
fn rejecting_bad_subscription_does_not_mutate_existing_queue_group() {
    let mut router = RouterModel::new(2);
    router.subscribe(sub(1, "jobs.*", Some("workers"))).unwrap();
    assert_eq!(
        router.subscribe(sub(2, "jobs.*", Some("bad>group"))),
        Err(ModelError::InvalidAck)
    );
    assert_eq!(router.recipients("jobs.ready"), vec![1]);
    assert!(router.unsubscribe(1));
    assert!(!router.unsubscribe(1));
    assert!(router.recipients("jobs.ready").is_empty());
    router.subscribe(sub(2, "jobs.*", Some("workers"))).unwrap();
    assert_eq!(router.recipients("jobs.ready"), vec![2]);
}
