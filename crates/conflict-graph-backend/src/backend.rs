// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection backend facade.

#[cfg(feature = "retention-study")]
use constraint_solver_model::AssignmentCoverageStudyMechanism;
use constraint_solver_model::{
    BackendCapabilities, CandidateCost, CandidateSelectionBackend,
    CandidateSelectionContradictionRetention, CandidateSelectionOutcome,
    CandidateSelectionSolveRequest,
};
use serde::Serialize;

use crate::{
    capability::{self, BACKEND_SLOT},
    learning::{LearnedNogoodPolicy, LearnedNogoodStatistics},
};
use constraint_solver_model::candidate_selection::backend_index::{
    CandidateSelectionIndex, IndexedCandidateTupleCost,
};

mod request;

use request::solve_request_with_optional_mechanism;

/// Closed propagation policies owned by the conflict-graph backend.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InferencePolicy {
    /// The historical cheap singleton cascade, used by the default backend.
    #[default]
    SingletonClosure,
    /// AC-3/MAC support propagation at the root and after each decision.
    MaintainingArcConsistency,
}

/// A configured conflict-graph backend with one closed inference policy.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ConfiguredConflictGraphCandidateSelectionBackend {
    policy: InferencePolicy,
    learning: LearnedNogoodPolicy,
    retention: CandidateSelectionContradictionRetention,
}

impl ConfiguredConflictGraphCandidateSelectionBackend {
    /// Uses singleton closure, the inexpensive default inference policy.
    #[must_use]
    pub const fn singleton_closure() -> Self {
        Self {
            policy: InferencePolicy::SingletonClosure,
            learning: LearnedNogoodPolicy::DEFAULT,
            retention: CandidateSelectionContradictionRetention::FirstObserved,
        }
    }

    /// Uses maintaining arc consistency at the root and after each decision.
    #[must_use]
    pub const fn maintaining_arc_consistency() -> Self {
        Self {
            policy: InferencePolicy::MaintainingArcConsistency,
            learning: LearnedNogoodPolicy::DEFAULT,
            retention: CandidateSelectionContradictionRetention::FirstObserved,
        }
    }

    /// Returns the policy selected for this backend instance.
    #[must_use]
    pub const fn policy(self) -> InferencePolicy {
        self.policy
    }

    /// Selects whether this backend derives and reuses nogoods.
    #[must_use]
    pub const fn with_learned_nogoods(self, learning: LearnedNogoodPolicy) -> Self {
        Self {
            policy: self.policy,
            learning,
            retention: self.retention,
        }
    }

    /// Selects which of a solve's contradictions this backend keeps.
    ///
    /// Defaults to `FirstObserved`, which is cheap and deterministic. The other
    /// values seal every contradiction that beats the one held, so they cost
    /// something per conflict; that is the price of a diagnosis chosen on any
    /// rule but "whichever came first".
    #[must_use]
    pub const fn with_contradiction_retention(
        self,
        retention: CandidateSelectionContradictionRetention,
    ) -> Self {
        Self {
            policy: self.policy,
            learning: self.learning,
            retention,
        }
    }

    /// Returns the retention rule selected for this backend instance.
    #[must_use]
    pub const fn contradiction_retention(self) -> CandidateSelectionContradictionRetention {
        self.retention
    }

    /// Returns the retention policy selected for this backend instance.
    #[must_use]
    pub const fn learned_nogood_policy(self) -> LearnedNogoodPolicy {
        self.learning
    }

    /// Solves and returns what conflict analysis derived alongside the outcome.
    ///
    /// The ordinary [`CandidateSelectionBackend::solve_request`] path drops
    /// these counters. They are library observability, not test-only
    /// instrumentation: an ablation that cannot see how many clauses were
    /// derived, at which arity, and how many trials they pruned cannot answer
    /// whether learning pays.
    #[must_use]
    pub fn solve_request_instrumented(
        &self,
        request: CandidateSelectionSolveRequest,
    ) -> InstrumentedCandidateSelectionOutcome {
        let (outcome, learning) =
            solve_request_with_policy(request, self.policy, self.learning, self.retention);
        InstrumentedCandidateSelectionOutcome { outcome, learning }
    }
}

