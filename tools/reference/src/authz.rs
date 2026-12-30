//! Account-scoped NATS subject authorization specification.
//! This is a Rust test model, not a guest server or authentication implementation.
//! All authorization MUST be rechecked when a message is actually routed.

use std::sync::Arc;

use crate::{subject_matches, valid_publish_subject, valid_subscribe_pattern};

const MAX_RULES: usize = 128;
const MAX_SUBJECT_BYTES: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    InvalidRule,
    InvalidSubject,
    TooManyRules,
    Denied,
    StaleLease,
    RevisionExhausted,
}

#[derive(Debug, Clone)]
pub struct RuleSet {
    allow: Vec<String>,
    deny: Vec<String>,
}

impl RuleSet {
    /// Empty allow-list means deny-all. Negative rules always win.
    pub fn new(allow: &[&str], deny: &[&str]) -> Result<Self, PolicyError> {
        if allow.len().saturating_add(deny.len()) > MAX_RULES {
            return Err(PolicyError::TooManyRules);
        }
        for pattern in allow.iter().chain(deny.iter()) {
            if pattern.len() > MAX_SUBJECT_BYTES || !valid_subscribe_pattern(pattern) {
                return Err(PolicyError::InvalidRule);
            }
        }
        Ok(Self {
            allow: allow.iter().map(|s| (*s).to_owned()).collect(),
            deny: deny.iter().map(|s| (*s).to_owned()).collect(),
        })
    }

    fn allows_concrete_subject(&self, subject: &str) -> bool {
        self.allow.iter().any(|p| subject_matches(p, subject))
            && !self.deny.iter().any(|p| subject_matches(p, subject))
    }

    fn allows_subscription_filter(&self, filter: &str) -> bool {
        if filter.len() > MAX_SUBJECT_BYTES || !valid_subscribe_pattern(filter) {
            return false;
        }
        // A wildcard filter needs an explicit matching allow rule. A
        // narrower concrete subscription can be covered by a wildcard allow.
        // The delivery gate below MUST still enforce the concrete subject,
        // because a broad allow may have narrower exclusions.
        if filter.contains('*') || filter.contains('>') {
            self.allow.iter().any(|p| p == filter) && !self.deny.iter().any(|p| p == filter)
        } else {
            self.allows_concrete_subject(filter)
        }
    }
}

/// Not a transferable wire capability. Its private fields prevent accidental
/// construction by callers of the model. Runtime must also fence identity.
#[derive(Clone, Debug)]
pub struct SubscriptionLease {
    filter: String,
    incarnation: Arc<()>,
    account: u64,
    revision: u64,
}

impl PartialEq for SubscriptionLease {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.incarnation, &other.incarnation)
            && self.account == other.account
            && self.revision == other.revision
            && self.filter == other.filter
    }
}
impl Eq for SubscriptionLease {}

/// Publish rights and subscribe/delivery rights are deliberately separate.
pub struct SubjectPolicy {
    incarnation: Arc<()>,
    account: u64,
    revision: u64,
    publish: RuleSet,
    subscribe: RuleSet,
}

impl SubjectPolicy {
    pub fn new(account: u64, publish: RuleSet, subscribe: RuleSet) -> Self {
        Self {
            incarnation: Arc::new(()),
            account,
            revision: 1,
            publish,
            subscribe,
        }
    }

    pub fn authorize_publish(&self, subject: &str) -> Result<(), PolicyError> {
        if subject.len() > MAX_SUBJECT_BYTES || !valid_publish_subject(subject) {
            return Err(PolicyError::InvalidSubject);
        }
        if !self.publish.allows_concrete_subject(subject) {
            return Err(PolicyError::Denied);
        }
        Ok(())
    }

