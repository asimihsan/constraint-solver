// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Manifest dispatch for checked candidate-selection replays.

mod authority;

use std::{
    fs, io,
    num::{NonZeroU64, NonZeroUsize},
    path::{Path, PathBuf},
};

use constraint_solver_cli::candidate_replay::{CandidateSelectionReplay, ReplayError};
use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_core::{
    CandidateSelectionBackend as _, CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest,
    CandidateSelectionPoolStatus, CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CpSolveBudget, DeterministicCandidateSelectionPoolReport, SmallCandidateSelectionBackend,
    ValidatedCandidateModel,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;
use serde::Deserialize;
use thiserror::Error;

use super::{
    families::BenchmarkCaseOutcome,
    manifest::{BenchmarkBudgetRecord, BenchmarkCase, CoverageRole, ExpectedStatus},
};
pub(super) use authority::ReplayCaseReport;
use authority::{check_report, proof_status};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReplayPoolOptions {
    capacity: NonZeroU64,
    policy: ReplayPolicy,
    expected_status: CandidateSelectionPoolStatus,
    unsupported_cause: Option<UnsupportedCause>,
    oracle_assignment_limit: Option<NonZeroU64>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum ReplayPolicy {
    CanonicalAssignmentOrder,
    AssignmentCoverage,
}

impl From<ReplayPolicy> for CandidateSelectionPoolPolicy {
    fn from(policy: ReplayPolicy) -> Self {
        match policy {
            ReplayPolicy::CanonicalAssignmentOrder => Self::CanonicalAssignmentOrder,
            ReplayPolicy::AssignmentCoverage => Self::AssignmentCoverage,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum UnsupportedCause {
    Budget,
    PoolPolicy,
    NegativeUnaryContribution,
    NegativeTupleContribution,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReplayBackend {
    Small,
    ConflictGraph,
    Pumpkin,
}

impl ReplayBackend {
    fn from_label(label: &str) -> Option<Self> {
        match label {
            "small" => Some(Self::Small),
            "conflict-graph" => Some(Self::ConflictGraph),
            "pumpkin" => Some(Self::Pumpkin),
            _ => None,
        }
    }

    fn solve(
        self,
        request: CandidateSelectionSolveRequest,
    ) -> DeterministicCandidateSelectionPoolReport {
        match self {
            Self::Small => SmallCandidateSelectionBackend.solve_request(request),
            Self::ConflictGraph => ConflictGraphCandidateSelectionBackend.solve_request(request),
            Self::Pumpkin => PumpkinCandidateSelectionBackend.solve_request(request),
        }
        .into_pool_report()
        .deterministic_projection()
    }
}

pub(super) struct ReplayCaseRequest {
    backend: ReplayBackend,
    budget: CpSolveBudget,
    pool: CandidateSelectionPoolRequest,
    expected_pool_status: CandidateSelectionPoolStatus,
    unsupported_cause: Option<UnsupportedCause>,
    oracle_assignment_limit: Option<NonZeroU64>,
}

#[derive(Debug, Error)]
pub(crate) enum ReplayCaseError {
    #[error(
        "candidate replay case {case} cannot combine data_path {path} with another model source"
    )]
    AmbiguousSource { case: String, path: PathBuf },
    #[error("candidate replay case {case} needs a nonempty relative data_path, got {path}")]
    Path { case: String, path: PathBuf },
    #[error("data_path on case {case} requires the candidate-selection family, got {family}")]
    Family { case: String, family: String },
    #[error("candidate replay case {case} has unsupported backend {backend:?}")]
    Backend { case: String, backend: String },
    #[error("candidate replay case {case} needs checker candidate-assignment, got {checker:?}")]
    Checker { case: String, checker: String },
    #[error("candidate replay case {case} is missing candidate_pool options")]
    MissingPool { case: String },
    #[error("candidate replay case {case} cannot represent capacity {capacity} on this target")]
    Capacity { case: String, capacity: NonZeroU64 },
    #[error("candidate replay case {case} has invalid budget {budget:?}")]
    Budget { case: String, budget: String },
    #[error(
        "candidate replay case {case} disagrees about an unsupported outcome: {status:?}, {pool:?}, {cause:?}"
    )]
    UnsupportedContract {
        case: String,
        status: ExpectedStatus,
        pool: CandidateSelectionPoolStatus,
        cause: Option<UnsupportedCause>,
    },
    #[error(
        "candidate replay case {case} must pair oracle_id = small-exhaustive with an explicit oracle limit, got {oracle:?} and {limit:?}"
    )]
    OracleOptions {
        case: String,
        oracle: Option<String>,
        limit: Option<NonZeroU64>,
    },
    #[error(
        "candidate replay case {case} claims optimality coverage with expected status {status:?}"
    )]
    OptimalityStatus {
        case: String,
        status: ExpectedStatus,
    },
    #[error("candidate replay case {case} uses Small as both backend and exhaustive oracle")]
    SelfOracle { case: String },
    #[error("candidate replay case {case} needs an exhaustive oracle for {status:?} and {pool:?}")]
    OracleRequired {
        case: String,
        status: ExpectedStatus,
        pool: CandidateSelectionPoolStatus,
    },
    #[error("cannot read candidate replay {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot load candidate replay {path}: {source}")]
    Load { path: PathBuf, source: ReplayError },
    #[error(
        "candidate replay case {case} reference search size {product:?} exceeds its oracle limit {limit}"
    )]
    OracleSize {
        case: String,
        product: Option<u128>,
        limit: NonZeroU64,
    },
    #[error("candidate replay case {case} cannot prepare oracle model: {source}")]
    OracleModel {
        case: String,
        source: constraint_solver_core::CandidateSelectionValidationError,
    },
    #[error("candidate replay case {case} returned status {observed:?}, expected {expected:?}")]
    Status {
        case: String,
        observed: CandidateSelectionStatus,
        expected: ExpectedStatus,
    },
    #[error("candidate replay case {case} returned pool {observed:?}, expected {expected:?}")]
    PoolStatus {
        case: String,
        observed: CandidateSelectionPoolStatus,
        expected: CandidateSelectionPoolStatus,
    },
    #[error("candidate replay case {case} rank {rank} failed feasibility or score verification")]
    Assignment { case: String, rank: u64 },
    #[error("candidate replay case {case} lacks matching budget stop evidence for {budget:?}")]
    BudgetStop { case: String, budget: CpSolveBudget },
    #[error("candidate replay case {case} lacks expected unsupported evidence for {expected:?}")]
    UnsupportedEvidence {
        case: String,
        expected: UnsupportedCause,
    },
    #[error(
        "candidate replay case {case} does not match the exhaustive reference for {comparison}"
    )]
    OracleMismatch {
        case: String,
        comparison: &'static str,
    },
}