/// One solve outcome together with its conflict-analysis counters.
#[derive(Clone, Debug)]
pub struct InstrumentedCandidateSelectionOutcome {
    outcome: CandidateSelectionOutcome,
    learning: LearnedNogoodStatistics,
}

impl InstrumentedCandidateSelectionOutcome {
    /// Returns the ordinary public outcome.
    #[must_use]
    pub const fn outcome(&self) -> &CandidateSelectionOutcome {
        &self.outcome
    }

    /// Returns what conflict analysis derived, retained and pruned.
    #[must_use]
    pub const fn learning(&self) -> &LearnedNogoodStatistics {
        &self.learning
    }

    /// Splits the outcome from its counters.
    #[must_use]
    pub fn into_parts(self) -> (CandidateSelectionOutcome, LearnedNogoodStatistics) {
        (self.outcome, self.learning)
    }
}

/// Exact-one pair-conflict backend using reversible singleton propagation.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConflictGraphCandidateSelectionBackend;

impl ConflictGraphCandidateSelectionBackend {
    /// Configures one closed inference policy without exposing engine state.
    #[must_use]
    pub const fn with_inference(
        policy: InferencePolicy,
    ) -> ConfiguredConflictGraphCandidateSelectionBackend {
        ConfiguredConflictGraphCandidateSelectionBackend {
            policy,
            learning: LearnedNogoodPolicy::DEFAULT,
            retention: CandidateSelectionContradictionRetention::FirstObserved,
        }
    }

    /// Solves through the ordinary validation, search, and reporting pipeline
    /// with one explicit retention-study mechanism. The mechanism is not part
    /// of a request or serialized evidence; it is a feature-gated study knob.
    #[cfg(feature = "retention-study")]
    #[must_use]
    pub fn solve_request_for_retention_study(
        &self,
        request: CandidateSelectionSolveRequest,
        mechanism: AssignmentCoverageStudyMechanism,
    ) -> CandidateSelectionOutcome {
        solve_request_with_policy_and_mechanism(
            request,
            InferencePolicy::SingletonClosure,
            LearnedNogoodPolicy::DEFAULT,
            CandidateSelectionContradictionRetention::FirstObserved,
            mechanism,
        )
        .0
    }
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "backend and benchmark share objective admission"
)]
pub(crate) fn unsupported_objective(index: &CandidateSelectionIndex) -> Option<&CandidateCost> {
    index.costs().iter().find_map(|indexed| {
        let cost = indexed.cost();
        (cost.contribution() < 0).then_some(cost)
    })
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "backend and benchmark share objective admission"
)]
pub(crate) fn unsupported_tuple_objective(
    index: &CandidateSelectionIndex,
) -> Option<&IndexedCandidateTupleCost> {
    index
        .tuple_costs()
        .iter()
        .find(|indexed| indexed.cost().contribution() < 0)
}

impl CandidateSelectionBackend for ConflictGraphCandidateSelectionBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        BACKEND_SLOT
    }

    fn capabilities(&self) -> BackendCapabilities {
        capability::capabilities()
    }

    fn solve_request(&self, request: CandidateSelectionSolveRequest) -> CandidateSelectionOutcome {
        solve_request_with_policy(
            request,
            InferencePolicy::SingletonClosure,
            LearnedNogoodPolicy::DEFAULT,
            CandidateSelectionContradictionRetention::FirstObserved,
        )
        .0
    }
}

impl CandidateSelectionBackend for ConfiguredConflictGraphCandidateSelectionBackend {
    fn backend_slot(&self) -> constraint_solver_model::BackendSlot {
        BACKEND_SLOT
    }

    fn capabilities(&self) -> BackendCapabilities {
        capability::capabilities()
    }

    fn solve_request(&self, request: CandidateSelectionSolveRequest) -> CandidateSelectionOutcome {
        solve_request_with_policy(request, self.policy, self.learning, self.retention).0
    }
}

fn solve_request_with_policy(
    request: CandidateSelectionSolveRequest,
    policy: InferencePolicy,
    learning: LearnedNogoodPolicy,
    retention: CandidateSelectionContradictionRetention,
) -> (CandidateSelectionOutcome, LearnedNogoodStatistics) {
    solve_request_with_optional_mechanism(
        request,
        policy,
        learning,
        retention,
        None,
        #[cfg(feature = "search-study")]
        None,
    )
}

