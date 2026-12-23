// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unreachable_pub,
    reason = "shared integration-test support uses public fixtures and assertion panics"
)]

#[path = "lns_multi_repair/batch_backend.rs"]
mod batch_backend;
#[path = "named_selector_evidence.rs"]
mod named_selector_evidence;
#[path = "normalized_score.rs"]
mod normalized_score_fixture;
pub use batch_backend::BatchBackend;
#[path = "lns_multi_repair/problem.rs"]
mod problem;
use named_selector_evidence::{named_attempt, take_named_ordinal};
use normalized_score_fixture::normalized_score;
pub use problem::MultiRepairProblem;

use constraint_solver_core::{
    CpAssignment, EntityId, LnsIterationReport, Neighborhood, NeighborhoodSelector,
    RepairAssignment, RepairCandidate, RepairCandidateEvaluation, RepairEvidence, RepairSource,
    TabuKey,
};

use crate::lns_memory_support::{FOCUS, move_key};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgressEvent {
    Feedback(u64),
    Completed {
        iteration: u64,
        live_focus: i64,
        reported_score: i64,
        origin: constraint_solver_core::LnsReturnedStateOrigin,
    },
    SearchEnded {
        completed: u64,
        live_focus: i64,
        reported_score: i64,
        origin: constraint_solver_core::LnsReturnedStateOrigin,
    },
    TerminalRestored(i64),
}

pub type ProgressLog = Rc<RefCell<Vec<ProgressEvent>>>;

#[derive(Clone, Debug)]
pub struct NamedSelector {
    names: Vec<&'static str>,
    next_index: usize,
    next_evidence_ordinal: u64,
    phase_projection_calls: Rc<Cell<usize>>,
    progress: Option<ProgressLog>,
}

impl NamedSelector {
    pub fn new(names: Vec<&'static str>) -> Self {
        Self {
            names,
            next_index: 0,
            next_evidence_ordinal: 0,
            phase_projection_calls: Rc::new(Cell::new(0)),
            progress: None,
        }
    }

    pub fn with_progress(mut self, progress: ProgressLog) -> Self {
        self.progress = Some(progress);
        self
    }

    pub const fn test_state(&self) -> (usize, u64) {
        (self.next_index, self.next_evidence_ordinal)
    }

    pub fn phase_projection_calls(&self) -> usize {
        self.phase_projection_calls.get()
    }
}

impl NeighborhoodSelector<MultiRepairProblem> for NamedSelector {
    fn feedback(&mut self, feedback: &constraint_solver_core::NeighborhoodFeedback) {
        if let Some(events) = &self.progress {
            events
                .borrow_mut()
                .push(ProgressEvent::Feedback(feedback.iteration));
        }
    }

    fn selector_id(&self) -> &str {
        "multi-repair-selector"
    }

    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        let name = *self.names.get(self.next_index)?;
        self.next_index += 1;
        Some(Neighborhood::new(name, vec![EntityId::from(FOCUS)]))
    }

    fn exploration_sweep(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
        rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        Some(
            (0..rounds)
                .flat_map(|_| self.names.iter().copied())
                .map(|name| Neighborhood::new(name, vec![EntityId::from(FOCUS)]))
                .collect(),
        )
    }
}

impl constraint_solver_core::DecisionEvidenceBoundedSelector<MultiRepairProblem> for NamedSelector {
    fn decision_evidence_proposal_bound(
        &self,
        _options: &constraint_solver_core::LnsOptions,
    ) -> Result<
        constraint_solver_core::ProposalRealizationBound,
        constraint_solver_core::ProposalRealizationBoundError,
    > {
        Ok(constraint_solver_core::ProposalRealizationBound {
            max_realized_proposals: 1_000_000,
            max_operator_visits: 1_000_000,
        })
    }

    fn select_with_decision_evidence(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
    ) -> Result<
        constraint_solver_core::OperatorSelectionAttemptResult,
        constraint_solver_core::OperatorSelectionTranscriptError,
    > {
        let ordinal = take_named_ordinal(&mut self.next_evidence_ordinal)?;
        let neighborhood = self.select(problem, iteration, seed);
        let attempt = named_attempt(
            ordinal,
            constraint_solver_core::OperatorSelectionVisitKind::Selected,
            None,
            0,
            neighborhood
                .as_ref()
                .map_or("selector:exhausted", |value| value.name.as_str()),
            neighborhood.as_ref(),
        );
        Ok(constraint_solver_core::OperatorSelectionAttemptResult {
            neighborhood,
            transcript: constraint_solver_core::OperatorSelectionTranscript {
                selection_ordinal: ordinal,
                attempts: vec![attempt],
            },
            policy_error: None,
        })
    }

