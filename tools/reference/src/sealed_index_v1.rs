//! Independent reference model for a two-slot, actor-owned Atto index.
//! This Rust crate is NEVER the broker and MUST NOT route network payloads.
//! A candidate match is not an authenticated delivery authorization.
use crate::{subject_matches, valid_publish_subject, valid_subscribe_pattern};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    session: u64,
    connection_generation: u64,
    sid: String,
    filter: String,
}

/// Only an observational candidate, not a transferable send capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub session: u64,
    pub connection_generation: u64,
    pub sid: String,
}

#[derive(Default)]
pub struct TwoSlotIndex {
    slots: [Option<Entry>; 2],
    generation: u64,
    sealed: bool,
}

impl TwoSlotIndex {
    pub fn new() -> Self {
        Self {
            generation: 1,
            ..Self::default()
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn count(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn insert_checked(
        &mut self,
        session: u64,
        connection_generation: u64,
        sid: &str,
        filter: &str,
        expected_generation: u64,
    ) -> bool {
        if self.sealed
            || self.generation != expected_generation
            || session == 0
            || connection_generation == 0
            || sid.is_empty()
            || sid.len() > 64
            || !sid.bytes().all(|byte| byte.is_ascii_alphanumeric())
            || filter.len() > 1024
            || !valid_subscribe_pattern(filter)
            || self.slots.iter().flatten().any(|existing| {
                existing.session == session
                    && existing.connection_generation == connection_generation
                    && existing.sid == sid
            })
        {
            return false;
        }

        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(Entry {
                session,
                connection_generation,
                sid: sid.into(),
                filter: filter.into(),
            });
            true
        } else {
            false
        }
    }

    pub fn remove_checked(
        &mut self,
        session: u64,
        connection_generation: u64,
        sid: &str,
        expected_generation: u64,
    ) -> bool {
        if self.sealed || self.generation != expected_generation {
            return false;
        }
        if let Some(slot) = self.slots.iter_mut().find(|slot| {
            slot.as_ref().is_some_and(|entry| {
                entry.session == session
                    && entry.connection_generation == connection_generation
                    && entry.sid == sid
            })
        }) {
            *slot = None;
            true
        } else {
            false
        }
    }

    pub fn disconnect_checked(
        &mut self,
        session: u64,
        connection_generation: u64,
        expected_generation: u64,
    ) -> usize {
        if self.sealed || self.generation != expected_generation {
            return 0;
        }
        let mut removed = 0;
        for slot in &mut self.slots {
            if slot.as_ref().is_some_and(|entry| {
                entry.session == session && entry.connection_generation == connection_generation
            }) {
                *slot = None;
                removed += 1;
            }
        }
        removed
    }

    /// Snapshot candidates; they MUST be reauthorized at admission/delivery.
    pub fn candidates(&self, subject: &str, expected_generation: u64) -> Vec<Candidate> {
        if self.sealed
            || self.generation != expected_generation
            || !valid_publish_subject(subject)
        {
            return Vec::new();
        }
        self.slots
            .iter()
            .flatten()
            .filter(|entry| subject_matches(&entry.filter, subject))
            .map(|entry| Candidate {
                session: entry.session,
                connection_generation: entry.connection_generation,
                sid: entry.sid.clone(),
            })
            .collect()
    }

    pub fn retire_checked(&mut self, expected_generation: u64) -> bool {
        if self.sealed || self.generation != expected_generation {
            return false;
        }
        let Some(next_generation) = self.generation.checked_add(1) else {
            return false;
        };
        self.slots = [None, None];
        self.generation = next_generation;
        self.sealed = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled() -> TwoSlotIndex {
        let mut index = TwoSlotIndex::new();
        assert!(index.insert_checked(11, 2, "A1", "orders.*", 1));
        assert!(index.insert_checked(22, 3, "B1", "orders.>", 1));
        index
    }

    #[test]
    fn permits_two_independent_sessions_and_wildcard_candidates() {
        let index = filled();
        assert_eq!(index.count(), 2);
        let candidates = index.candidates("orders.created", 1);
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].session, 11);
        assert_eq!(candidates[1].session, 22);
        assert_eq!(index.candidates("orders", 1), Vec::new());
    }

    #[test]
    fn enforces_capacity_without_evicting_old_subscriptions() {
        let mut index = filled();
        assert!(!index.insert_checked(33, 1, "C1", "orders.*", 1));
        assert_eq!(index.count(), 2);
        assert_eq!(index.candidates("orders.created", 1).len(), 2);
        assert!(index.remove_checked(11, 2, "A1", 1));
        assert!(index.insert_checked(33, 1, "C1", "orders.*", 1));
        assert_eq!(index.count(), 2);
    }

    #[test]
    fn enforces_sid_uniqueness_within_same_connection() {
        let mut index = TwoSlotIndex::new();
        assert!(index.insert_checked(11, 2, "A1", "orders.a", 1));
        assert!(!index.insert_checked(11, 2, "A1", "orders.b", 1));
        assert!(index.insert_checked(22, 2, "A1", "orders.b", 1));
        assert_eq!(index.count(), 2);
    }

    #[test]
    fn reject_stale_router_generation_for_all_mutations() {
        let mut index = filled();
        assert!(!index.insert_checked(33, 1, "C1", "foo", 0));
        assert!(!index.remove_checked(11, 2, "A1", 0));
        assert_eq!(index.disconnect_checked(22, 3, 0), 0);
        assert!(!index.retire_checked(0));
        assert!(index.candidates("orders.created", 0).is_empty());
        assert_eq!(index.count(), 2);
    }

    #[test]
    fn reject_stale_connection_generation_and_cross_session_unsub() {
        let mut index = filled();
        assert!(!index.remove_checked(11, 3, "A1", 1));
        assert!(!index.remove_checked(22, 3, "A1", 1));
        assert_eq!(index.disconnect_checked(11, 3, 1), 0);
        assert_eq!(index.count(), 2);
        assert_eq!(index.disconnect_checked(11, 2, 1), 1);
        assert_eq!(index.count(), 1);
        assert_eq!(index.disconnect_checked(11, 2, 1), 0);
    }

    #[test]
    fn disconnect_retires_only_target_connection_incarnation() {
        let mut index = TwoSlotIndex::new();
        assert!(index.insert_checked(11, 1, "A1", "orders.a", 1));
        assert!(index.insert_checked(11, 2, "A2", "orders.b", 1));
        assert_eq!(index.disconnect_checked(11, 1, 1), 1);
        assert_eq!(index.candidates("orders.b", 1)[0].sid, "A2");
        assert!(!index.remove_checked(11, 1, "A2", 1));
        assert_eq!(index.count(), 1);
    }

    #[test]
    fn stale_or_malformed_subjects_and_sids_fail_closed() {
        let mut index = TwoSlotIndex::new();
        for (sid, filter) in [
            ("", "orders.*"),
            ("A-1", "orders.*"),
            ("A 1", "orders.*"),
            ("A1", "orders.>.bad"),
            ("A1", "orders..bad"),
            ("A1", "orders.x*"),
        ] {
            assert!(!index.insert_checked(11, 1, sid, filter, 1));
        }
        assert!(!index.insert_checked(0, 1, "A1", "foo", 1));
        assert!(!index.insert_checked(11, 0, "A1", "foo", 1));
        assert!(!index.insert_checked(11, 1, &"A".repeat(65), "foo", 1));
        assert_eq!(index.count(), 0);
    }

    #[test]
    fn retiring_wipes_slots_and_permanently_fences_old_requests() {
        let mut index = filled();
        assert!(index.retire_checked(1));
        assert_eq!(index.generation(), 2);
        assert_eq!(index.count(), 0);
        assert!(!index.insert_checked(11, 2, "A1", "foo", 2));
        assert!(!index.remove_checked(11, 2, "A1", 2));
        assert_eq!(index.disconnect_checked(11, 2, 2), 0);
        assert!(!index.retire_checked(2));
        assert!(index.candidates("orders.created", 2).is_empty());
    }

    #[test]
    fn candidate_is_not_a_post_unsubscribe_delivery_ticket() {
        let mut index = filled();
        let snapshot = index.candidates("orders.created", 1);
        assert_eq!(snapshot.len(), 2);
        assert!(index.remove_checked(11, 2, "A1", 1));
        let fresh = index.candidates("orders.created", 1);
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].session, 22);
        // A stale snapshot still exists; it must NOT be trusted to enqueue.
        assert_eq!(snapshot.len(), 2);
    }
}