    pub fn subscribe(&self, filter: &str) -> Result<SubscriptionLease, PolicyError> {
        if filter.len() > MAX_SUBJECT_BYTES || !valid_subscribe_pattern(filter) {
            return Err(PolicyError::InvalidSubject);
        }
        if !self.subscribe.allows_subscription_filter(filter) {
            return Err(PolicyError::Denied);
        }
        Ok(SubscriptionLease {
            filter: filter.to_owned(),
            incarnation: Arc::clone(&self.incarnation),
            account: self.account,
            revision: self.revision,
        })
    }

    /// Rechecks a concrete subject at each delivery. Never authorize an entire
    /// wildcard filter just once and then route unauthorized messages through.
    pub fn authorize_delivery(
        &self,
        lease: &SubscriptionLease,
        concrete_subject: &str,
    ) -> Result<(), PolicyError> {
        if !Arc::ptr_eq(&lease.incarnation, &self.incarnation)
            || lease.account != self.account
            || lease.revision != self.revision
        {
            return Err(PolicyError::StaleLease);
        }
        if concrete_subject.len() > MAX_SUBJECT_BYTES || !valid_publish_subject(concrete_subject) {
            return Err(PolicyError::InvalidSubject);
        }
        if !subject_matches(&lease.filter, concrete_subject)
            || !self.subscribe.allows_concrete_subject(concrete_subject)
        {
            return Err(PolicyError::Denied);
        }
        Ok(())
    }

