// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Domain-facing proposal application context.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    CpSolveBudget, EvaluatedScore, LnsArchiveDiversityKey, LnsProposalOriginToken,
    RepairAssignment, RepairEvidence, StateFingerprint, TabuKey, problem::ViolationSummary,
    repair::RepairSubproblem,
};

use super::{
    FailureExplanation, LnsRepairBuildFailure, LnsRepairStatus, LnsStateRestoreError, Neighborhood,
    extract_subproblem,
};

/// Why the LNS shell is applying a proposal to the domain.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProposalApplicationRole {
    /// The reversible first application used to evaluate and score a proposal.
    PreLnsTrial,
    /// Selected seed improvement before ordinary LNS initialization.
    PreLnsSelected,
    /// The later application of the selected proposal that advances current state.
    LnsTrial,
    /// The later application of the selected LNS proposal.
    LnsSelected,
}

/// Exact solver-owned origin of an assignment application.
#[derive(Clone, Copy, Debug)]
pub enum ProposalApplicationOrigin<'origin> {
    /// Candidate produced by one pre-LNS heuristic visit.
    PreLns(&'origin crate::PreLnsCandidateOrigin),
    /// Ordinary LNS proposal occurrence.
    Lns(&'origin LnsProposalOriginToken),
}

/// Borrowed solver-owned context for one synchronous domain application.
///
/// A selected proposal is applied once as [`ProposalApplicationRole::LnsTrial`]
/// and later once as [`ProposalApplicationRole::LnsSelected`], with the same exact
/// origin. Trajectory commits and snapshot restoration are not proposal applications.
#[derive(Clone, Copy, Debug)]
pub struct ProposalApplicationContext<'application> {
    /// Assignment to apply synchronously.
    pub assignment: &'application RepairAssignment,
    /// Exact solver-owned proposal occurrence.
    pub origin: ProposalApplicationOrigin<'application>,
    /// Semantic role of this application.
    pub role: ProposalApplicationRole,
}

/// Invalid cross-family origin/application-role pairing.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error("proposal application origin is incompatible with role {role:?}")]
pub struct ProposalApplicationContextError {
    /// Rejected semantic role.
    pub role: ProposalApplicationRole,
}

impl ProposalApplicationContext<'_> {
    /// Rejects every cross-family origin/role combination.
    pub const fn validate(&self) -> Result<(), ProposalApplicationContextError> {
        let valid = matches!(
            (self.origin, self.role),
            (
                ProposalApplicationOrigin::PreLns(_),
                ProposalApplicationRole::PreLnsTrial | ProposalApplicationRole::PreLnsSelected
            ) | (
                ProposalApplicationOrigin::Lns(_),
                ProposalApplicationRole::LnsTrial | ProposalApplicationRole::LnsSelected
            )
        );
        if valid {
            Ok(())
        } else {
            Err(ProposalApplicationContextError { role: self.role })
        }
    }

    /// Exact operator visit that produced this proposal on evidence-aware runs.
    #[must_use]
    pub const fn producing_operator_visit(&self) -> Option<&crate::OperatorVisitId> {
        match self.origin {
            ProposalApplicationOrigin::PreLns(origin) => Some(&origin.producing_operator_visit),
            ProposalApplicationOrigin::Lns(origin) => origin.producing_operator_visit.as_ref(),
        }
    }

    /// Exact caller-owned domain evidence retained from the producing visit.
    #[must_use]
    pub fn domain_evidence(&self) -> &[crate::DomainEvidenceRef] {
        match self.origin {
            ProposalApplicationOrigin::PreLns(origin) => &origin.domain_evidence,
            ProposalApplicationOrigin::Lns(origin) => &origin.domain_evidence,
        }
    }
}

