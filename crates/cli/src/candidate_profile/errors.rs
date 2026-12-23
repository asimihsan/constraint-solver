// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::fmt;

use constraint_solver_core::CpSolveStatus;

use super::validation::status_name;

/// Errors from catalog parsing, model preparation, or backend execution.
#[derive(Debug)]
pub enum ProfileError {
    /// Unknown workload case.
    UnknownCase(String),
    /// Unknown backend selector.
    UnknownBackend(String),
    /// Missing command-line argument.
    MissingArgument(&'static str),
    /// Invalid command-line argument.
    InvalidArgument {
        /// Argument name.
        name: &'static str,
        /// Supplied value.
        value: String,
    },
    /// Model builder rejected a catalog fixture.
    InvalidModel(String),
    /// Backend returned a status that cannot be represented by this catalog.
    UnexpectedStatus {
        /// Case that returned the status.
        case: &'static str,
        /// Unexpected backend status.
        status: CpSolveStatus,
    },
    /// The model-first workflow did not return a candidate report.
    MissingBackendReport,
    /// Repeated solves did not all return the fixture's expected status.
    RepetitionMismatch {
        /// Case identifier.
        case: &'static str,
        /// Whether every result should be feasible.
        expected_satisfiable: bool,
        /// Requested repetitions.
        repetitions: u64,
        /// Feasible results observed.
        feasible: u64,
        /// Infeasible results observed.
        infeasible: u64,
    },
    /// A returned assignment failed the independent candidate checker.
    InvalidAssignment {
        /// Case identifier.
        case: &'static str,
        /// Backend identifier.
        backend: &'static str,
        /// Pool rank, or zero for an ordinary solve.
        rank: u64,
    },
    /// A backend returned inconsistent pool counts.
    PoolCountMismatch {
        /// Case identifier.
        case: &'static str,
        /// Reported number of returned solutions.
        reported: usize,
        /// Number of solution records present.
        observed: usize,
    },
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCase(value) => write!(f, "unknown candidate profile case: {value}"),
            Self::UnknownBackend(value) => write!(f, "unknown candidate profile backend: {value}"),
            Self::MissingArgument(name) => write!(f, "missing argument: {name}"),
            Self::InvalidArgument { name, value } => write!(f, "invalid {name} argument: {value}"),
            Self::InvalidModel(error) => write!(f, "invalid candidate profile model: {error}"),
            Self::UnexpectedStatus { case, status } => {
                write!(
                    f,
                    "{case} returned unexpected status {}",
                    status_name(status)
                )
            }
            Self::MissingBackendReport => {
                write!(f, "candidate profile workflow produced no backend report")
            }
            Self::RepetitionMismatch {
                case,
                expected_satisfiable,
                repetitions,
                feasible,
                infeasible,
            } => write!(
                f,
                "{case} expected {repetitions} {} results, observed feasible={feasible} infeasible={infeasible}",
                if *expected_satisfiable {
                    "feasible"
                } else {
                    "infeasible"
                }
            ),
            Self::InvalidAssignment {
                case,
                backend,
                rank,
            } => write!(
                f,
                "{case} backend {backend} returned an invalid assignment at rank {rank}"
            ),
            Self::PoolCountMismatch {
                case,
                reported,
                observed,
            } => write!(
                f,
                "{case} reported {reported} pool solutions but returned {observed}"
            ),
        }
    }
}

impl std::error::Error for ProfileError {}
