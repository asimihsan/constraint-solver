// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Emit a version-scoped canonical digest for cross-profile determinism checks.

use std::{
    io::Write as _,
    num::{NonZeroU64, NonZeroUsize},
};

use constraint_solver_core::{
    CandidateCost, CandidateRef, CandidateSelectionBackend as _, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest,
    CandidateSelectionProblem, CandidateSelectionSolveRequest, CpSolveBudget,
    ValidatedCandidateModel,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;
use serde::Serialize;

// Bumped when the serialized budget projection changes from the retired
// scalar search-cycle payload to the current tagged total/split payload.
const SCHEMA_VERSION: u32 = 2;
const ENGINE_VERSION: &str = concat!(
    "constraint-solver-pumpkin-backend-",
    env!("CARGO_PKG_VERSION"),
    ":pumpkin-0.5.0:search-cycle-v2-tagged-budget"
);
const SOLVER_SEED: u64 = 42;

#[derive(Serialize)]
struct DeterminismEnvelope<T> {
    schema_version: u32,
    engine_version: &'static str,
    solver_seed: u64,
    budget: constraint_solver_core::CpSolveBudgetProjection,
    report: T,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let budget =
        CpSolveBudget::search_cycle_limit(NonZeroU64::new(10_000).unwrap_or(NonZeroU64::MIN));
    let problem = problem();
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(&problem)?)
        .budget(budget)
        .pool(CandidateSelectionPoolRequest::new(
            NonZeroUsize::new(3).unwrap_or(NonZeroUsize::MIN),
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let report = PumpkinCandidateSelectionBackend
        .solve_request(request)
        .into_pool_report();
    let envelope = DeterminismEnvelope {
        schema_version: SCHEMA_VERSION,
        engine_version: ENGINE_VERSION,
        solver_seed: SOLVER_SEED,
        budget: budget.projection(),
        report: report.deterministic_projection(),
    };
    let canonical = serde_json::to_vec(&envelope)?;
    writeln!(
        std::io::stdout().lock(),
        "{}",
        blake3::hash(&canonical).to_hex()
    )?;
    Ok(())
}

fn problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("deterministic-pool")
        .with_item(CandidateSelectionItem::new(
            "route:a",
            vec![candidate("path:upper"), candidate("path:lower")],
        ))
        .with_item(CandidateSelectionItem::new(
            "route:b",
            vec![candidate("path:upper"), candidate("path:lower")],
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("route:a", "path:lower"),
            "a-lower",
            1,
            1,
            "prefer upper for a",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("route:b", "path:lower"),
            "b-lower",
            1,
            2,
            "prefer upper for b",
        ))
}

fn candidate(id: &str) -> CandidateSelectionCandidate {
    CandidateSelectionCandidate::new(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_envelope_records_current_tagged_budget_projection() {
        let budget = CpSolveBudget::search_cycle_limit(
            NonZeroU64::new(7).expect("test budget must be nonzero"),
        );
        let value = serde_json::to_value(DeterminismEnvelope {
            schema_version: SCHEMA_VERSION,
            engine_version: ENGINE_VERSION,
            solver_seed: SOLVER_SEED,
            budget: budget.projection(),
            report: serde_json::json!({}),
        })
        .expect("determinism envelope should serialize");
        assert_eq!(value["schema_version"], serde_json::json!(2));
        let manifest = include_str!("../../../Cargo.toml");
        for package in [
            "pumpkin-core",
            "pumpkin-constraints",
            "pumpkin-conflict-resolvers",
        ] {
            let version = manifest
                .lines()
                .filter_map(|line| line.split_once('='))
                .find(|(name, _)| name.trim() == package)
                .and_then(|(_, version)| version.trim().strip_prefix("\"="))
                .and_then(|version| version.strip_suffix('"'))
                .expect("workspace must pin each Pumpkin library exactly");
            let expected = format!(
                "constraint-solver-pumpkin-backend-{}:pumpkin-{version}:search-cycle-v2-tagged-budget",
                env!("CARGO_PKG_VERSION"),
            );
            assert_eq!(
                value["engine_version"], expected,
                "{package} version differs"
            );
        }
        assert_eq!(
            value["budget"]["value"]["SearchCycles"]["Total"],
            serde_json::json!(7)
        );
    }
}