/// A committed search observation before terminal restoration.
#[derive(Clone, Copy, Debug)]
pub enum LnsSearchObservation<'observation> {
    /// A completed ordinary iteration or committed exploration phase, after
    /// restoration and selector feedback. The report uses a zero-based ordinal.
    CompletedIteration {
        /// Report for the completed iteration.
        iteration: &'observation crate::LnsIterationReport,
        /// Searchable score after any archive restoration.
        current_score: &'observation EvaluatedScore,
        /// Exact origin of the searchable state after restoration.
        current_origin: &'observation crate::LnsReturnedStateOrigin,
    },
    /// The loop ended and the terminal restore has yet to run. May follow
    /// exploration or an early stop that completed no iteration.
    BeforeTerminalRestore {
        /// Number of completed iterations in the report.
        completed_iterations: u64,
        /// Final loop stop reason.
        stop_reason: crate::StopReason,
        /// Searchable score immediately before terminal restoration.
        current_score: &'observation EvaluatedScore,
        /// Exact origin of the searchable state before terminal restoration.
        current_origin: &'observation crate::LnsReturnedStateOrigin,
    },
}

/// Domain-facing contract required by the LNS shell.
pub trait LnsProblem {
    /// Undo payload returned after applying a repair assignment.
    type RepairUndo;
    /// Domain-owned snapshot used for optional best-state restoration.
    ///
    /// Use [`NoLnsStateSnapshot`](super::NoLnsStateSnapshot) when the domain
    /// intentionally does not support restoration.
    type StateSnapshot: Clone;

    /// Stable fixture or scenario name.
    fn fixture_name(&self) -> &str;
    /// Returns the authoritative current domain score.
    fn current_score(&self) -> EvaluatedScore;

    /// Observes committed search progress on the ordinary execution path.
    /// Implementations may record evidence through interior mutability. The
    /// callback must leave problem decisions, scores and random state intact.
    fn observe_search(&self, _observation: LnsSearchObservation<'_>) {}

    /// Builds a bounded repair subproblem for a selected neighborhood.
    ///
    /// Return [`LnsRepairBuildFailure`] when the selected neighborhood cannot
    /// be expressed as a valid domain repair model. LNS records that typed
    /// failure as iteration evidence and may continue with later neighborhoods
    /// instead of forcing subproblems.
    fn build_repair_subproblem(
        &self,
        neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, LnsRepairBuildFailure> {
        Ok(extract_subproblem(
            neighborhood.name.clone(),
            neighborhood.free_entities.clone(),
            self.current_score(),
        )
        .with_frozen_entities(neighborhood.frozen_entities.clone())
        .with_mode(neighborhood.sampled_repair_mode().unwrap_or_default())
        .with_budget(
            neighborhood
                .sampled_repair_budget()
                .unwrap_or_else(CpSolveBudget::unbounded),
        )
        .with_repair_pool(neighborhood.sampled_repair_pool().unwrap_or_default())
        .with_evidence(RepairEvidence::NeighborhoodReason {
            reason: neighborhood.reason.clone(),
        }))
    }

    /// Applies one exact proposal occurrence to the domain and returns undo data.
    ///
    /// Trial evaluation is the reversible first apply/undo used for scoring. A selected step is
    /// the later application that advances ordinary or speculative current state. A subsequent
    /// trajectory commit event is not another domain application.
    fn apply_repair_assignment(
        &mut self,
        context: ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo;

    /// Restores state using undo data returned by [`Self::apply_repair_assignment`].
    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo);
    /// Snapshots the current domain state for optional best-state restoration.
    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        None
    }
    /// Restores a snapshot, leaving state unchanged on error.
    fn restore_state(
        &mut self,
        _snapshot: Self::StateSnapshot,
    ) -> Result<(), LnsStateRestoreError> {
        Err(LnsStateRestoreError::Unsupported)
    }
    /// Returns a stable fingerprint for the current accepted state, when available.
    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        None
    }
    /// Returns the canonical entities a pre-LNS heuristic may assign.
    fn pre_lns_assignment_scope(&self) -> crate::PreLnsScopeOutcome {
        crate::PreLnsScopeOutcome::Unsupported
    }
    /// Measures retained snapshot bytes when the snapshot representation has a canonical size.
    fn retained_snapshot_bytes(&self, _snapshot: &Self::StateSnapshot) -> Option<u64> {
        None
    }
    /// Returns a domain-owned diversity key for archive retention, when available.
    fn archive_diversity_key(&self) -> Option<LnsArchiveDiversityKey> {
        None
    }
    /// Returns stable tabu keys for a repaired candidate.
    fn repair_tabu_keys(
        &self,
        _neighborhood: &Neighborhood,
        _assignment: &RepairAssignment,
    ) -> Vec<TabuKey> {
        Vec::new()
    }
    /// Explains a failed repair attempt using backend-neutral public IDs.
    fn explain_repair_failure(
        &self,
        _neighborhood: &Neighborhood,
        _repair_status: &LnsRepairStatus,
        _backend_evidence: &[RepairEvidence],
    ) -> Option<FailureExplanation> {
        None
    }
    /// Reports top final violations.
    fn top_violations(&self, _limit: usize) -> Vec<ViolationSummary> {
        Vec::new()
    }
}

