// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic candidate-selection workloads shared by CPU and DHAT profiling.
//!
//! This catalog deliberately exercises the objective-free exact-one/pair-conflict
//! shape.  It is independent of the serialized benchmark manifests so a profile
//! compares the same model and repetition count before and after each increment.

use std::{env, num::NonZeroU64};

use serde::{Deserialize, Serialize};

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_core::{
    CandidateSelectionBackend, CandidateSelectionPoolPolicy, CandidateSelectionPoolReport,
    CandidateSelectionPoolRequest, CandidateSelectionProblem, CandidateSelectionReport,
    CandidateSelectionSolveRequest, CpSolveBudget, CpSolveStatus, ModelIr,
    SmallCandidateSelectionBackend, SolveRequest, ValidatedCandidateModel,
    check_candidate_selection_assignment,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;

mod errors;
mod fixtures;
mod request;
mod validation;

pub use errors::ProfileError;
use fixtures::{
    dense_model, disconnected_pool_model, graph_coloring_model, late_unsat_model,
    singleton_cascade_model, singleton_conflict_model, sparse_model,
};
pub use request::{CandidateProfileRequest, PreparedCandidateProfileRun, parse_args, run_args};
use validation::{validate_ordinary_admission, validate_repetition_counts};

/// Stable workload identifiers accepted by both profiling entry points.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateProfileCase {
    /// Sparse chain of pair conflicts with many feasible assignments.
    SparseSat,
    /// Dense symmetric conflicts that still leave a feasible assignment.
    DenseSat,
    /// A singleton at the head forces a deterministic cascade down a chain.
    SingletonCascadeSat,
    /// Pair conflicts between singleton domains make the model infeasible.
    SingletonConflictUnsat,
    /// A small three-colour cycle coloring instance.
    GraphColoringSat,
    /// A four-vertex clique with only three colors.
    GraphColoringUnsat,
    /// A triangle with two colors, requiring a late branch contradiction.
    LateUnsat,
    /// Two disconnected conflicting pairs with enough assignments for K=8.
    DisconnectedPoolSat,
}

impl CandidateProfileCase {
    /// All cases in canonical command-line order.
    pub const ALL: [Self; 8] = [
        Self::SparseSat,
        Self::DenseSat,
        Self::SingletonCascadeSat,
        Self::SingletonConflictUnsat,
        Self::GraphColoringSat,
        Self::GraphColoringUnsat,
        Self::LateUnsat,
        Self::DisconnectedPoolSat,
    ];

    /// Stable case name used in artifacts and replay records.
    pub const fn name(self) -> &'static str {
        match self {
            Self::SparseSat => "sparse-sat",
            Self::DenseSat => "dense-sat",
            Self::SingletonCascadeSat => "singleton-cascade-sat",
            Self::SingletonConflictUnsat => "singleton-conflict-unsat",
            Self::GraphColoringSat => "graph-coloring-sat",
            Self::GraphColoringUnsat => "graph-coloring-unsat",
            Self::LateUnsat => "late-unsat",
            Self::DisconnectedPoolSat => "disconnected-pool-sat",
        }
    }

    /// Parses one stable case name.
    pub fn parse(value: &str) -> Result<Self, ProfileError> {
        Self::ALL
            .into_iter()
            .find(|case| case.name() == value)
            .ok_or_else(|| ProfileError::UnknownCase(value.to_owned()))
    }

    fn model(self) -> Result<ModelIr, ProfileError> {
        match self {
            Self::SparseSat => sparse_model(),
            Self::DenseSat => dense_model(),
            Self::SingletonCascadeSat => singleton_cascade_model(),
            Self::SingletonConflictUnsat => singleton_conflict_model(),
            Self::GraphColoringSat => {
                graph_coloring_model("profile-graph-coloring-sat", 4, 3, false)
            }
            Self::GraphColoringUnsat => {
                graph_coloring_model("profile-graph-coloring-unsat", 4, 3, true)
            }
            Self::LateUnsat => late_unsat_model(),
            Self::DisconnectedPoolSat => disconnected_pool_model(),
        }
    }

    const fn expected_satisfiable(self) -> bool {
        !matches!(
            self,
            Self::SingletonConflictUnsat | Self::GraphColoringUnsat | Self::LateUnsat
        )
    }
}

