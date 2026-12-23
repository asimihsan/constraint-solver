// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test helper has no public API")]
#![allow(dead_code, reason = "the harness is shared by three law binaries")]
#![allow(
    clippy::redundant_pub_crate,
    clippy::field_scoped_visibility_modifiers,
    reason = "helpers are shared with the private integration-test parent module"
)]

//! Shared solve harness for the learned-nogood law suites.
//!
//! Every law runs the same two configurations of one backend — learning on and
//! learning off — under `CpSolveBudget::Unbounded`. No law uses
//! `SearchCycleLimit`: learning both removes cycles by pruning and could add
//! them by propagating, so a budgeted comparison is not an ablation. Only
//! `Unbounded` and `AssignmentLimit` runs are provably identical.

use std::num::NonZeroUsize;

use constraint_solver_model::CandidateSelectionPoolRequest;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy, LearnedNogoodPolicy,
    LearnedNogoodStatistics, NogoodSizeBound,
};
use constraint_solver_model::{
    BackendEvidence, CandidateSelectionBackend as _, CandidateSelectionPoolReport,
    CandidateSelectionProblem, CandidateSelectionSearchWork, CandidateSelectionSolveRequest,
    CpSolveBudget, SmallCandidateSelectionBackend, ValidatedCandidateModel,
};

pub(crate) const LEARNING: LearnedNogoodPolicy = LearnedNogoodPolicy::DecisionCut {
    bound: NogoodSizeBound::UnitAndBinary,
};
pub(crate) const BASELINE: LearnedNogoodPolicy = LearnedNogoodPolicy::Disabled;

pub(crate) fn request(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid model"))
        .budget(CpSolveBudget::Unbounded)
        .pool(CandidateSelectionPoolRequest::new(
            requested,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
}

pub(crate) struct Run {
    pub(crate) report: CandidateSelectionPoolReport,
    pub(crate) learning: LearnedNogoodStatistics,
}

pub(crate) fn run(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    learning: LearnedNogoodPolicy,
) -> Run {
    let backend = ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    )
    .with_learned_nogoods(learning);
    let (outcome, statistics) = backend
        .solve_request_instrumented(request(problem, requested))
        .into_parts();
    Run {
        report: outcome.into_pool_report(),
        learning: statistics,
    }
}

pub(crate) fn oracle(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
) -> CandidateSelectionPoolReport {
    SmallCandidateSelectionBackend
        .solve_request(request(problem, requested))
        .into_pool_report()
}

pub(crate) fn work(report: &CandidateSelectionPoolReport) -> CandidateSelectionSearchWork {
    report
        .evidence()
        .iter()
        .find_map(|evidence| {
            if let BackendEvidence::CandidateSelectionSearchWork { work, .. } = evidence {
                return Some(*work);
            }
            None
        })
        .expect("a terminated search publishes work counters")
}

pub(crate) fn assert_same_results(
    family: &str,
    left: &CandidateSelectionPoolReport,
    right: &CandidateSelectionPoolReport,
    what: &str,
) {
    assert_eq!(left.status(), right.status(), "{family} status ({what})");
    assert_eq!(
        left.pool_status(),
        right.pool_status(),
        "{family} pool status ({what})"
    );
    assert_eq!(
        left.solutions(),
        right.solutions(),
        "{family} whole ordered solution list ({what})"
    );
}