#[cfg(feature = "retention-study")]
fn solve_request_with_policy_and_mechanism(
    request: CandidateSelectionSolveRequest,
    policy: InferencePolicy,
    learning: LearnedNogoodPolicy,
    retention: CandidateSelectionContradictionRetention,
    mechanism: AssignmentCoverageStudyMechanism,
) -> (CandidateSelectionOutcome, LearnedNogoodStatistics) {
    solve_request_with_optional_mechanism(
        request,
        policy,
        learning,
        retention,
        Some(mechanism),
        #[cfg(feature = "search-study")]
        None,
    )
}

#[cfg(feature = "search-study")]
#[expect(
    clippy::redundant_pub_crate,
    reason = "only the study module calls this entry"
)]
pub(crate) fn solve_mac_support_study(
    request: CandidateSelectionSolveRequest,
    work: &mut crate::mac_support_study::MacSupportWork,
) -> CandidateSelectionOutcome {
    solve_request_with_optional_mechanism(
        request,
        InferencePolicy::MaintainingArcConsistency,
        LearnedNogoodPolicy::DEFAULT,
        CandidateSelectionContradictionRetention::FirstObserved,
        None,
        Some(work),
    )
    .0
}

#[cfg(feature = "diagnostics")]
#[derive(Serialize)]
struct ConflictGraphEvidence<'capabilities> {
    capabilities: &'capabilities BackendCapabilities,
    inference_policy: InferencePolicy,
    /// Present because it decides search behaviour. Omitting it would publish
    /// identical configuration evidence for a learning and a non-learning
    /// solve, so a run could not be reproduced from its own evidence.
    learned_nogood_policy: LearnedNogoodPolicy,
    /// Present for the same reason: two solves that keep different
    /// contradictions publish different chains.
    contradiction_retention: CandidateSelectionContradictionRetention,
}

#[cfg(feature = "diagnostics")]
const CONFLICT_GRAPH_EVIDENCE_NAMESPACE: constraint_solver_model::EvidenceNamespace =
    constraint_solver_model::EvidenceNamespace::new(
        "constraint-solver.candidate-selection.conflict-graph",
    );

#[cfg(feature = "diagnostics")]
fn contribute_with_policy(
    policy: InferencePolicy,
    learning: LearnedNogoodPolicy,
    retention: CandidateSelectionContradictionRetention,
    capabilities: &BackendCapabilities,
) -> Result<constraint_solver_model::EvidenceFragment, constraint_solver_model::EvidenceError> {
    constraint_solver_model::EvidenceFragment::new(
        CONFLICT_GRAPH_EVIDENCE_NAMESPACE,
        // 4, not 3: the capability payload gained `SplitSearchCycleLimit`, and
        // the fragment version is the payload-shape version. Leaving it at 3
        // would publish two different shapes under one version.
        // 5: the payload gained the contradiction-retention rule.
        5,
        &ConflictGraphEvidence {
            capabilities,
            inference_policy: policy,
            learned_nogood_policy: learning,
            contradiction_retention: retention,
        },
    )
}

#[cfg(feature = "diagnostics")]
impl constraint_solver_model::EvidenceContributor for ConflictGraphCandidateSelectionBackend {
    fn evidence_namespace(&self) -> constraint_solver_model::EvidenceNamespace {
        CONFLICT_GRAPH_EVIDENCE_NAMESPACE
    }

    fn contribute(
        &self,
    ) -> Result<constraint_solver_model::EvidenceFragment, constraint_solver_model::EvidenceError>
    {
        contribute_with_policy(
            InferencePolicy::SingletonClosure,
            LearnedNogoodPolicy::DEFAULT,
            CandidateSelectionContradictionRetention::FirstObserved,
            &self.capabilities(),
        )
    }
}

#[cfg(feature = "diagnostics")]
impl constraint_solver_model::EvidenceContributor
    for ConfiguredConflictGraphCandidateSelectionBackend
{
    fn evidence_namespace(&self) -> constraint_solver_model::EvidenceNamespace {
        CONFLICT_GRAPH_EVIDENCE_NAMESPACE
    }

    fn contribute(
        &self,
    ) -> Result<constraint_solver_model::EvidenceFragment, constraint_solver_model::EvidenceError>
    {
        contribute_with_policy(
            self.policy,
            self.learning,
            self.retention,
            &self.capabilities(),
        )
    }
}