    fn exploration_sweep_with_decision_evidence(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Result<
        constraint_solver_core::OperatorSelectionSweepResult,
        constraint_solver_core::OperatorSelectionTranscriptError,
    > {
        let ordinal = take_named_ordinal(&mut self.next_evidence_ordinal)?;
        let neighborhoods = self
            .exploration_sweep(problem, iteration, seed, rounds)
            .unwrap_or_default();
        let width = self.names.len().max(1);
        let attempts = neighborhoods
            .iter()
            .enumerate()
            .map(|(index, neighborhood)| {
                named_attempt(
                    ordinal,
                    constraint_solver_core::OperatorSelectionVisitKind::Sweep,
                    Some(u64::try_from(index.div_euclid(width)).unwrap_or(u64::MAX)),
                    index.rem_euclid(width),
                    &neighborhood.name,
                    Some(neighborhood),
                )
            })
            .collect();
        Ok(constraint_solver_core::OperatorSelectionSweepResult {
            neighborhoods,
            transcript: constraint_solver_core::OperatorSelectionTranscript {
                selection_ordinal: ordinal,
                attempts,
            },
        })
    }
}

impl constraint_solver_core::LnsPhaseRootActionDomain for NamedSelector {
    fn phase_root_configured_actions(
        &self,
    ) -> Option<Vec<constraint_solver_core::LnsOperatorAction>> {
        self.phase_projection_calls
            .set(self.phase_projection_calls.get() + 1);
        Some(
            self.names
                .iter()
                .map(|name| {
                    constraint_solver_core::LnsOperatorAction::new(
                        *name,
                        constraint_solver_core::DestroyOperatorKind::domain(*name),
                    )
                })
                .collect(),
        )
    }
}

#[derive(Clone, Debug)]
pub struct CandidateSpec {
    id: &'static str,
    value: i64,
    estimate: i64,
    fingerprint: Option<&'static str>,
}

impl CandidateSpec {
    pub const fn new(id: &'static str, value: i64, estimate: i64) -> Self {
        Self {
            id,
            value,
            estimate,
            fingerprint: None,
        }
    }

    pub const fn with_fingerprint(mut self, fingerprint: &'static str) -> Self {
        self.fingerprint = Some(fingerprint);
        self
    }

    pub(super) fn candidate(self) -> RepairCandidate {
        let mut source = RepairSource::new("test-batch-source");
        if let Some(fingerprint) = self.fingerprint {
            source = source.with_fingerprint(fingerprint);
        }
        RepairCandidate::new(
            self.id,
            source,
            RepairAssignment::FiniteDomain(focus_assignment(self.value)),
        )
        .with_score_estimate(Some(normalized_score(self.estimate, 0).score))
        .with_evidence(vec![RepairEvidence::backend_diagnostic(format!(
            "candidate:{}",
            self.id
        ))])
    }
}

pub fn value_tabu_key(value: i64) -> TabuKey {
    move_key(value)
}

pub fn evaluation<'report>(
    iteration: &'report LnsIterationReport,
    candidate_id: &str,
) -> &'report RepairCandidateEvaluation {
    let Some(evaluation) = iteration
        .candidate_evaluations
        .iter()
        .find(|evaluation| evaluation.candidate_id.as_str() == candidate_id)
    else {
        panic!("candidate evaluation should be present");
    };
    evaluation
}

fn focus_assignment(value: i64) -> CpAssignment {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(FOCUS), value);
    assignment
}

/// Wraps a refinement registry with an empty pre-LNS registry for the operators front door.
pub fn empty_pre_lns_registries(
    refinement: constraint_solver_core::ProposalRefinerRegistry<MultiRepairProblem>,
) -> constraint_solver_core::OperatorLifecycleRegistries<MultiRepairProblem> {
    constraint_solver_core::OperatorLifecycleRegistries::new(
        constraint_solver_core::PreLnsRegistry::new(Vec::new()).expect("empty pre-LNS registry"),
        refinement,
    )
}
