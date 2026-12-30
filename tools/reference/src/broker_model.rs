//! Executable, dependency-free state-machine models for auditing Atto actors.
//! Models are NOT a broker implementation, not network services, and not guest evidence.
//! The Atto counterparts must be tested on a real compiler/runtime before promotion.

use std::collections::{BTreeMap, BTreeSet};

use crate::subject_matches;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryToken {
    pub sequence: u64,
    pub epoch: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    Saturated,
    InvalidCapacity,
    StaleEpoch,
    InvalidAck,
    Overflow,
    QuorumUnavailable,
    Inflight,
    Sealed,
    NoDelivery,
}

/// Explicit ACK model: tracks holes. ACK of a later delivery cannot skip an
/// earlier unacknowledged message, and unsolicited ACK cannot move the floor.
#[cfg_attr(test, derive(Clone))]
pub struct AckLedger {
    next_sequence: u64,
    ack_floor: u64,
    epoch: u64,
    maximum_unsettled: usize,
    pending: BTreeMap<u64, u32>,
    acked_beyond_floor: BTreeSet<u64>,
}

impl AckLedger {
    pub fn new(maximum_unsettled: usize) -> Result<Self, ModelError> {
        if maximum_unsettled == 0 {
            return Err(ModelError::InvalidCapacity);
        }
        Ok(Self {
            next_sequence: 1,
            ack_floor: 0,
            epoch: 1,
            maximum_unsettled,
            pending: BTreeMap::new(),
            acked_beyond_floor: BTreeSet::new(),
        })
    }

    pub fn deliver(&mut self) -> Result<DeliveryToken, ModelError> {
        if self.pending.len() + self.acked_beyond_floor.len() >= self.maximum_unsettled {
            return Err(ModelError::Saturated);
        }
        let sequence = self.next_sequence;
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .ok_or(ModelError::Overflow)?;
        self.pending.insert(sequence, 1);
        Ok(DeliveryToken {
            sequence,
            epoch: self.epoch,
        })
    }

    pub fn redeliver(&mut self, token: &DeliveryToken) -> Result<u32, ModelError> {
        if token.epoch != self.epoch {
            return Err(ModelError::StaleEpoch);
        }
        let attempts = self
            .pending
            .get_mut(&token.sequence)
            .ok_or(ModelError::NoDelivery)?;
        *attempts = attempts.checked_add(1).ok_or(ModelError::Overflow)?;
        Ok(*attempts)
    }

    pub fn acknowledge(&mut self, token: &DeliveryToken) -> Result<u64, ModelError> {
        if token.epoch != self.epoch {
            return Err(ModelError::StaleEpoch);
        }
        if self.pending.remove(&token.sequence).is_none() {
            return Err(ModelError::InvalidAck);
        }
        self.acked_beyond_floor.insert(token.sequence);
        while let Some(next) = self.ack_floor.checked_add(1) {
            if !self.acked_beyond_floor.remove(&next) {
                break;
            }
            self.ack_floor = next;
        }
        Ok(self.ack_floor)
    }

    pub fn advance_epoch(&mut self) -> Result<(), ModelError> {
        self.epoch = self.epoch.checked_add(1).ok_or(ModelError::Overflow)?;
        // Persisted pending deliveries remain pending across restart. Old
        // delivery tokens cannot mutate the new incarnation.
        Ok(())
    }

    pub fn ack_floor(&self) -> u64 {
        self.ack_floor
    }