pub(super) fn validate_case(
    case: &BenchmarkCase,
    data_path: &str,
) -> Result<ReplayCaseRequest, ReplayCaseError> {
    let case_id = || case.case_id.clone();
    let path = Path::new(data_path);
    if case.model_path.is_some() || case.fixture_id.is_some() || case.inline_fixture.is_some() {
        return Err(ReplayCaseError::AmbiguousSource {
            case: case_id(),
            path: path.into(),
        });
    }
    if data_path.trim().is_empty() || !path.is_relative() {
        return Err(ReplayCaseError::Path {
            case: case_id(),
            path: path.into(),
        });
    }
    if case.family != "candidate-selection" {
        return Err(ReplayCaseError::Family {
            case: case_id(),
            family: case.family.clone(),
        });
    }
    if case.checker != "candidate-assignment" {
        return Err(ReplayCaseError::Checker {
            case: case_id(),
            checker: case.checker.clone(),
        });
    }
    let backend =
        ReplayBackend::from_label(&case.backend).ok_or_else(|| ReplayCaseError::Backend {
            case: case_id(),
            backend: case.backend.clone(),
        })?;
    let options = case
        .candidate_pool
        .ok_or_else(|| ReplayCaseError::MissingPool { case: case_id() })?;
    let capacity = usize::try_from(options.capacity.get())
        .ok()
        .and_then(NonZeroUsize::new)
        .ok_or_else(|| ReplayCaseError::Capacity {
            case: case_id(),
            capacity: options.capacity,
        })?;
    let budget = replay_budget(case)?;

    let unsupported = case.expected_status == ExpectedStatus::Unsupported;
    if unsupported != options.unsupported_cause.is_some()
        || unsupported != (options.expected_status == CandidateSelectionPoolStatus::Unsupported)
    {
        return Err(ReplayCaseError::UnsupportedContract {
            case: case_id(),
            status: case.expected_status,
            pool: options.expected_status,
            cause: options.unsupported_cause,
        });
    }
    let oracle_assignment_limit = match (case.oracle_id.as_deref(), options.oracle_assignment_limit)
    {
        (None, None) => None,
        (Some("small-exhaustive"), Some(limit)) if !unsupported => Some(limit),
        _ => {
            return Err(ReplayCaseError::OracleOptions {
                case: case_id(),
                oracle: case.oracle_id.clone(),
                limit: options.oracle_assignment_limit,
            });
        }
    };
    if backend == ReplayBackend::Small && oracle_assignment_limit.is_some() {
        return Err(ReplayCaseError::SelfOracle { case: case_id() });
    }
    let optimality_coverage = case.coverage_role.contains(&CoverageRole::Optimality);
    if optimality_coverage && case.expected_status != ExpectedStatus::Optimal {
        return Err(ReplayCaseError::OptimalityStatus {
            case: case_id(),
            status: case.expected_status,
        });
    }
    if oracle_assignment_limit.is_none()
        && (case.expected_status == ExpectedStatus::Infeasible
            || options.expected_status == CandidateSelectionPoolStatus::Exhausted
            || optimality_coverage)
    {
        return Err(ReplayCaseError::OracleRequired {
            case: case_id(),
            status: case.expected_status,
            pool: options.expected_status,
        });
    }

    Ok(ReplayCaseRequest {
        backend,
        budget,
        pool: CandidateSelectionPoolRequest::new(capacity, options.policy.into()),
        expected_pool_status: options.expected_status,
        unsupported_cause: options.unsupported_cause,
        oracle_assignment_limit,
    })
}