    /// No partially applied policy revisions. Revoke all preexisting leases
    /// on any rule replacement, even when subjects happen to remain allowed.
    pub fn replace(&mut self, publish: RuleSet, subscribe: RuleSet) -> Result<(), PolicyError> {
        let next = self
            .revision
            .checked_add(1)
            .ok_or(PolicyError::RevisionExhausted)?;
        self.publish = publish;
        self.subscribe = subscribe;
        self.revision = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(allow: &[&str], deny: &[&str]) -> RuleSet {
        RuleSet::new(allow, deny).unwrap()
    }

    #[test]
    fn both_directions_are_default_deny() {
        let policy = SubjectPolicy::new(7, rules(&[], &[]), rules(&[], &[]));
        assert_eq!(
            policy.authorize_publish("orders.new"),
            Err(PolicyError::Denied)
        );
        assert_eq!(policy.subscribe("orders.new"), Err(PolicyError::Denied));
    }

    #[test]
    fn publish_and_subscribe_rights_are_distinct() {
        let policy = SubjectPolicy::new(
            7,
            rules(&["orders.>"], &["orders.secret"]),
            rules(&["receipts.*"], &[]),
        );
        assert!(policy.authorize_publish("orders.new").is_ok());
        assert_eq!(
            policy.authorize_publish("orders.secret"),
            Err(PolicyError::Denied)
        );
        assert_eq!(policy.subscribe("orders.new"), Err(PolicyError::Denied));
        assert!(policy.subscribe("receipts.*").is_ok());
    }

    #[test]
    fn exclusions_are_rechecked_per_delivered_message() {
        let policy = SubjectPolicy::new(
            7,
            rules(&[], &[]),
            rules(&["orders.>"], &["orders.private.>"]),
        );
        let lease = policy.subscribe("orders.>").unwrap();
        assert!(policy.authorize_delivery(&lease, "orders.created").is_ok());
        assert_eq!(
            policy.authorize_delivery(&lease, "orders.private.payment"),
            Err(PolicyError::Denied)
        );
        assert_eq!(
            policy.authorize_delivery(&lease, "payments.created"),
            Err(PolicyError::Denied)
        );
    }

    #[test]
    fn revocation_invalidates_cached_subscriptions() {
        let mut policy =
            SubjectPolicy::new(7, rules(&["events.>"], &[]), rules(&["events.>"], &[]));
        let old = policy.subscribe("events.>").unwrap();
        policy
            .replace(rules(&[], &[]), rules(&["events.>"], &["events.secret"]))
            .unwrap();
        assert_eq!(
            policy.authorize_delivery(&old, "events.public"),
            Err(PolicyError::StaleLease)
        );
        let fresh = policy.subscribe("events.>").unwrap();
        assert!(policy.authorize_delivery(&fresh, "events.public").is_ok());
        assert_eq!(
            policy.authorize_delivery(&fresh, "events.secret"),
            Err(PolicyError::Denied)
        );
        assert_eq!(
            policy.authorize_publish("events.public"),
            Err(PolicyError::Denied)
        );
    }

    #[test]
    fn leases_cannot_cross_account_boundaries() {
        let read = rules(&["events.*"], &[]);
        let a = SubjectPolicy::new(7, rules(&[], &[]), read.clone());
        let b = SubjectPolicy::new(8, rules(&[], &[]), read);
        let lease = a.subscribe("events.*").unwrap();
        assert_eq!(
            b.authorize_delivery(&lease, "events.public"),
            Err(PolicyError::StaleLease)
        );
    }

    #[test]
    fn narrow_subscriptions_under_broad_allow_are_safe() {
        let policy = SubjectPolicy::new(7, rules(&[], &[]), rules(&["orders.>"], &[]));
        assert!(policy.subscribe("orders.created").is_ok());
        assert_eq!(policy.subscribe("orders.*"), Err(PolicyError::Denied));
        assert_eq!(
            policy.subscribe("orders.>.other"),
            Err(PolicyError::InvalidSubject)
        );
    }

    #[test]
    fn rejects_invalid_rules_and_bounded_rule_exhaustion() {
        assert_eq!(
            RuleSet::new(&["a..b"], &[]).unwrap_err(),
            PolicyError::InvalidRule
        );
        assert_eq!(
            RuleSet::new(&["foo\nbar"], &[]).unwrap_err(),
            PolicyError::InvalidRule
        );
        let too_many = vec!["a"; MAX_RULES + 1];
        assert_eq!(
            RuleSet::new(&too_many, &[]).unwrap_err(),
            PolicyError::TooManyRules
        );
    }

    #[test]
    fn malformed_publish_and_delivery_subjects_do_not_pass() {
        let policy = SubjectPolicy::new(7, rules(&[">"], &[]), rules(&[">"], &[]));
        let lease = policy.subscribe(">").unwrap();
        for bad in ["x..y", "x.*", "x.>", "x\0", "", "x\n"] {
            assert_eq!(
                policy.authorize_publish(bad),
                Err(PolicyError::InvalidSubject)
            );
            assert_eq!(
                policy.authorize_delivery(&lease, bad),
                Err(PolicyError::InvalidSubject)
            );
        }
    }

    #[test]
    fn denied_wildcard_filter_cannot_bypass_specific_rule() {
        let policy = SubjectPolicy::new(7, rules(&[], &[]), rules(&[">"], &["finance.payroll"]));
        let lease = policy.subscribe(">").unwrap();
        assert!(policy.authorize_delivery(&lease, "finance.public").is_ok());
        assert_eq!(
            policy.authorize_delivery(&lease, "finance.payroll"),
            Err(PolicyError::Denied)
        );
    }
    #[test]
    fn fresh_policy_same_account_and_revision_cannot_reuse_retired_lease() {
        let read = rules(&["events.>"], &[]);
        let old = {
            let p = SubjectPolicy::new(7, rules(&[], &[]), read.clone());
            let lease = p.subscribe("events.>").unwrap();
            assert!(p.authorize_delivery(&lease, "events.public").is_ok());
            lease
        };
        let p = SubjectPolicy::new(7, rules(&[], &[]), read);
        let fresh = p.subscribe("events.>").unwrap();
        assert_ne!(old, fresh);
        assert_eq!(fresh, fresh.clone());
        assert_eq!(
            p.authorize_delivery(&old, "events.public"),
            Err(PolicyError::StaleLease)
        );
        assert!(p.authorize_delivery(&fresh, "events.public").is_ok());
    }
}
