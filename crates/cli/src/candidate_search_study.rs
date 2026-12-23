// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0.
//
// SPDX-License-Identifier: MPL-2.0

//! Native opt-in measurements on validated candidate-selection replay inputs.
//!
//! Select one mechanism per solve. The builder defaults to
//! [`StudyMechanism::Baseline`]. Keep the replay, capacity, budget and oracle
//! limit matched when comparing mechanisms. Each experimental mode accepts
//! its own request shape and returns typed errors for incompatible inputs.
//! The four branching arms require an unbounded single-result request and
//! retain the first feasible leaf as a diagnostic alongside the complete proof.
//!
//! ```
//! use std::num::NonZeroU64;
//! use constraint_solver_cli::{
//!     candidate_replay::CandidateSelectionReplay,
//!     candidate_search_study::{CandidateStudy, StudyMechanism, StudyReport},
//! };
//!
//! fn compare(
//!     cost_free_capture: &[u8],
//!     scored_capture: &[u8],
//! ) -> Result<(), Box<dyn std::error::Error>> {
//!     for (capture, capacity, mechanisms) in [
//!         (cost_free_capture, 2, &[StudyMechanism::Baseline, StudyMechanism::Mac,
//!                             StudyMechanism::ComponentMerge][..]),
//!         (scored_capture, 2, &[StudyMechanism::Baseline,
//!                           StudyMechanism::ScoredBranchAndBound][..]),
//!         (cost_free_capture, 1, &[StudyMechanism::BranchingCanonical,
//!                             StudyMechanism::BranchingMrv,
//!                             StudyMechanism::BranchingEffectiveDegree,
//!                             StudyMechanism::BranchingFailureWeightedDegree][..]),
//!     ] {
//!         for &mechanism in mechanisms {
//!             let observation = CandidateStudy::builder()
//!                 .model(CandidateSelectionReplay::from_json(capture)?)
//!                 .capacity(NonZeroU64::new(capacity).expect("positive capacity"))
//!                 .mechanism(mechanism)
//!                 .build()?
//!                 .run()?;
//!             let observed = match observation.report() {
//!                 StudyReport::Ordinary(report) => report.assignments_visited,
//!                 StudyReport::Component(report) => Some(report.merge_work.heap_pops),
//!                 StudyReport::Scored(report) => Some(report.traversal_work.completed_assignments),
//!                 StudyReport::Branching(report) => Some(report.traversal_work.completed_assignments),
//!             };
//!             println!(
//!                 "{:?} observed {observed:?} with {:?} in {} ns",
//!                 observation.mechanism(),
//!                 observation.oracle_verification(),
//!                 observation.solve_elapsed_ns(),
//!             );
//!         }
//!     }
//!     Ok(())
//! }
//! ```

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_conflict_graph_backend::{
    branching_study::{BranchingStudyError, BranchingStudyReport},
    component_prefix_study::{ComponentPrefixError, ComponentPrefixStop},
    rank_bound_study::{RankBoundStudyError, RankBoundStudyStop},
};
use constraint_solver_core::{
    AssignmentCheckReport, CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest,
    CandidateSelectionProblem, CandidateSelectionSearchTermination, CandidateSelectionSolveRequest,
    CandidateSelectionValidationError, CpSolveBudget, DeterministicCandidateSelectionPoolReport,
};
use serde::Serialize;
use thiserror::Error;

use crate::candidate_replay::{CandidateSelectionReplay, ReplayProvenance};

#[path = "candidate_search_study/execution.rs"]
mod execution;
#[path = "candidate_search_study/reports.rs"]
mod reports;
#[path = "candidate_search_study/verification.rs"]
mod verification;
pub use reports::StudyReport;

#[cfg(test)]
#[path = "candidate_search_study/tests.rs"]
mod tests;

// Small's exhaustive enumerator recurses once per item, irrespective of the
// Cartesian product. This cap keeps the opt-in native oracle at tiny depth.
const MAX_ORACLE_ITEMS: usize = 128;

/// The resolved mechanism for one run of the study.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StudyMechanism {
    /// Ordinary canonical graph search with singleton closure.
    #[default]
    Baseline,
    /// The same graph search maintaining arc consistency.
    Mac,
    /// Component stream merge for unbounded cost-free canonical requests.
    ComponentMerge,
    /// Rank pruning for scored canonical requests.
    ScoredBranchAndBound,
    /// Canonical branching with full frontier proof.
    BranchingCanonical,
    /// Minimum remaining values with full frontier proof.
    BranchingMrv,
    /// Minimum remaining values with effective-degree tie-breaking.
    BranchingEffectiveDegree,
    /// Minimum remaining values with failure-weighted effective-degree tie-breaking.
    BranchingFailureWeightedDegree,
}

