//! Executable reference MODEL for sealed actor ingress/fencing invariants.
//! This is not the Atto router, a runtime capability implementation, or
//! evidence that compiler-owned state loans or actor arenas execute.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionError {
    Unauthorized,
    Stale,
    Sealed,
    DuplicateSid,
    Quota,
    InvalidSid,
    Exhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupervisorControl {
    router_incarnation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionPermit {
    session_id: u64,
    generation: u64,
    router_incarnation: u64,
}

#[derive(Debug)]
pub struct RouterAdmission {
    incarnation: u64,
    generation: u64,
    next_session_id: u64,
    subscription_limit: usize,
    sealed: bool,
    active_sessions: BTreeSet<u64>,
    subscriptions: BTreeSet<(u64, u64)>,
    routed_messages: u64,
    // This is deliberately not a network client or actor heap.
    session_generation: BTreeMap<u64, u64>,
}

impl RouterAdmission {
    pub fn new(
        incarnation: u64,
        subscription_limit: usize,
    ) -> Result<(Self, SupervisorControl), AdmissionError> {
        if incarnation == 0 || subscription_limit == 0 {
            return Err(AdmissionError::Unauthorized);
        }
        Ok((
            Self {
                incarnation,
                generation: 1,
                next_session_id: 0,
                subscription_limit,
                sealed: false,
                active_sessions: BTreeSet::new(),
                subscriptions: BTreeSet::new(),
                routed_messages: 0,
                session_generation: BTreeMap::new(),
            },
            SupervisorControl {
                router_incarnation: incarnation,
            },
        ))
    }

    fn check_control(&self, control: &SupervisorControl) -> Result<(), AdmissionError> {
        if control.router_incarnation != self.incarnation {
            return Err(AdmissionError::Unauthorized);
        }
        Ok(())
    }

    fn check_session(&self, permit: &SessionPermit) -> Result<(), AdmissionError> {
        if self.sealed {
            return Err(AdmissionError::Sealed);
        }
        if permit.router_incarnation != self.incarnation
            || permit.generation != self.generation
            || !self.active_sessions.contains(&permit.session_id)
            || self.session_generation.get(&permit.session_id) != Some(&permit.generation)
        {
            return Err(AdmissionError::Stale);
        }
        Ok(())
    }

    /// Only the trusted listener/supervisor gets this control in a real
    /// runtime. This Rust model is NOT an unforgeable production capability.
    pub fn admit_session(
        &mut self,
        control: &SupervisorControl,
    ) -> Result<SessionPermit, AdmissionError> {
        self.check_control(control)?;
        if self.sealed {
            return Err(AdmissionError::Sealed);
        }
        let next = self
            .next_session_id
            .checked_add(1)
            .ok_or(AdmissionError::Exhausted)?;
        self.next_session_id = next;
        self.active_sessions.insert(next);
        self.session_generation.insert(next, self.generation);
        Ok(SessionPermit {
            session_id: next,
            generation: self.generation,
            router_incarnation: self.incarnation,
        })
    }

    pub fn subscribe(&mut self, permit: &SessionPermit, sid: u64) -> Result<(), AdmissionError> {
        self.check_session(permit)?;
        if sid == 0 {
            return Err(AdmissionError::InvalidSid);
        }
        let key = (permit.session_id, sid);
        if self.subscriptions.contains(&key) {
            return Err(AdmissionError::DuplicateSid);
        }
        if self.subscriptions.len() >= self.subscription_limit {
            return Err(AdmissionError::Quota);
        }
        self.subscriptions.insert(key);
        Ok(())
    }

    pub fn unsubscribe(
        &mut self,
        permit: &SessionPermit,
        sid: u64,
    ) -> Result<bool, AdmissionError> {
        self.check_session(permit)?;
        Ok(self.subscriptions.remove(&(permit.session_id, sid)))
    }

    /// Fences all SIDs for the disconnected session, including when it
    /// owned multiple subject patterns.
    pub fn disconnect(&mut self, permit: &SessionPermit) -> Result<usize, AdmissionError> {
        self.check_session(permit)?;
        self.active_sessions.remove(&permit.session_id);
        self.session_generation.remove(&permit.session_id);
        let before = self.subscriptions.len();
        self.subscriptions
            .retain(|(id, _)| *id != permit.session_id);
        Ok(before - self.subscriptions.len())
    }

    pub fn record_route(&mut self, permit: &SessionPermit) -> Result<u64, AdmissionError> {
        self.check_session(permit)?;
        self.routed_messages = self
            .routed_messages
            .checked_add(1)
            .ok_or(AdmissionError::Exhausted)?;
        Ok(self.routed_messages)
    }

    pub fn advance_generation(
        &mut self,
        control: &SupervisorControl,
    ) -> Result<u64, AdmissionError> {
        self.check_control(control)?;
        if self.sealed {
            return Err(AdmissionError::Sealed);
        }
        let Some(next) = self.generation.checked_add(1) else {
            // Fail permanently rather than reusing epoch zero.
            self.seal_internal();
            return Err(AdmissionError::Exhausted);
        };
        self.generation = next;
        self.active_sessions.clear();
        self.session_generation.clear();
        self.subscriptions.clear();
        Ok(next)
    }

    pub fn seal(&mut self, control: &SupervisorControl) -> Result<(), AdmissionError> {
        self.check_control(control)?;
        self.seal_internal();
        Ok(())
    }

    fn seal_internal(&mut self) {
        self.sealed = true;
        self.active_sessions.clear();
        self.session_generation.clear();
        self.subscriptions.clear();
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn subscriptions(&self) -> usize {
        self.subscriptions.len()
    }

    pub fn is_sealed(&self) -> bool {
        self.sealed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_duplicate_and_sid_zero_are_fail_closed() {
        let (mut router, root) = RouterAdmission::new(77, 2).unwrap();
        let one = router.admit_session(&root).unwrap();
        let two = router.admit_session(&root).unwrap();
        assert_eq!(router.subscribe(&one, 0), Err(AdmissionError::InvalidSid));
        router.subscribe(&one, 5).unwrap();
        assert_eq!(router.subscribe(&one, 5), Err(AdmissionError::DuplicateSid));
        router.subscribe(&two, 5).unwrap();
        assert_eq!(router.subscribe(&two, 6), Err(AdmissionError::Quota));
        assert_eq!(router.subscriptions(), 2);
        assert_eq!(router.unsubscribe(&one, 5), Ok(true));
        router.subscribe(&two, 6).unwrap();
        assert_eq!(router.subscriptions(), 2);
    }

    #[test]
    fn disconnect_retires_every_sid_and_rejects_replay() {
        let (mut router, root) = RouterAdmission::new(7, 5).unwrap();
        let first = router.admit_session(&root).unwrap();
        router.subscribe(&first, 10).unwrap();
        router.subscribe(&first, 11).unwrap();
        assert_eq!(router.disconnect(&first), Ok(2));
        assert_eq!(router.subscriptions(), 0);
        assert_eq!(router.disconnect(&first), Err(AdmissionError::Stale));
        assert_eq!(router.subscribe(&first, 10), Err(AdmissionError::Stale));
        let second = router.admit_session(&root).unwrap();
        assert_ne!(first.session_id, second.session_id);
        router.subscribe(&second, 10).unwrap();
    }

    #[test]
    fn generation_fences_old_session_and_old_subscriptions() {
        let (mut router, root) = RouterAdmission::new(11, 4).unwrap();
        let old = router.admit_session(&root).unwrap();
        router.subscribe(&old, 5).unwrap();
        assert_eq!(router.advance_generation(&root), Ok(2));
        assert_eq!(router.subscriptions(), 0);
        assert_eq!(router.record_route(&old), Err(AdmissionError::Stale));
        assert_eq!(router.unsubscribe(&old, 5), Err(AdmissionError::Stale));
        let fresh = router.admit_session(&root).unwrap();
        router.subscribe(&fresh, 5).unwrap();
        assert_eq!(router.record_route(&fresh), Ok(1));
    }

    #[test]
    fn supervisor_control_cannot_cross_router_incarnations() {
        let (mut a, a_root) = RouterAdmission::new(1, 4).unwrap();
        let (mut b, b_root) = RouterAdmission::new(2, 4).unwrap();
        assert_eq!(
            b.advance_generation(&a_root),
            Err(AdmissionError::Unauthorized)
        );
        assert_eq!(a.admit_session(&b_root), Err(AdmissionError::Unauthorized));
        assert_eq!(b.seal(&a_root), Err(AdmissionError::Unauthorized));
        assert_eq!(b.generation(), 1);
        assert!(!b.is_sealed());
        a.seal(&a_root).unwrap();
        assert!(a.is_sealed());
    }

    #[test]
    fn sealed_router_cannot_reopen_or_mutate() {
        let (mut router, root) = RouterAdmission::new(9, 2).unwrap();
        let session = router.admit_session(&root).unwrap();
        router.subscribe(&session, 1).unwrap();
        router.seal(&root).unwrap();
        assert_eq!(router.subscriptions(), 0);
        assert_eq!(router.subscribe(&session, 2), Err(AdmissionError::Sealed));
        assert_eq!(router.record_route(&session), Err(AdmissionError::Sealed));
        assert_eq!(router.admit_session(&root), Err(AdmissionError::Sealed));
        assert_eq!(
            router.advance_generation(&root),
            Err(AdmissionError::Sealed)
        );
    }

    #[test]
    fn overflow_seals_before_epoch_or_route_counter_wrap() {
        let (mut router, root) = RouterAdmission::new(13, 1).unwrap();
        router.generation = u64::MAX;
        assert_eq!(
            router.advance_generation(&root),
            Err(AdmissionError::Exhausted)
        );
        assert!(router.is_sealed());
        assert_eq!(router.generation(), u64::MAX);
        let (mut routes, route_root) = RouterAdmission::new(14, 1).unwrap();
        let session = routes.admit_session(&route_root).unwrap();
        routes.routed_messages = u64::MAX;
        assert_eq!(
            routes.record_route(&session),
            Err(AdmissionError::Exhausted)
        );
        assert_eq!(routes.routed_messages, u64::MAX);
    }
}
