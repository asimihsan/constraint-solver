// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared reversible problem and its domain-observation controls.

use super::{FOCUS, normalized_score, value_tabu_key};
use crate::lns_memory_support::fingerprint_for_value;
use constraint_solver_core::{
    EntityId, LnsProblem, Neighborhood, RepairAssignment, StateFingerprint, TabuKey,
};
use std::cell::{Cell, RefCell};

#[derive(Clone, Debug)]
#[expect(
    clippy::partial_pub_fields,
    reason = "side-effect counter is assertion-only while scenario controls stay directly configurable"
)]
pub struct MultiRepairProblem {
    pub focus: i64,
    pub value_tabu_keys: bool,
    pub focus_as_soft_score: bool,
    pub fingerprints: bool,
    pub restore_error: Option<constraint_solver_core::LnsStateRestoreError>,
    pub restore_offset: i64,
    pub restore_offsets: Vec<i64>,
    pub unavailable_snapshot_at: Option<i64>,
    pub invalid_score_at: Option<i64>,
    restore_steps:
        std::collections::VecDeque<Result<i64, constraint_solver_core::LnsStateRestoreError>>,
    pub fingerprint_override: Option<&'static str>,
    pub restore_fingerprint_overrides: Vec<Option<&'static str>>,
    pub applied_values: Vec<i64>,
    pub undo_values: Vec<i64>,
    domain_observation_calls: Cell<usize>,
    fingerprint_observation_calls: Cell<usize>,
    score_observed_values: RefCell<Vec<i64>>,
    pub undo_offset: i64,
    progress: Option<super::ProgressLog>,
    pub application_callbacks: Option<
        Vec<(
            constraint_solver_core::ProposalApplicationRole,
            constraint_solver_core::LnsProposalOriginToken,
        )>,
    >,
}

impl MultiRepairProblem {
    pub fn with_progress(mut self, progress: super::ProgressLog) -> Self {
        self.progress = Some(progress);
        self
    }

    pub const fn new(focus: i64) -> Self {
        Self {
            focus,
            value_tabu_keys: false,
            focus_as_soft_score: false,
            fingerprints: false,
            restore_error: None,
            restore_offset: 0,
            restore_offsets: Vec::new(),
            unavailable_snapshot_at: None,
            invalid_score_at: None,
            restore_steps: std::collections::VecDeque::new(),
            fingerprint_override: None,
            restore_fingerprint_overrides: Vec::new(),
            applied_values: Vec::new(),
            undo_values: Vec::new(),
            domain_observation_calls: Cell::new(0),
            fingerprint_observation_calls: Cell::new(0),
            score_observed_values: RefCell::new(Vec::new()),
            undo_offset: 0,
            progress: None,
            application_callbacks: None,
        }
    }

    pub const fn with_value_tabu_keys(mut self) -> Self {
        self.value_tabu_keys = true;
        self
    }

    pub fn test_mutation_state(&self) -> (i64, Vec<i64>, Vec<i64>, usize) {
        (
            self.focus,
            self.applied_values.clone(),
            self.undo_values.clone(),
            self.domain_observation_calls.get(),
        )
    }

    pub const fn with_soft_focus_score(mut self) -> Self {
        self.focus_as_soft_score = true;
        self
    }

    pub const fn with_fingerprints(mut self) -> Self {
        self.fingerprints = true;
        self
    }

    pub fn with_application_recorder(mut self) -> Self {
        self.application_callbacks = Some(Vec::new());
        self
    }

    pub fn application_callbacks(
        &self,
    ) -> &[(
        constraint_solver_core::ProposalApplicationRole,
        constraint_solver_core::LnsProposalOriginToken,
    )] {
        self.application_callbacks.as_deref().unwrap_or_default()
    }

    pub fn score_observed_values(&self) -> Vec<i64> {
        self.score_observed_values.borrow().clone()
    }

    pub const fn domain_observation_calls(&self) -> usize {
        self.domain_observation_calls.get()
    }

    pub const fn fingerprint_observation_calls(&self) -> usize {
        self.fingerprint_observation_calls.get()
    }

    pub fn with_restore_steps(
        mut self,
        steps: impl IntoIterator<Item = Result<i64, constraint_solver_core::LnsStateRestoreError>>,
    ) -> Self {
        self.restore_steps = steps.into_iter().collect();
        self
    }

    pub fn with_restore_offsets(mut self, offsets: Vec<i64>) -> Self {
        self.restore_offsets = offsets;
        self
    }

    pub fn with_restore_fingerprint_overrides(
        mut self,
        overrides: Vec<Option<&'static str>>,
    ) -> Self {
        self.restore_fingerprint_overrides = overrides;
        self
    }
}