pub(super) fn record_completed_iteration<P: LnsProblem>(
    problem: &P,
    iterations: &mut Vec<crate::LnsIterationReport>,
    iteration: crate::LnsIterationReport,
    current_score: &EvaluatedScore,
    current_origin: &crate::LnsReturnedStateOrigin,
) {
    problem.observe_search(LnsSearchObservation::CompletedIteration {
        iteration: &iteration,
        current_score,
        current_origin,
    });
    iterations.push(iteration);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_role_matrix_rejects_exactly_cross_family_pairs() {
        let mut cp_assignment = crate::CpAssignment::default();
        cp_assignment.insert(crate::EntityId::from("entity:x"), 1);
        let assignment = RepairAssignment::FiniteDomain(cp_assignment);
        let pre_lns = crate::PreLnsCandidateOrigin {
            run_id: "run".to_owned(),
            schedule_slot: 0,
            producing_operator_visit: crate::OperatorVisitId {
                run_id: "run".to_owned(),
                parent: crate::OperatorVisitParentId::PreLns {
                    operator_id: "seed:a".to_owned(),
                    semantic_ordinal: 0,
                },
                parent_visit_ordinal: 0,
            },
            candidate_rank: 0,
            candidate_id: "candidate".to_owned(),
            assignment_fingerprint: assignment.fingerprint(),
            domain_evidence: Vec::new(),
        };
        let lns = LnsProposalOriginToken {
            outer_iteration: 0,
            execution: crate::LnsDecisionExecutionContext::Ordinary,
            phase_instance_ordinal: None,
            trajectory_ordinal: None,
            step_decision_ordinal: 0,
            proposal_ordinal: 0,
            candidate_id: "candidate".into(),
            assignment_fingerprint: assignment.fingerprint(),
            repair_pool_rank: 0,
            neighborhood_candidate_id: "neighborhood".to_owned(),
            producing_operator_visit: None,
            domain_evidence: Vec::new(),
        };
        for (origin, valid_roles) in [
            (
                ProposalApplicationOrigin::PreLns(&pre_lns),
                [
                    ProposalApplicationRole::PreLnsTrial,
                    ProposalApplicationRole::PreLnsSelected,
                ],
            ),
            (
                ProposalApplicationOrigin::Lns(&lns),
                [
                    ProposalApplicationRole::LnsTrial,
                    ProposalApplicationRole::LnsSelected,
                ],
            ),
        ] {
            for role in [
                ProposalApplicationRole::PreLnsTrial,
                ProposalApplicationRole::PreLnsSelected,
                ProposalApplicationRole::LnsTrial,
                ProposalApplicationRole::LnsSelected,
            ] {
                let context = ProposalApplicationContext {
                    assignment: &assignment,
                    origin,
                    role,
                };
                assert_eq!(context.validate().is_ok(), valid_roles.contains(&role));
            }
        }
    }
}