/// One checked replay request with a deterministic search budget.
pub struct CandidateStudy {
    request: CandidateSelectionSolveRequest,
    provenance: ReplayProvenance,
    oracle_limit: Option<NonZeroU64>,
    mechanism: StudyMechanism,
    capacity: NonZeroU64,
    iterations: NonZeroU64,
}

#[bon::bon]
impl CandidateStudy {
    /// Admits the given replay, canonical pool capacity, and study controls.
    ///
    /// The optional exhaustive limit bounds the raw Cartesian product. The
    /// recursive oracle also accepts at most 128 items. These limits are
    /// checked before either backend runs.
    ///
    /// # Errors
    ///
    /// Returns a typed error for an unrepresentable capacity, a time budget,
    /// or a model exceeding a requested exhaustive limit.
    #[builder]
    pub fn new(
        model: CandidateSelectionReplay,
        capacity: NonZeroU64,
        #[builder(default = CpSolveBudget::Unbounded)] budget: CpSolveBudget,
        #[builder(default)] mechanism: StudyMechanism,
        oracle_limit: Option<NonZeroU64>,
        #[builder(default = NonZeroU64::MIN)] iterations: NonZeroU64,
    ) -> Result<Self, CandidateStudyError> {
        let admitted_capacity = usize::try_from(capacity.get())
            .ok()
            .and_then(NonZeroUsize::new)
            .ok_or(CandidateStudyError::Capacity(capacity))?;
        let pool = CandidateSelectionPoolRequest::new(
            admitted_capacity,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        );
        if matches!(budget, CpSolveBudget::TimeLimit(_)) {
            return Err(match mechanism {
                StudyMechanism::Baseline | StudyMechanism::Mac => {
                    CandidateStudyError::Budget(budget)
                }
                StudyMechanism::ComponentMerge => ComponentPrefixError::Budget { budget }.into(),
                StudyMechanism::ScoredBranchAndBound => RankBoundStudyError::Budget(budget).into(),
                StudyMechanism::BranchingCanonical
                | StudyMechanism::BranchingMrv
                | StudyMechanism::BranchingEffectiveDegree
                | StudyMechanism::BranchingFailureWeightedDegree => {
                    BranchingStudyError::Request { pool, budget }.into()
                }
            });
        }
        if let Some(limit) = oracle_limit {
            let shape = model.model().index().problem_shape();
            if shape.item_count > MAX_ORACLE_ITEMS {
                return Err(CandidateStudyError::OracleDepth {
                    items: shape.item_count,
                    limit: MAX_ORACLE_ITEMS,
                });
            }
            let product = shape.cartesian_product;
            if product.is_none_or(|count| count > u128::from(limit.get())) {
                return Err(CandidateStudyError::OracleSize { product, limit });
            }
        }
        let provenance = model.provenance().clone();
        let request = CandidateSelectionSolveRequest::builder()
            .model(model.into_model())
            .pool(pool)
            .budget(budget)
            .build();
        Ok(Self {
            request,
            provenance,
            oracle_limit,
            mechanism,
            capacity,
            iterations,
        })
    }

    /// Executes the selected mechanism and independently checks its output.
    ///
    /// The timing sample sums backend calls for all iterations. Each call
    /// consumes a fresh validated request. Replay loading, repeat request
    /// preparation, and the independent checks of the final result are
    /// outside the sample.
    ///
    /// # Errors
    ///
    /// Returns a failed or unsupported backend report or an independent
    /// checking or exhaustive-comparison failure.
    pub fn run(self) -> Result<CandidateStudyResult, CandidateStudyError> {
        let problem = self.request.model().problem().clone();
        let budget = self.request.budget();
        let study = StudyRun {
            problem: &problem,
            iterations: self.iterations,
            verify: self.oracle_limit.is_some(),
        };
        let (checked, elapsed) = study.execute(self.mechanism, self.request)?;
        Ok(CandidateStudyResult {
            request: StudyRequestRecord {
                problem,
                provenance: self.provenance,
                capacity: self.capacity,
                budget,
                mechanism: self.mechanism,
                oracle_limit: self.oracle_limit,
                iterations: self.iterations,
            },
            report: checked.report,
            assignment_checks: checked.assignment_checks,
            oracle_verification: checked.oracle_verification,
            solve_elapsed_ns: elapsed.as_nanos(),
        })
    }
}