impl LnsProblem for MultiRepairProblem {
    type RepairUndo = i64;
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        "multi-repair"
    }

    fn observe_search(&self, observation: constraint_solver_core::LnsSearchObservation<'_>) {
        use super::ProgressEvent;
        use constraint_solver_core::LnsSearchObservation;
        let Some(events) = &self.progress else { return };
        let event = match observation {
            LnsSearchObservation::CompletedIteration {
                iteration,
                current_origin,
                current_score,
            } => ProgressEvent::Completed {
                iteration: iteration.iteration,
                live_focus: self.focus,
                reported_score: current_score.score.values()[0],
                origin: current_origin.clone(),
            },
            LnsSearchObservation::BeforeTerminalRestore {
                completed_iterations,
                current_origin,
                current_score,
                ..
            } => ProgressEvent::SearchEnded {
                completed: completed_iterations,
                live_focus: self.focus,
                reported_score: current_score.score.values()[0],
                origin: current_origin.clone(),
            },
        };
        events.borrow_mut().push(event);
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        self.score_observed_values.borrow_mut().push(self.focus);
        self.domain_observation_calls
            .set(self.domain_observation_calls.get() + 1);
        let mut report = if self.focus_as_soft_score {
            normalized_score(0, self.focus.abs())
        } else {
            normalized_score(self.focus.abs(), 0)
        };
        if self.invalid_score_at == Some(self.focus) {
            report.status = constraint_solver_core::EvaluationStatus::ModelInfeasible;
        }
        report
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        if let Some(callbacks) = &mut self.application_callbacks {
            let constraint_solver_core::ProposalApplicationOrigin::Lns(origin) = context.origin
            else {
                panic!("ordinary LNS fixture received a pre-LNS application");
            };
            callbacks.push((context.role, origin.clone()));
        }
        let assignment = context.assignment;
        let undo = self.focus;
        let RepairAssignment::FiniteDomain(finite_assignment) = assignment else {
            return undo;
        };
        if let Some(value) = finite_assignment.get(FOCUS) {
            self.focus = value;
            self.applied_values.push(value);
        }
        undo
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.undo_values.push(self.focus);
        self.focus = undo.saturating_add(self.undo_offset);
    }

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        self.domain_observation_calls
            .set(self.domain_observation_calls.get() + 1);
        (self.unavailable_snapshot_at != Some(self.focus)).then_some(self.focus)
    }

    fn retained_snapshot_bytes(&self, _snapshot: &Self::StateSnapshot) -> Option<u64> {
        Some(8)
    }

    fn restore_state(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), constraint_solver_core::LnsStateRestoreError> {
        if let Some(error) = self.restore_error {
            return Err(error);
        }
        let offset = if let Some(step) = self.restore_steps.pop_front() {
            step?
        } else if self.restore_offsets.is_empty() {
            self.restore_offset
        } else {
            self.restore_offsets.remove(0)
        };
        self.focus = snapshot.saturating_add(offset);
        if !self.restore_fingerprint_overrides.is_empty() {
            self.fingerprint_override = self.restore_fingerprint_overrides.remove(0);
        }
        Ok(())
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        self.domain_observation_calls
            .set(self.domain_observation_calls.get() + 1);
        self.fingerprint_observation_calls
            .set(self.fingerprint_observation_calls.get() + 1);
        self.fingerprints.then(|| {
            self.fingerprint_override
                .map_or_else(|| fingerprint_for_value(self.focus), StateFingerprint::from)
        })
    }

    fn pre_lns_assignment_scope(&self) -> constraint_solver_core::PreLnsScopeOutcome {
        match constraint_solver_core::PreLnsAssignmentScope::new(vec![EntityId::from(FOCUS)]) {
            Ok(scope) => constraint_solver_core::PreLnsScopeOutcome::Eligible(scope),
            Err(error) => constraint_solver_core::PreLnsScopeOutcome::Failed {
                code: error.to_string(),
            },
        }
    }

    fn archive_diversity_key(&self) -> Option<constraint_solver_core::LnsArchiveDiversityKey> {
        self.domain_observation_calls
            .set(self.domain_observation_calls.get() + 1);
        None
    }

    fn repair_tabu_keys(
        &self,
        _neighborhood: &Neighborhood,
        assignment: &RepairAssignment,
    ) -> Vec<TabuKey> {
        if !self.value_tabu_keys {
            return Vec::new();
        }
        assignment
            .focus_value()
            .map(value_tabu_key)
            .into_iter()
            .collect()
    }
}

trait FocusAssignment {
    fn focus_value(&self) -> Option<i64>;
}

impl FocusAssignment for RepairAssignment {
    fn focus_value(&self) -> Option<i64> {
        let Self::FiniteDomain(assignment) = self else {
            return None;
        };
        assignment.get(FOCUS)
    }
}
