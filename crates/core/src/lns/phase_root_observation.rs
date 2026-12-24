// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Opt-in, behavior-neutral observations of LNS exploration roots.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    EvaluatedScore, LnsOperatorAction, LnsOperatorActionValidationError,
    OperatorSelectionTranscript, StateFingerprint,
};

/// Failed closed before an opt-in phase-root observation run starts.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PhaseRootObservationError {
    /// The selector cannot expose its exact configured action registration.
    #[error("phase-root observation requires an exact selector action projection")]
    ActionProjectionUnavailable,
    /// A configured action ordinal could not be represented canonically.
    #[error("phase-root observation action ordinal overflow")]
    ActionOrdinalOverflow,
    /// A configured action has a malformed complete identity.
    #[error(transparent)]
    InvalidAction(#[from] LnsOperatorActionValidationError),
}

/// Exact startup or archive-restart root exposed to an offline projector.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsPhaseRootContext {
    /// Startup or archive-restart phase kind.
    pub phase_kind: crate::LnsExplorationPhaseKind,
    /// Solver-owned occurrence ordinal for this phase kind.
    pub phase_instance_ordinal: u64,
    /// Outer LNS iteration at which the phase starts.
    pub outer_iteration: u64,
    /// Authoritative score at the captured root.
    pub root_score: EvaluatedScore,
    /// Authoritative fingerprint at the captured root.
    pub root_fingerprint: StateFingerprint,
}

/// One configured action in authoritative selector registration order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LnsPhaseRootActionEntry {
    /// Dense zero-based ordinal in selector registration order.
    pub canonical_ordinal: u64,
    /// Complete configured action, before eligibility or selection.
    pub action: LnsOperatorAction,
}

impl LnsPhaseRootActionEntry {
    /// Builds one entry from a complete configured action.
    #[must_use]
    pub const fn new(canonical_ordinal: u64, action: LnsOperatorAction) -> Self {
        Self {
            canonical_ordinal,
            action,
        }
    }
}

/// Creates dense entries in the selector's authoritative registration order.
pub(super) fn configured_action_entries(
    actions: Vec<LnsOperatorAction>,
) -> Result<Vec<LnsPhaseRootActionEntry>, PhaseRootObservationError> {
    actions
        .into_iter()
        .enumerate()
        .map(|(position, action)| {
            action.validate()?;
            let ordinal = u64::try_from(position)
                .map_err(|_conversion_error| PhaseRootObservationError::ActionOrdinalOverflow)?;
            Ok(LnsPhaseRootActionEntry::new(ordinal, action))
        })
        .collect::<Result<Vec<_>, _>>()
}

/// Receives one immutable phase-root observation before any root child runs.
pub trait LnsPhaseRootObserver<P: ?Sized> {
    /// Observes a startup/restart root and the complete configured action domain.
    fn on_phase_root(
        &mut self,
        problem: &P,
        context: &LnsPhaseRootContext,
        actions: &[LnsPhaseRootActionEntry],
    );

    /// Observes the configured repeat plan before any root sweep invocation.
    ///
    /// The default forwards the existing root observation.
    fn on_phase_root_plan(
        &mut self,
        problem: &P,
        context: &LnsPhaseRootContext,
        actions: &[LnsPhaseRootActionEntry],
        _repeat_count: u32,
    ) {
        self.on_phase_root(problem, context, actions);
    }

    /// Observes the validated root sweep transcript before any repair probe.
    ///
    /// Called only when decision evidence is enabled. The transcript includes
    /// invocations that produced no neighborhood.
    fn on_phase_root_sweep(
        &mut self,
        _context: &LnsPhaseRootContext,
        _transcript: &OperatorSelectionTranscript,
    ) {
    }
}

/// Supplies the exact configured action registration for phase-root observers.
///
/// This projection is immutable and pre-RNG. Returning `None` makes the opt-in
/// frontdoor fail before solver work rather than fabricating an action domain.
pub trait LnsPhaseRootActionDomain {
    /// Returns complete actions in authoritative selector registration order.
    fn phase_root_configured_actions(&self) -> Option<Vec<LnsOperatorAction>>;
}

impl<P> LnsPhaseRootActionDomain for crate::LnsOperatorSelector<P> {
    fn phase_root_configured_actions(&self) -> Option<Vec<LnsOperatorAction>> {
        Some(self.configured_predecision_actions())
    }
}

/// Private pairing of an observer with its preflighted configured action domain.
pub(super) struct PhaseRootObservationRuntime<'observer, 'actions, P: ?Sized> {
    observer: &'observer mut dyn LnsPhaseRootObserver<P>,
    configured_actions: &'actions [LnsPhaseRootActionEntry],
}

impl<'observer, 'actions, P: ?Sized> PhaseRootObservationRuntime<'observer, 'actions, P> {
    pub(super) const fn new(
        observer: &'observer mut dyn LnsPhaseRootObserver<P>,
        configured_actions: &'actions [LnsPhaseRootActionEntry],
    ) -> Self {
        Self {
            observer,
            configured_actions,
        }
    }

    pub(super) fn observe_plan(
        &mut self,
        problem: &P,
        context: &LnsPhaseRootContext,
        repeat_count: u32,
    ) {
        self.observer
            .on_phase_root_plan(problem, context, self.configured_actions, repeat_count);
    }

    pub(super) fn observe_sweep(
        &mut self,
        context: &LnsPhaseRootContext,
        transcript: &OperatorSelectionTranscript,
    ) {
        self.observer.on_phase_root_sweep(context, transcript);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DestroyOperatorKind;

    fn action(id: &str) -> LnsOperatorAction {
        LnsOperatorAction::new(id, DestroyOperatorKind::domain(format!("family:{id}")))
    }

    #[test]
    fn entries_are_dense_and_retain_complete_typed_actions() {
        let entries = configured_action_entries(vec![action("a"), action("b")]).unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.canonical_ordinal)
                .collect::<Vec<_>>(),
            [0, 1]
        );
        let mut changed = action("a");
        changed.repair_config_id = crate::RepairConfigId::from("repair-config:changed");
        let changed_entry = LnsPhaseRootActionEntry::new(0, changed);
        assert_eq!(entries[0].action, action("a"));
        assert_ne!(entries[0].action, changed_entry.action);
    }

    #[test]
    fn retired_digest_field_is_rejected_instead_of_ignored() {
        let retired = serde_json::json!({
            "canonical_ordinal": 0_u64,
            "action": action("a"),
            "configuration_key": {
                "version": "constraint-solver/lns-phase-root-action-key/v1",
                "digest": vec![0_u8; 32]
            }
        });
        let _error = serde_json::from_value::<LnsPhaseRootActionEntry>(retired)
            .expect_err("retired digest field must be rejected");
    }
}