/// How the optional independent exhaustive reference was used.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StudyOracleVerification {
    /// No exhaustive reference was requested.
    NotRequested,
    /// Exhaustive search confirms the observed count under the reported stop
    /// and agrees with the completed ordered pool.
    ExactResults,
    /// Exhaustive search confirms the exact ranked pool. Rank pruning proved
    /// coverage with a partial observed count.
    ExactRankedPool,
    /// An interrupted cost-free solve returned a prefix of the canonical list.
    CanonicalBudgetPrefix,
    /// A budget stop retained no independently provable ranked prefix.
    BudgetStopOnly,
}

/// One native study observation, separate from the regular benchmark record.
#[derive(Debug, Serialize)]
pub struct CandidateStudyResult {
    request: StudyRequestRecord,
    report: StudyReport,
    assignment_checks: Vec<AssignmentCheckReport>,
    oracle_verification: StudyOracleVerification,
    solve_elapsed_ns: u128,
}

impl CandidateStudyResult {
    /// Returns the resolved mechanism, including the default when omitted.
    #[must_use]
    pub const fn mechanism(&self) -> StudyMechanism {
        self.request.mechanism
    }

    /// Returns the typed report emitted by the selected mechanism.
    #[must_use]
    pub const fn report(&self) -> &StudyReport {
        &self.report
    }

    /// Returns the extent of optional independent exhaustive verification.
    #[must_use]
    pub const fn oracle_verification(&self) -> StudyOracleVerification {
        self.oracle_verification
    }

    /// Returns the elapsed nanoseconds summed across backend calls.
    #[must_use]
    pub const fn solve_elapsed_ns(&self) -> u128 {
        self.solve_elapsed_ns
    }
}

#[derive(Debug, Serialize)]
struct StudyRequestRecord {
    problem: CandidateSelectionProblem,
    provenance: ReplayProvenance,
    capacity: NonZeroU64,
    budget: CpSolveBudget,
    mechanism: StudyMechanism,
    oracle_limit: Option<NonZeroU64>,
    iterations: NonZeroU64,
}

