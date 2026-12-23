// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pumpkin-backed implementation of the generic candidate-selection API.

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "crate-scoped re-exports keep capability preflight helpers out of the public API"
)]

use std::num::NonZeroUsize;

#[path = "candidate_selection_canonical.rs"]
mod canonical;
#[path = "candidate_selection_canonical_rank.rs"]
mod canonical_rank;
#[path = "candidate_selection_encoding.rs"]
mod encoding;
#[path = "candidate_selection_exclusion.rs"]
mod exclusion;
#[path = "candidate_selection_objective.rs"]
mod objective;
#[path = "candidate_selection_pool.rs"]
mod pool;
#[path = "candidate_selection_pool_producers.rs"]
mod pool_producers;
#[path = "candidate_selection_session.rs"]
mod session;

use constraint_solver_core::{
    BackendCapabilities, BackendDiagnosticCause, BackendDiagnosticPhase, BackendEvidence,
    BackendSlot, CandidateSelectionBackend, CandidateSelectionOutcome,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest, CandidateSelectionSolveRequest,
    CandidateSelectionStatus, CandidateSelectionTerminalCause, CpSolveBudget,
    candidate_selection::backend_index::CandidateSelectionIndex,
};
use pumpkin_core::termination::Instant;

use session::SelectionSolveSession;

const BACKEND_NAME: &str = "pumpkin-candidate-selection";
pub(crate) const BACKEND_SLOT: BackendSlot = BackendSlot::new(1);

/// Candidate-selection backend implemented with the Pumpkin CP/SAT solver.
#[derive(Clone, Debug, Default)]
pub struct PumpkinCandidateSelectionBackend;

/// Complete immutable inputs shared by Pumpkin translation and report sealing.
#[derive(Clone, Copy, Debug, bon::Builder)]
pub(crate) struct CandidateSolveContext<'index> {
    index: &'index CandidateSelectionIndex,
    budget: CpSolveBudget,
    pool: CandidateSelectionPoolRequest,
}

impl CandidateSolveContext<'_> {
    pub(crate) const fn index(&self) -> &CandidateSelectionIndex {
        self.index
    }

    pub(crate) const fn budget(&self) -> CpSolveBudget {
        self.budget
    }

    pub(crate) const fn requested_solutions(&self) -> NonZeroUsize {
        self.pool.capacity()
    }

    pub(crate) const fn pool(&self) -> CandidateSelectionPoolRequest {
        self.pool
    }

    pub(crate) const fn single_with_budget(self, budget: CpSolveBudget) -> Self {
        Self {
            budget,
            pool: CandidateSelectionPoolRequest::new(NonZeroUsize::MIN, self.pool.policy()),
            ..self
        }
    }
}

/// Namespace for this backend's evidence.
#[cfg(feature = "diagnostics")]
const PUMPKIN_BACKEND_NAMESPACE: constraint_solver_core::EvidenceNamespace =
    constraint_solver_core::EvidenceNamespace::new("constraint-solver.candidate-selection.pumpkin");

/// What this backend can be held to.
///
/// Like the exhaustive backend this type is stateless, so its declared
/// capabilities are the whole honest contribution. That is precisely the field
/// worth pinning here: this backend's capability set is what decides whether a
/// problem is encodable at all, and a mismatch between what it claims and what
/// it does is the failure this crate has already paid for once.
#[cfg(feature = "diagnostics")]
impl constraint_solver_core::EvidenceContributor for PumpkinCandidateSelectionBackend {
    fn evidence_namespace(&self) -> constraint_solver_core::EvidenceNamespace {
        PUMPKIN_BACKEND_NAMESPACE
    }

    fn contribute(
        &self,
    ) -> Result<constraint_solver_core::EvidenceFragment, constraint_solver_core::EvidenceError>
    {
        constraint_solver_core::EvidenceFragment::new(
            PUMPKIN_BACKEND_NAMESPACE,
            1,
            &self.capabilities(),
        )
    }
}

impl CandidateSelectionBackend for PumpkinCandidateSelectionBackend {
    fn backend_slot(&self) -> BackendSlot {
        BACKEND_SLOT
    }

    fn capabilities(&self) -> BackendCapabilities {
        crate::capabilities::pumpkin_candidate_capabilities(BACKEND_NAME)
    }

    fn solve_request(&self, request: CandidateSelectionSolveRequest) -> CandidateSelectionOutcome {
        let context = CandidateSolveContext::builder()
            .index(request.model().index())
            .budget(request.budget())
            .pool(request.pool())
            .build();
        if request.pool_policy() == CandidateSelectionPoolPolicy::AssignmentCoverage {
            return encoding::unsupported_report(
                context,
                CandidateSelectionTerminalCause::UnsupportedPoolPolicy {
                    policy: request.pool_policy(),
                },
            );
        }
        if context.requested_solutions() == NonZeroUsize::MIN {
            Self::solve_prepared(context)
        } else {
            pool::solve_context(context)
        }
    }
}

impl PumpkinCandidateSelectionBackend {
    fn solve_prepared(context: CandidateSolveContext<'_>) -> CandidateSelectionOutcome {
        let budget = context.budget();
        let started = matches!(budget, CpSolveBudget::TimeLimit(_)).then(Instant::now);
        match SelectionSolveSession::translate(context) {
            Ok(mut session) => session.solve(remaining_budget(budget, started)),
            Err(crate::runtime::TranslationFailure::Unsupported(_reason)) => {
                encoding::unsupported_report(
                    context,
                    constraint_solver_core::CandidateSelectionTerminalCause::BackendDiagnostic {
                        cause: BackendDiagnosticCause::TranslationUnsupported {
                            phase: BackendDiagnosticPhase::CandidateSelectionTranslation,
                        },
                    },
                )
            }
            Err(crate::runtime::TranslationFailure::CandidateSelection(cause)) => {
                encoding::unsupported_report(context, cause)
            }
            Err(crate::runtime::TranslationFailure::Infeasible(_reason)) => {
                encoding::terminal_report(
                    context,
                    CandidateSelectionStatus::Infeasible,
                    vec![BackendEvidence::backend_diagnostic(
                        BACKEND_SLOT,
                        BackendDiagnosticCause::TranslationInfeasible {
                            phase: BackendDiagnosticPhase::CandidateSelectionTranslation,
                        },
                    )],
                )
            }
        }
    }
}

fn remaining_budget(budget: CpSolveBudget, started: Option<Instant>) -> CpSolveBudget {
    match budget {
        CpSolveBudget::TimeLimit(duration) => CpSolveBudget::TimeLimit(
            duration.saturating_sub(started.map_or(duration, |start| start.elapsed())),
        ),
        CpSolveBudget::Unbounded
        | CpSolveBudget::AssignmentLimit(_)
        | CpSolveBudget::SearchCycleLimit(_) => budget,
    }
}