/// Backend selected for a profile.  `Small` is the pre-specialized baseline;
/// `Pumpkin` remains available as the wider objective-capable comparison.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateProfileBackend {
    /// Existing exhaustive backend.
    Small,
    /// Existing Pumpkin candidate-selection backend.
    Pumpkin,
    /// Specialized propagation backend.
    ConflictGraph,
}

impl CandidateProfileBackend {
    /// Stable backend name used in artifacts and replay records.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Pumpkin => "pumpkin",
            Self::ConflictGraph => "conflict-graph",
        }
    }

    /// Parses one stable backend name.
    pub fn parse(value: &str) -> Result<Self, ProfileError> {
        match value {
            "small" => Ok(Self::Small),
            "pumpkin" => Ok(Self::Pumpkin),
            "conflict-graph" => Ok(Self::ConflictGraph),
            _ => Err(ProfileError::UnknownBackend(value.to_owned())),
        }
    }
}

/// Deterministic summary emitted after a profile workload completes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateProfileSummary {
    /// Case identifier.
    pub case: &'static str,
    /// Backend identifier.
    pub backend: &'static str,
    /// Number of repeated solves.
    pub repetitions: NonZeroU64,
    /// Number of satisfiable results.
    pub feasible: u64,
    /// Number of infeasible results.
    pub infeasible: u64,
}

impl CandidateProfileSummary {
    /// Renders a compact deterministic line suitable for profile logs.
    pub fn render(&self) -> String {
        format!(
            "candidate-profile case={} backend={} repetitions={} feasible={} infeasible={}",
            self.case, self.backend, self.repetitions, self.feasible, self.infeasible
        )
    }
}

/// Runs one catalog case repeatedly with the selected backend.
pub fn run(
    case: CandidateProfileCase,
    backend: CandidateProfileBackend,
    repetitions: NonZeroU64,
) -> Result<CandidateProfileSummary, ProfileError> {
    CandidateProfileWorkload::prepare(case, backend)?.run(repetitions)
}

/// One prepared candidate profile case and backend.
///
/// Preparation builds the deterministic fixture and selects the backend once so
/// timing, CPU sampling, and allocation profiling can repeat the same public
/// solve boundary without attributing fixture construction to solver work.
pub struct CandidateProfileWorkload {
    case: CandidateProfileCase,
    backend: CandidateProfileBackend,
    model: ModelIr,
    problem: CandidateSelectionProblem,
    backend_impl: Backend,
}

impl CandidateProfileWorkload {
    /// Builds one catalog fixture and selects its backend outside the measured loop.
    pub fn prepare(
        case: CandidateProfileCase,
        backend: CandidateProfileBackend,
    ) -> Result<Self, ProfileError> {
        let model = case.model()?;
        let problem = model
            .lower_to_candidate_selection_problem()
            .map_err(|error| ProfileError::InvalidModel(format!("{error:?}")))?
            .problem;
        let backend_impl = match backend {
            CandidateProfileBackend::Small => Backend::Small(SmallCandidateSelectionBackend),
            CandidateProfileBackend::Pumpkin => Backend::Pumpkin(PumpkinCandidateSelectionBackend),
            CandidateProfileBackend::ConflictGraph => {
                Backend::ConflictGraph(ConflictGraphCandidateSelectionBackend)
            }
        };
        let admission = backend_impl.solve(&model)?;
        validate_ordinary_admission(case, backend.name(), &problem, &admission)?;
        Ok(Self {
            case,
            backend,
            model,
            problem,
            backend_impl,
        })
    }

    /// Repeats the public solve workflow over the prepared model and backend.
    pub fn run(&self, repetitions: NonZeroU64) -> Result<CandidateProfileSummary, ProfileError> {
        let mut feasible = 0;
        let mut infeasible = 0;
        for _ in 0..repetitions.get() {
            let report = if self.case == CandidateProfileCase::DisconnectedPoolSat {
                let pool = self.pool_report(
                    std::num::NonZeroUsize::new(8).unwrap_or(std::num::NonZeroUsize::MIN),
                )?;
                pool.into_report()
            } else {
                self.backend_impl.solve(&self.model)?
            };
            match report.status() {
                CpSolveStatus::Optimal | CpSolveStatus::Feasible => feasible += 1,
                CpSolveStatus::Infeasible => infeasible += 1,
                status @ (CpSolveStatus::Unknown | CpSolveStatus::Unsupported { .. }) => {
                    return Err(ProfileError::UnexpectedStatus {
                        case: self.case.name(),
                        status,
                    });
                }
            }
            std::hint::black_box(report);
        }
        validate_repetition_counts(self.case, repetitions.get(), feasible, infeasible)?;
        Ok(CandidateProfileSummary {
            case: self.case.name(),
            backend: self.backend.name(),
            repetitions,
            feasible,
            infeasible,
        })
    }