fn replay_budget(case: &BenchmarkCase) -> Result<CpSolveBudget, ReplayCaseError> {
    match BenchmarkBudgetRecord::from_manifest_label(&case.budget) {
        Ok(BenchmarkBudgetRecord::Unbounded) => Some(CpSolveBudget::Unbounded),
        Ok(BenchmarkBudgetRecord::Assignments { limit }) => {
            NonZeroU64::new(limit).map(CpSolveBudget::AssignmentLimit)
        }
        Ok(BenchmarkBudgetRecord::SearchCycles { limit }) => {
            NonZeroU64::new(limit).map(CpSolveBudget::search_cycle_limit)
        }
        _ => None,
    }
    .ok_or_else(|| ReplayCaseError::Budget {
        case: case.case_id.clone(),
        budget: case.budget.clone(),
    })
}

pub(super) fn run(
    case: &BenchmarkCase,
    manifest_path: &Path,
    data_path: &str,
) -> Result<BenchmarkCaseOutcome, ReplayCaseError> {
    let request = validate_case(case, data_path)?;
    let path = manifest_path
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join(data_path);
    let bytes = fs::read(&path).map_err(|source| ReplayCaseError::Read {
        path: path.clone(),
        source,
    })?;
    let replay = CandidateSelectionReplay::from_json(&bytes)
        .map_err(|source| ReplayCaseError::Load { path, source })?;
    let model = replay.into_model();
    let problem = model.problem().clone();
    let oracle = request.oracle(case, &model)?;
    let report = request.backend.solve(
        CandidateSelectionSolveRequest::builder()
            .model(model)
            .budget(request.budget)
            .pool(request.pool)
            .build(),
    );
    let (verified, checker_status) =
        check_report(case, &request, &problem, report, oracle.as_ref())?;
    let status = observed_status(&verified.report().status);
    let objective = verified.report().solutions.first().and_then(|solution| {
        let level = solution
            .score
            .schema()
            .levels()
            .iter()
            .position(|level| level.as_str() == "cost")?;
        solution.score.values().get(level).copied()
    });
    let mut outcome =
        BenchmarkCaseOutcome::checked(status, objective, proof_status(&verified), checker_status);
    outcome.candidate_replay = Some(verified);
    Ok(outcome)
}

impl ReplayCaseRequest {
    fn oracle(
        &self,
        case: &BenchmarkCase,
        model: &ValidatedCandidateModel,
    ) -> Result<Option<DeterministicCandidateSelectionPoolReport>, ReplayCaseError> {
        let Some(limit) = self.oracle_assignment_limit else {
            return Ok(None);
        };
        let product = model.index().problem_shape().cartesian_product;
        if product.is_none_or(|value| value > u128::from(limit.get())) {
            return Err(ReplayCaseError::OracleSize {
                case: case.case_id.clone(),
                product,
                limit,
            });
        }
        let oracle_model = ValidatedCandidateModel::new(model.problem()).map_err(|source| {
            ReplayCaseError::OracleModel {
                case: case.case_id.clone(),
                source,
            }
        })?;
        Ok(Some(
            ReplayBackend::Small.solve(
                CandidateSelectionSolveRequest::builder()
                    .model(oracle_model)
                    .budget(CpSolveBudget::Unbounded)
                    .pool(self.pool)
                    .build(),
            ),
        ))
    }
}

const fn observed_status(status: &CandidateSelectionStatus) -> ExpectedStatus {
    match status {
        CandidateSelectionStatus::Optimal => ExpectedStatus::Optimal,
        CandidateSelectionStatus::Feasible => ExpectedStatus::Satisfiable,
        CandidateSelectionStatus::Infeasible => ExpectedStatus::Infeasible,
        CandidateSelectionStatus::Unsupported { .. } => ExpectedStatus::Unsupported,
        CandidateSelectionStatus::Unknown => ExpectedStatus::Unknown,
    }
}