    pub fn in_flight(&self) -> usize {
        self.pending.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppendTicket {
    pub sequence: u64,
    pub term: u64,
    pub epoch: u64,
}

/// Single-flight ordered append gate. Durability is a trusted internal
/// dependency, not established by these vote counts alone.
pub struct AppendGate {
    replicas: u32,
    next_sequence: u64,
    committed: u64,
    term: u64,
    epoch: u64,
    inflight: Option<AppendTicket>,
    sealed: bool,
}

impl AppendGate {
    pub fn new(replicas: u32) -> Result<Self, ModelError> {
        if replicas == 0 || replicas > 9 || replicas.is_multiple_of(2) {
            return Err(ModelError::InvalidCapacity);
        }
        Ok(Self {
            replicas,
            next_sequence: 1,
            committed: 0,
            term: 1,
            epoch: 1,
            inflight: None,
            sealed: false,
        })
    }

    pub fn reserve(&mut self) -> Result<AppendTicket, ModelError> {
        if self.sealed {
            return Err(ModelError::Sealed);
        }
        if self.inflight.is_some() {
            return Err(ModelError::Inflight);
        }
        let sequence = self.next_sequence;
        self.next_sequence = sequence.checked_add(1).ok_or(ModelError::Overflow)?;
        let ticket = AppendTicket {
            sequence,
            term: self.term,
            epoch: self.epoch,
        };
        self.inflight = Some(ticket.clone());
        Ok(ticket)
    }

    pub fn commit(&mut self, ticket: &AppendTicket, durable_votes: u32) -> Result<u64, ModelError> {
        if self.sealed || ticket.term != self.term || ticket.epoch != self.epoch {
            return Err(ModelError::StaleEpoch);
        }
        if self.inflight.as_ref() != Some(ticket)
            || ticket.sequence != self.committed.checked_add(1).ok_or(ModelError::Overflow)?
        {
            return Err(ModelError::InvalidAck);
        }
        if durable_votes > self.replicas || durable_votes < self.replicas / 2 + 1 {
            return Err(ModelError::QuorumUnavailable);
        }
        self.committed = ticket.sequence;
        self.inflight = None;
        Ok(self.committed)
    }

    pub fn fence(&mut self) -> Result<(), ModelError> {
        // Seal and retire outstanding authority even if the identity counters
        // cannot advance. Publish term and epoch as one checked pair.
        self.sealed = true;
        self.inflight = None;
        let term = self.term.checked_add(1).ok_or(ModelError::Overflow)?;
        let epoch = self.epoch.checked_add(1).ok_or(ModelError::Overflow)?;
        self.term = term;
        self.epoch = epoch;
        // Reconcile on-disk log before becoming writable in another epoch.
        Ok(())
    }

    pub fn committed(&self) -> u64 {
        self.committed
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subscription {
    pub id: u64,
    pub subject: String,
    pub queue: Option<String>,
}

/// Deterministic queue-group routing oracle. Each publication is delivered
/// to every normal subscriber and one matching member per queue group.
pub struct RouterModel {
    subscriptions: BTreeMap<u64, Subscription>,
    group_cursors: BTreeMap<String, usize>,
    maximum_subscriptions: usize,
}

impl RouterModel {
    pub fn new(maximum_subscriptions: usize) -> Self {
        Self {
            subscriptions: BTreeMap::new(),
            group_cursors: BTreeMap::new(),
            maximum_subscriptions,
        }
    }

    pub fn subscribe(&mut self, subscription: Subscription) -> Result<(), ModelError> {
        // Mirror SUB wire admission, including strictly positive SIDs and
        // queue-group names without wildcard/control characters. Otherwise
        // the reference router can report routing for unadmittable clients.
        if subscription.id == 0
            || !crate::valid_subscribe_pattern(&subscription.subject)
            || subscription
                .queue
                .as_ref()
                .is_some_and(|q| !crate::valid_queue_name(q))
        {
            return Err(ModelError::InvalidAck);
        }
        if !self.subscriptions.contains_key(&subscription.id)
            && self.subscriptions.len() >= self.maximum_subscriptions
        {
            return Err(ModelError::Saturated);
        }
        if self.subscriptions.contains_key(&subscription.id) {
            return Err(ModelError::InvalidAck);
        }
        self.subscriptions.insert(subscription.id, subscription);
        Ok(())
    }

    pub fn unsubscribe(&mut self, subscription_id: u64) -> bool {
        let Some(subscription) = self.subscriptions.remove(&subscription_id) else {
            return false;
        };
        // Without this, attacker-controlled queue names can leave a cursor
        // behind after every subscribe / publish / unsubscribe cycle.
        if let Some(group) = subscription.queue {
            if !self
                .subscriptions
                .values()
                .any(|sub| sub.queue.as_deref() == Some(group.as_str()))
            {
                self.group_cursors.remove(&group);
            }
        }
        true
    }

    pub fn recipients(&mut self, subject: &str) -> Vec<u64> {
        if !crate::valid_publish_subject(subject) {
            return Vec::new();
        }
        let mut direct = Vec::new();
        let mut grouped: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for subscription in self.subscriptions.values() {
            if !subject_matches(&subscription.subject, subject) {
                continue;
            }
            if let Some(group) = &subscription.queue {
                grouped
                    .entry(group.clone())
                    .or_default()
                    .push(subscription.id);
            } else {
                direct.push(subscription.id);
            }
        }
        for (group, eligible) in grouped {
            let cursor = self.group_cursors.entry(group).or_insert(0);
            direct.push(eligible[*cursor % eligible.len()]);
            *cursor = cursor.wrapping_add(1);
        }
        direct.sort_unstable();
        direct
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ack_hole_cannot_advance_floor() {
        let mut consumer = AckLedger::new(3).unwrap();
        let one = consumer.deliver().unwrap();
        let two = consumer.deliver().unwrap();
        let three = consumer.deliver().unwrap();
        assert_eq!(consumer.acknowledge(&three), Ok(0));
        assert_eq!(consumer.acknowledge(&two), Ok(0));
        assert_eq!(consumer.acknowledge(&one), Ok(3));
        assert_eq!(consumer.ack_floor(), 3);
        assert_eq!(consumer.in_flight(), 0);
        assert_eq!(consumer.acknowledge(&one), Err(ModelError::InvalidAck));
    }

    #[test]
    fn unsolicited_or_future_ack_is_denied() {
        let mut consumer = AckLedger::new(1).unwrap();
        assert_eq!(
            consumer.acknowledge(&DeliveryToken {
                sequence: 1000,
                epoch: 1,
            }),
            Err(ModelError::InvalidAck)
        );
        let one = consumer.deliver().unwrap();
        assert_eq!(consumer.deliver(), Err(ModelError::Saturated));
        assert_eq!(consumer.acknowledge(&one), Ok(1));
        assert_eq!(consumer.deliver().unwrap().sequence, 2);
    }

    #[test]
    fn redelivery_and_epoch_fencing() {
        let mut consumer = AckLedger::new(2).unwrap();
        let one = consumer.deliver().unwrap();
        assert_eq!(consumer.redeliver(&one), Ok(2));
        consumer.advance_epoch().unwrap();
        assert_eq!(consumer.redeliver(&one), Err(ModelError::StaleEpoch));
        assert_eq!(consumer.acknowledge(&one), Err(ModelError::StaleEpoch));
        let current = DeliveryToken {
            sequence: one.sequence,
            epoch: 2,
        };
        assert_eq!(consumer.redeliver(&current), Ok(3));
        assert_eq!(consumer.acknowledge(&current), Ok(1));
    }

    #[test]
    fn sparse_acks_are_memory_bounded() {
        let mut consumer = AckLedger::new(2).unwrap();
        let _one = consumer.deliver().unwrap();
        let two = consumer.deliver().unwrap();
        assert_eq!(consumer.acknowledge(&two), Ok(0));
        assert_eq!(consumer.deliver(), Err(ModelError::Saturated));
    }

    #[test]
    fn strict_quorum_required_before_commit() {
        let mut group = AppendGate::new(3).unwrap();
        let ticket = group.reserve().unwrap();
        assert_eq!(group.reserve(), Err(ModelError::Inflight));
        assert_eq!(group.commit(&ticket, 1), Err(ModelError::QuorumUnavailable));
        assert_eq!(group.committed(), 0);
        assert_eq!(group.commit(&ticket, 2), Ok(1));
        assert_eq!(group.committed(), 1);
    }

    #[test]
    fn old_leader_cannot_commit_after_fencing() {
        let mut group = AppendGate::new(3).unwrap();
        let ticket = group.reserve().unwrap();
        group.fence().unwrap();
        assert_eq!(group.commit(&ticket, 3), Err(ModelError::StaleEpoch));
        assert_eq!(group.reserve(), Err(ModelError::Sealed));
        assert_eq!(group.committed(), 0);
    }

    #[test]
    fn invalid_replication_factors_fail_closed() {
        assert!(AppendGate::new(0).is_err());
        assert!(AppendGate::new(2).is_err());
        assert!(AppendGate::new(10).is_err());
        assert!(AppendGate::new(1).is_ok());
    }

    #[test]
    fn queue_groups_only_choose_eligible_subscribers() {
        let mut router = RouterModel::new(10);
        for subscription in [
            Subscription {
                id: 1,
                subject: "orders.*".into(),
                queue: None,
            },
            Subscription {
                id: 2,
                subject: "orders.created".into(),
                queue: Some("workers".into()),
            },
            Subscription {
                id: 3,
                subject: "orders.shipped".into(),
                queue: Some("workers".into()),
            },
            Subscription {
                id: 4,
                subject: "orders.>".into(),
                queue: Some("workers".into()),
            },
        ] {
            router.subscribe(subscription).unwrap();
        }
        assert_eq!(router.recipients("orders.created"), vec![1, 2]);
        assert_eq!(router.recipients("orders.created"), vec![1, 4]);
        assert_eq!(router.recipients("orders.shipped"), vec![1, 3]);
        assert!(router.unsubscribe(3));
        assert_eq!(router.recipients("orders.shipped"), vec![1, 4]);
    }

    #[test]
    fn queue_cursor_is_reclaimed_when_last_member_leaves() {
        let mut router = RouterModel::new(3);
        for id in 1..=128 {
            let queue = format!("ephemeral-group-{id}");
            router
                .subscribe(Subscription {
                    id,
                    subject: "events.>".into(),
                    queue: Some(queue),
                })
                .unwrap();
            assert_eq!(router.recipients("events.created"), vec![id]);
            assert_eq!(router.group_cursors.len(), 1);
            assert!(router.unsubscribe(id));
            assert!(router.group_cursors.is_empty());
        }
    }

    #[test]
    fn subscriptions_are_bounded_and_unique() {
        let mut router = RouterModel::new(1);
        let subscription = Subscription {
            id: 1,
            subject: ">".into(),
            queue: None,
        };
        router.subscribe(subscription.clone()).unwrap();
        assert_eq!(router.subscribe(subscription), Err(ModelError::InvalidAck));
        assert_eq!(
            router.subscribe(Subscription {
                id: 2,
                subject: "x".into(),
                queue: None,
            }),
            Err(ModelError::Saturated)
        );
        assert_eq!(router.recipients("x"), vec![1]);
    }
    // Execute the actual Rust ledger against an independent dense-state oracle.
    // The reference uses a single vector of per-sequence statuses, not the
    // ledger's maps/sets or its floor advancement algorithm.
    #[test]
    fn bounded_ack_ledger_refinement_over_reachable_states() {
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
        struct Ref {
            epoch: u64,
            entries: Vec<u32>, // zero = acknowledged, positive = attempts
        }
        #[derive(Clone, Copy)]
        enum Op {
            Deliver,
            Ack(u64, u64),
            Retry(u64, u64),
            Fence,
        }
        fn floor(r: &Ref) -> u64 {
            r.entries.iter().take_while(|&&n| n == 0).count() as u64
        }
        fn check(ledger: &AckLedger, r: &Ref, cap: usize) {
            assert_eq!(ledger.epoch, r.epoch);
            assert_eq!(ledger.next_sequence, r.entries.len() as u64 + 1);
            assert_eq!(ledger.ack_floor(), floor(r));
            assert_eq!(
                ledger.in_flight(),
                r.entries.iter().filter(|&&x| x != 0).count()
            );
            assert_eq!(
                ledger
                    .pending
                    .iter()
                    .map(|(&k, &v)| (k, v))
                    .collect::<Vec<_>>(),
                r.entries
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| **n != 0)
                    .map(|(i, &n)| (i as u64 + 1, n))
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                ledger
                    .acked_beyond_floor
                    .iter()
                    .copied()
                    .collect::<Vec<_>>(),
                r.entries
                    .iter()
                    .enumerate()
                    .filter(|(i, n)| **n == 0 && *i as u64 + 1 > floor(r))
                    .map(|(i, _)| i as u64 + 1)
                    .collect::<Vec<_>>()
            );
            assert!(r.entries.len() - floor(r) as usize <= cap);
        }
        fn apply(ledger: &mut AckLedger, r: &mut Ref, cap: usize, op: Op) {
            let expected: Result<u64, ModelError> = match op {
                Op::Deliver => {
                    if r.entries.len() - floor(r) as usize == cap {
                        Err(ModelError::Saturated)
                    } else {
                        r.entries.push(1);
                        Ok(r.entries.len() as u64)
                    }
                }
                Op::Fence => {
                    r.epoch += 1;
                    Ok(r.epoch)
                }
                Op::Ack(seq, epoch) | Op::Retry(seq, epoch) => {
                    if epoch != r.epoch {
                        Err(ModelError::StaleEpoch)
                    } else if seq == 0
                        || seq as usize > r.entries.len()
                        || r.entries[seq as usize - 1] == 0
                    {
                        Err(if matches!(op, Op::Ack(..)) {
                            ModelError::InvalidAck
                        } else {
                            ModelError::NoDelivery
                        })
                    } else if matches!(op, Op::Ack(..)) {
                        r.entries[seq as usize - 1] = 0;
                        Ok(floor(r))
                    } else {
                        r.entries[seq as usize - 1] += 1;
                        Ok(r.entries[seq as usize - 1] as u64)
                    }
                }
            };
            let actual = match op {
                Op::Deliver => ledger.deliver().map(|t| {
                    assert_eq!(t.epoch, r.epoch);
                    t.sequence
                }),
                Op::Fence => ledger.advance_epoch().map(|()| ledger.epoch),
                Op::Ack(sequence, epoch) => ledger.acknowledge(&DeliveryToken { sequence, epoch }),
                Op::Retry(sequence, epoch) => ledger
                    .redeliver(&DeliveryToken { sequence, epoch })
                    .map(u64::from),
            };
            assert_eq!(actual, expected);
            check(ledger, r, cap);
        }
        let mut transitions = 0;
        let mut states = 0;
        for cap in [1, 2, 3] {
            let initial = Ref {
                epoch: 1,
                entries: vec![],
            };
            let mut seen = BTreeSet::from([initial.clone()]);
            let mut queue =
                std::collections::VecDeque::from([(initial, AckLedger::new(cap).unwrap())]);
            while let Some((r, ledger)) = queue.pop_front() {
                states += 1;
                check(&ledger, &r, cap);
                let mut ops = Vec::new();
                if r.entries.len() < 4 {
                    ops.push(Op::Deliver);
                }
                if r.epoch < 3 {
                    ops.push(Op::Fence);
                }
                for seq in 0..=5 {
                    for epoch in 0..=3 {
                        ops.push(Op::Ack(seq, epoch));
                        // Keep the explored graph finite without omitting invalid retries.
                        if epoch != r.epoch
                            || seq == 0
                            || seq as usize > r.entries.len()
                            || r.entries[seq as usize - 1] < 3
                        {
                            ops.push(Op::Retry(seq, epoch));
                        }
                    }
                }
                for op in ops {
                    let mut next = r.clone();
                    let mut actual = ledger.clone();
                    apply(&mut actual, &mut next, cap, op);
                    transitions += 1;
                    if seen.insert(next.clone()) {
                        queue.push_back((next, actual));
                    }
                }
            }
        }
        assert!(states > 100 && transitions > 5000);
        println!("ACK_LEDGER_REFINEMENT states={states} transitions={transitions}");
    }

    #[test]
    fn append_fence_exhaustion_retires_authority_without_partial_identity() {
        for (term, epoch) in [(u64::MAX, 1), (1, u64::MAX), (u64::MAX, u64::MAX)] {
            let mut gate = AppendGate::new(3).unwrap();
            gate.term = term;
            gate.epoch = epoch;
            let ticket = gate.reserve().unwrap();
            assert_eq!(gate.fence(), Err(ModelError::Overflow));
            assert!(gate.sealed && gate.inflight.is_none());
            assert_eq!((gate.term, gate.epoch), (term, epoch));
            assert_eq!(gate.commit(&ticket, 3), Err(ModelError::StaleEpoch));
            assert_eq!(gate.reserve(), Err(ModelError::Sealed));
            assert_eq!(gate.committed(), 0);
        }
    }

    #[test]
    fn exhausted_ack_counters_fail_without_wrapping_or_mutating_pending() {
        let mut ledger = AckLedger::new(2).unwrap();
        ledger.next_sequence = u64::MAX - 1;
        ledger.ack_floor = u64::MAX - 2;
        let ticket = ledger.deliver().unwrap();
        assert_eq!(ticket.sequence, u64::MAX - 1);
        assert_eq!(ledger.deliver(), Err(ModelError::Overflow));
        assert_eq!(ledger.next_sequence, u64::MAX);
        assert_eq!(ledger.in_flight(), 1);
        *ledger.pending.get_mut(&ticket.sequence).unwrap() = u32::MAX;
        assert_eq!(ledger.redeliver(&ticket), Err(ModelError::Overflow));
        assert_eq!(ledger.pending[&ticket.sequence], u32::MAX);
        ledger.epoch = u64::MAX;
        assert_eq!(ledger.advance_epoch(), Err(ModelError::Overflow));
        assert_eq!(ledger.epoch, u64::MAX);
        assert_eq!(ledger.acknowledge(&ticket), Err(ModelError::StaleEpoch));
        assert_eq!(
            ledger.acknowledge(&DeliveryToken {
                epoch: u64::MAX,
                sequence: ticket.sequence
            }),
            Ok(u64::MAX - 1)
        );
        assert_eq!(ledger.in_flight(), 0);
        assert_eq!(ledger.deliver(), Err(ModelError::Overflow));
    }

    #[test]
    fn bounded_router_refinement_under_subscription_churn() {
        // Three subscription IDs: one direct, two in a single queue.
        // Independent reference: presence bits and an unbounded (within this
        // exploration) count of successful group dispatches.
        let specs = [
            Subscription {
                id: 1,
                subject: "events.*".into(),
                queue: None,
            },
            Subscription {
                id: 2,
                subject: "events.*".into(),
                queue: Some("q".into()),
            },
            Subscription {
                id: 3,
                subject: "events.created".into(),
                queue: Some("q".into()),
            },
        ];
        let mut transitions = 0;
        let mut routed = 0;
        // 9 operations: subscribe/unsubscribe each ID, publish two subjects,
        // and a malformed wildcard publication. Exhaust all length-five histories.
        for history in 0..9usize.pow(5) {
            let mut router = RouterModel::new(2);
            let mut present = [false; 3];
            let mut dispatch = 0usize;
            let mut choice = history;
            for _ in 0..5 {
                let op = choice % 9;
                choice /= 9;
                if op < 3 {
                    let expect = if present[op] {
                        Err(ModelError::InvalidAck)
                    } else if present.iter().filter(|&&p| p).count() == 2 {
                        Err(ModelError::Saturated)
                    } else {
                        present[op] = true;
                        Ok(())
                    };
                    assert_eq!(router.subscribe(specs[op].clone()), expect);
                } else if op < 6 {
                    let idx = op - 3;
                    let expected = present[idx];
                    present[idx] = false;
                    if !present[1] && !present[2] {
                        dispatch = 0;
                    }
                    assert_eq!(router.unsubscribe((idx + 1) as u64), expected);
                } else {
                    let subject = match op {
                        6 => "events.created",
                        7 => "events.updated",
                        _ => "events.*",
                    };
                    let mut expected = Vec::new();
                    if op != 8 {
                        if present[0] {
                            expected.push(1);
                        }
                        let eligible: Vec<u64> = [(present[1], 2), (present[2] && op == 6, 3)]
                            .into_iter()
                            .filter(|(p, _)| *p)
                            .map(|(_, id)| id)
                            .collect();
                        if !eligible.is_empty() {
                            expected.push(eligible[dispatch % eligible.len()]);
                            dispatch += 1;
                            routed += 1;
                        }
                    }
                    assert_eq!(router.recipients(subject), expected, "history {history}");
                }
                assert_eq!(
                    router.subscriptions.len(),
                    present.iter().filter(|&&p| p).count()
                );
                assert!(router.group_cursors.len() <= 1);
                assert_eq!(
                    router.group_cursors.get("q").copied().unwrap_or(0),
                    dispatch
                );
                transitions += 1;
            }
        }
        assert_eq!(transitions, 295245);
        assert!(routed > 0);
        println!(
            "ROUTER_REFINEMENT histories=59049 transitions={transitions} group_dispatches={routed}"
        );
    }
}