/// Why a native candidate study could not return a verified observation.
#[derive(Debug, Error)]
pub enum CandidateStudyError {
    /// The requested capacity does not fit this target.
    #[error("candidate study capacity {0} is not representable on this target")]
    Capacity(NonZeroU64),
    /// The graph study supports deterministic budgets only.
    #[error("candidate study cannot admit budget {0:?}")]
    Budget(CpSolveBudget),
    /// The optional exhaustive check would exceed its raw search cap.
    #[error("candidate study raw assignment product {product:?} exceeds oracle limit {limit}")]
    OracleSize {
        /// Checked Cartesian product, or absence when it overflowed.
        product: Option<u128>,
        /// Maximum raw assignments permitted for the exhaustive check.
        limit: NonZeroU64,
    },
    /// The optional exhaustive check would exceed its recursion depth cap.
    #[error("candidate study model has {items} items, exceeding oracle depth limit {limit}")]
    OracleDepth {
        /// Number of items in the validated input.
        items: usize,
        /// Maximum number of items for the exhaustive check.
        limit: usize,
    },
    /// The configured backend failed or refused the request.
    #[error("candidate study backend did not return a supported solve (status: {:?})", .0.status)]
    Backend(Box<DeterministicCandidateSelectionPoolReport>),
    /// A retained rank failed the independent model and score check.
    #[error("candidate study rank {rank} failed assignment or score validation")]
    Assignment {
        /// Retained rank that failed verification.
        rank: u64,
        /// Complete typed independent check.
        checked: Box<AssignmentCheckReport>,
    },
    /// The checked model could not be admitted again for a repeat or its reference.
    #[error(transparent)]
    Model(#[from] CandidateSelectionValidationError),
    /// The independent exhaustive backend did not produce a proved answer.
    #[error("candidate study oracle did not complete (status: {:?})", .0.status)]
    IncompleteOracle(Box<DeterministicCandidateSelectionPoolReport>),
    /// The completed pool does not match independent exhaustive search.
    #[error("candidate study status or ordered pool differs from exhaustive reference")]
    ExactMismatch,
    /// The reported distinct count contradicts the exhaustive reference or stop.
    #[error(
        "candidate study observed {observed} distinct solutions for {stop:?}, expected {minimum} through {maximum}"
    )]
    ObservedCount {
        /// Actual supported stop from the graph backend.
        stop: CandidateSelectionSearchTermination,
        /// Distinct solutions observed by the graph backend.
        observed: usize,
        /// Smallest count supported by that stop and the retained pool.
        minimum: usize,
        /// Largest count supported by that stop and the exhaustive reference.
        maximum: usize,
    },
    /// The claimed stop is unreachable for this pool and exhaustive count.
    #[error(
        "candidate study cannot stop at {stop:?} for capacity {capacity}, with {observed} observed and {total} exhaustive solutions"
    )]
    ImpossibleStop {
        /// Actual supported stop from the graph backend.
        stop: CandidateSelectionSearchTermination,
        /// Requested capacity of the canonical pool.
        capacity: usize,
        /// Distinct solutions observed by the graph backend.
        observed: usize,
        /// Full count from the independently exhausted frontier.
        total: usize,
    },
    /// The selected mechanism cannot justify this kind of stop.
    #[error("candidate study cannot verify unsupported oracle comparison for {0:?}")]
    UnsupportedStop(CandidateSelectionSearchTermination),
    /// The component mechanism rejected or failed the original request.
    #[error(transparent)]
    Component(#[from] ComponentPrefixError),
    /// The scored mechanism rejected or failed the original request.
    #[error(transparent)]
    Scored(#[from] RankBoundStudyError),
    /// The branching strategy rejected or failed the original request.
    #[error(transparent)]
    Branching(#[from] BranchingStudyError),
    /// A branching proof contradicts its retained diagnostic or counted work.
    #[error("candidate study branching proof disagrees with its own first leaf or traversal work")]
    BranchingResult(Box<BranchingStudyReport>),
    /// A branching proof disagrees with the independently exhausted result.
    #[error(
        "candidate study branching proof disagrees with exhaustive search ({total} feasible assignments)"
    )]
    BranchingOracle {
        /// Branching proof and observed work returned by the selected strategy.
        report: Box<BranchingStudyReport>,
        /// Full count from the independent reference.
        total: usize,
    },
    /// The first encountered feasible leaf failed independent validation.
    #[error(
        "candidate study first feasible leaf failed assignment or score validation (reported cost {cost})"
    )]
    FirstFeasible {
        /// Cost at the encountered leaf.
        cost: i128,
        /// Complete typed independent check.
        checked: Box<AssignmentCheckReport>,
    },
    /// Scored stop or work contradicts the requested deterministic budget.
    #[error("candidate study scored stop {:?} contradicts budget {budget:?}", .report.stop)]
    ScoredBudget {
        /// Budget carried by the request.
        budget: CpSolveBudget,
        /// Original typed stop and work that failed validation.
        report:
            Box<constraint_solver_conflict_graph_backend::rank_bound_study::RankBoundStudyReport>,
    },
    /// A component result contradicted the exhaustive ordered pool or count.
    #[error(
        "candidate study component proof {stop:?} disagrees with exhaustive search ({observed} observed, {total} total)"
    )]
    ComponentProof {
        /// Original component stop.
        stop: ComponentPrefixStop,
        /// Whole-product assignments popped by the merge.
        observed: u64,
        /// Distinct feasible assignments found by the exhaustive oracle.
        total: usize,
    },
    /// A scored result contradicted the exhaustive ordered pool or count.
    #[error(
        "candidate study rank proof {stop:?} disagrees with exhaustive search ({observed} observed, {total} total)"
    )]
    ScoredProof {
        /// Original scored study stop.
        stop: RankBoundStudyStop,
        /// Distinct feasible assignments visited by scored traversal.
        observed: u64,
        /// Distinct feasible assignments found by the exhaustive oracle.
        total: usize,
    },
    /// A materialized component assignment index cannot travel as a portable rank.
    #[error("candidate study component assignment rank {0} cannot be represented")]
    ComponentRank(usize),
    /// A budget-stopped canonical prefix differs from the independent reference.
    #[error("candidate study canonical budget prefix differs from exhaustive reference")]
    PrefixMismatch,
}

struct StudyRun<'model> {
    problem: &'model CandidateSelectionProblem,
    iterations: NonZeroU64,
    verify: bool,
}

struct CheckedStudy {
    report: StudyReport,
    assignment_checks: Vec<AssignmentCheckReport>,
    oracle_verification: StudyOracleVerification,
}