    /// Runs the public model-to-backend pool boundary and independently checks
    /// every returned assignment. This is intentionally separate from `run`
    /// so Criterion and DHAT can select the exact measured boundary.
    pub fn run_pool(
        &self,
        requested_solutions: std::num::NonZeroUsize,
    ) -> Result<CandidateSelectionPoolReport, ProfileError> {
        let report = self.pool_report(requested_solutions)?;
        if report.returned_count() != report.solutions().len() {
            return Err(ProfileError::PoolCountMismatch {
                case: self.case.name(),
                reported: report.returned_count(),
                observed: report.solutions().len(),
            });
        }
        for solution in report.solutions() {
            self.check_assignment(&self.problem, &solution.assignment, solution.rank)?;
        }
        Ok(report)
    }

    fn pool_report(
        &self,
        requested_solutions: std::num::NonZeroUsize,
    ) -> Result<CandidateSelectionPoolReport, ProfileError> {
        self.backend_impl.solve_pool(
            &self.problem,
            CpSolveBudget::unbounded(),
            requested_solutions,
        )
    }

    fn check_assignment(
        &self,
        model: &constraint_solver_core::CandidateSelectionProblem,
        assignment: &constraint_solver_core::CandidateSelectionAssignment,
        rank: u64,
    ) -> Result<(), ProfileError> {
        let check = check_candidate_selection_assignment(model, assignment, self.case.name());
        if check.valid {
            Ok(())
        } else {
            Err(ProfileError::InvalidAssignment {
                case: self.case.name(),
                backend: self.backend.name(),
                rank,
            })
        }
    }
}

/// Runs the profile command using process arguments and writes its summary.
pub fn run_from_env() -> Result<CandidateProfileSummary, ProfileError> {
    run_args(env::args_os().skip(1))
}

enum Backend {
    Small(SmallCandidateSelectionBackend),
    Pumpkin(PumpkinCandidateSelectionBackend),
    ConflictGraph(ConflictGraphCandidateSelectionBackend),
}

impl Backend {
    fn solve(&self, model: &ModelIr) -> Result<CandidateSelectionReport, ProfileError> {
        let backend: &dyn CandidateSelectionBackend = match self {
            Self::Small(backend) => backend,
            Self::Pumpkin(backend) => backend,
            Self::ConflictGraph(backend) => backend,
        };
        SolveRequest::candidate_selection(model, backend)
            .solve()
            .backend_report
            .and_then(|backend_report| match backend_report {
                constraint_solver_core::SolveBackendReport::CandidateSelection(
                    candidate_report,
                ) => Some(candidate_report),
                constraint_solver_core::SolveBackendReport::ExactCp(_) => None,
            })
            .ok_or(ProfileError::MissingBackendReport)
    }

    fn solve_pool(
        &self,
        problem: &constraint_solver_core::CandidateSelectionProblem,
        budget: CpSolveBudget,
        requested_solutions: std::num::NonZeroUsize,
    ) -> Result<CandidateSelectionPoolReport, ProfileError> {
        let backend: &dyn CandidateSelectionBackend = match self {
            Self::Small(backend) => backend,
            Self::Pumpkin(backend) => backend,
            Self::ConflictGraph(backend) => backend,
        };
        let request = CandidateSelectionSolveRequest::builder()
            .model(
                ValidatedCandidateModel::new(problem)
                    .map_err(|error| ProfileError::InvalidModel(error.to_string()))?,
            )
            .budget(budget)
            .pool(CandidateSelectionPoolRequest::new(
                requested_solutions,
                CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            ))
            .build();
        Ok(backend.solve_request(request).into_pool_report())
    }
}

#[cfg(test)]
fn solve_candidate_problem(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
) -> CandidateSelectionReport {
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).unwrap_or_else(|_| std::process::abort()))
        .budget(budget)
        .build();
    backend.solve_request(request).into_report()
}

#[cfg(test)]
mod tests;
