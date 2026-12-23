// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validation for the frozen matched selector protocol tree.

use std::collections::BTreeSet;

use super::{
    ARMS, PREDICTIONS, PROTOCOL_ID, PROTOCOL_VERSION, ProtocolError, StudyFixture, StudyProtocol,
};

#[path = "fixture_shape.rs"]
mod fixture_shape;

use fixture_shape::{OptionalShape, expected_optional_shape};

/// Validates the parsed protocol against the specified contract.
pub(super) fn validate(protocol: &StudyProtocol) -> Result<(), ProtocolError> {
    check_equal("protocol_id", PROTOCOL_ID, &protocol.protocol_id)?;
    check_equal(
        "protocol_version",
        PROTOCOL_VERSION,
        protocol.protocol_version,
    )?;
    check_exact("search_seeds", &protocol.search_seeds, (0..50).collect())?;
    check_exact(
        "sparse_graph_instance_seeds",
        &protocol.sparse_graph_instance_seeds,
        (10000..10050).collect(),
    )?;
    check_exact(
        "nqueens_start_seeds",
        &protocol.nqueens_start_seeds,
        (20000..20050).collect(),
    )?;
    check_exact(
        "scheduling_start_seeds",
        &protocol.scheduling_start_seeds,
        (30000..30050).collect(),
    )?;
    check_equal("search_rng_fork", "search", &protocol.search_rng_fork)?;
    check_equal(
        "nqueens_start_fork",
        "initial-assignment",
        &protocol.nqueens_start_fork,
    )?;
    check_equal(
        "scheduling_start_fork",
        "initial-assignment",
        &protocol.scheduling_start_fork,
    )?;
    check_exact(
        "arms",
        &protocol.arms,
        ARMS.iter().map(|arm| (*arm).to_owned()).collect(),
    )?;
    check_equal(
        "comparison_unit",
        "whole selector-plus-repair composition",
        &protocol.comparison_unit,
    )?;
    check_equal(
        "equivalence.lower_net_advantage_thousandths",
        -100,
        protocol.equivalence.lower_net_advantage_thousandths,
    )?;
    check_equal(
        "equivalence.upper_net_advantage_thousandths",
        100,
        protocol.equivalence.upper_net_advantage_thousandths,
    )?;
    check_equal(
        "equivalence.inclusive",
        true,
        protocol.equivalence.inclusive,
    )?;
    check_equal(
        "equivalence.descriptive_only",
        true,
        protocol.equivalence.descriptive_only,
    )?;
    validate_endpoints(protocol)?;
    validate_evidence(protocol)?;
    validate_rows(protocol)?;
    validate_slice(protocol)?;
    check_exact(
        "predictions",
        &protocol.predictions,
        PREDICTIONS
            .iter()
            .map(|prediction| (*prediction).to_owned())
            .collect(),
    )?;
    validate_fixtures(protocol)
}

fn validate_endpoints(protocol: &StudyProtocol) -> Result<(), ProtocolError> {
    check_equal(
        "satisfaction_endpoint.target_reached_first",
        true,
        protocol.satisfaction_endpoint.target_reached_first,
    )?;
    check_equal(
        "satisfaction_endpoint.target_iteration_indexing",
        "one-based",
        &protocol.satisfaction_endpoint.target_iteration_indexing,
    )?;
    check_equal(
        "satisfaction_endpoint.missed_target_tie_break",
        "fewer final best violations",
        &protocol.satisfaction_endpoint.missed_target_tie_break,
    )?;
    check_equal(
        "satisfaction_endpoint.tie_rule",
        "exact equality",
        &protocol.satisfaction_endpoint.tie_rule,
    )?;
    check_exact(
        "scheduling_endpoint.score",
        &protocol.scheduling_endpoint.score,
        ["violations", "worst_overshoot", "preference_violations"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    )?;
    check_equal(
        "scheduling_endpoint.tie_rule",
        "exact equality",
        &protocol.scheduling_endpoint.tie_rule,
    )
}

fn validate_evidence(protocol: &StudyProtocol) -> Result<(), ProtocolError> {
    check_equal(
        "evidence.evaluations",
        "run-start plus decided events",
        &protocol.evidence.evaluations,
    )?;
    check_equal(
        "evidence.passes",
        "lifecycle Passed events",
        &protocol.evidence.passes,
    )?;
    check_equal(
        "evidence.probes",
        "fresh ProbeMeter",
        &protocol.evidence.probes,
    )?;
    check_equal(
        "evidence.no_ops",
        "study-local repair decorator comparing candidate/current states",
        &protocol.evidence.no_ops,
    )?;
    check_equal(
        "evidence.wall_time",
        "separate diagnostic; never an endpoint tie-break",
        &protocol.evidence.wall_time,
    )?;
    check_exact(
        "evidence.unavailable_metrics",
        &protocol.evidence.unavailable_metrics,
        [
            "selected-variable reach",
            "repair-stage work",
            "selector overhead",
            "action/outcome learning",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    )?;
    check_equal(
        "evidence.ablation_scope",
        "scheduling only; unweighted RelatedWalk arity",
        &protocol.evidence.ablation_scope,
    )
}

fn validate_rows(protocol: &StudyProtocol) -> Result<(), ProtocolError> {
    check_equal("rows.comparison_rows", 1250, protocol.rows.comparison_rows)?;
    check_equal(
        "rows.scheduling_ablation_rows",
        50,
        protocol.rows.scheduling_ablation_rows,
    )?;
    check_equal("rows.expected_total", 1300, protocol.rows.expected_total)
}

fn validate_slice(protocol: &StudyProtocol) -> Result<(), ProtocolError> {
    check_equal(
        "deterministic_slice.search_seed",
        11,
        protocol.deterministic_slice.search_seed,
    )?;
    check_equal(
        "deterministic_slice.sparse_graph_instance_seed",
        10011,
        protocol.deterministic_slice.sparse_graph_instance_seed,
    )?;
    check_equal(
        "deterministic_slice.nqueens_start_seed",
        20011,
        protocol.deterministic_slice.nqueens_start_seed,
    )?;
    check_equal(
        "deterministic_slice.scheduling_start_seed",
        30011,
        protocol.deterministic_slice.scheduling_start_seed,
    )?;
    check_equal(
        "deterministic_slice.expected_rows",
        26,
        protocol.deterministic_slice.expected_rows,
    )
}

fn validate_fixtures(protocol: &StudyProtocol) -> Result<(), ProtocolError> {
    let ids: Vec<String> = protocol
        .fixtures
        .iter()
        .map(|fixture| fixture.id.clone())
        .collect();
    check_exact(
        "fixtures.ids",
        &ids,
        [
            "q5",
            "sparse-er-24",
            "declared-nqueens-16",
            "clustered-rectangles",
            "two-week",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    )?;
    let mut seen = BTreeSet::new();
    for fixture in &protocol.fixtures {
        if !seen.insert(&fixture.id) {
            return Err(ProtocolError::Duplicate {
                field: "fixtures.ids",
                value: fixture.id.clone(),
            });
        }
        validate_fixture(fixture)?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one exhaustive match keeps all five frozen fixture contracts co-located"
)]
fn validate_fixture(fixture: &StudyFixture) -> Result<(), ProtocolError> {
    check_equal(
        "fixture.stagnation",
        None::<String>,
        fixture.stagnation.clone(),
    )?;
    check_equal(
        "fixture.early_target",
        fixture.id != "two-week",
        fixture.early_target,
    )?;
    check_equal(
        "fixture.optional_fields",
        expected_optional_shape(&fixture.id)?,
        OptionalShape::from(fixture),
    )?;
    match fixture.id.as_str() {
        "q5" => {
            check_common(fixture, "graph-coloring", "queen", 5, 2, 2000, "greedy")?;
            check_equal("q5.colors", Some(5), fixture.colors)?;
            check_equal("q5.start", "monochrome", &fixture.start)?;
            check_equal("q5.target_violations", Some(0), fixture.target_violations)
        }
        "sparse-er-24" => {
            check_common(
                fixture,
                "graph-coloring",
                "erdos-renyi",
                24,
                2,
                1000,
                "greedy",
            )?;
            check_equal("sparse-er-24.colors", Some(5), fixture.colors)?;
            check_equal(
                "sparse-er-24.edge_probability_percent",
                Some(25),
                fixture.edge_probability_percent,
            )?;
            check_equal("sparse-er-24.start", "monochrome", &fixture.start)?;
            check_equal(
                "sparse-er-24.instance_seed_source",
                Some("sparse_graph_instance_seeds".to_owned()),
                fixture.instance_seed_source.clone(),
            )?;
            check_equal(
                "sparse-er-24.target_violations",
                Some(0),
                fixture.target_violations,
            )
        }
        "declared-nqueens-16" => {
            check_common(fixture, "nqueens", "declared", 16, 2, 2000, "greedy")?;
            check_equal("declared-nqueens-16.start", "random", &fixture.start)?;
            check_equal(
                "declared-nqueens-16.start_fork",
                Some("initial-assignment".to_owned()),
                fixture.start_fork.clone(),
            )?;
            check_equal(
                "declared-nqueens-16.start_seed_source",
                Some("nqueens_start_seeds".to_owned()),
                fixture.start_seed_source.clone(),
            )?;
            check_equal(
                "declared-nqueens-16.target_violations",
                Some(0),
                fixture.target_violations,
            )
        }
        "clustered-rectangles" => {
            check_common(fixture, "rectangles", "clustered", 12, 5, 3000, "greedy")?;
            check_equal("clustered-rectangles.lanes", Some(2), fixture.lanes)?;
            check_equal(
                "clustered-rectangles.variables_per_lane",
                Some(6),
                fixture.variables_per_lane,
            )?;
            check_equal("clustered-rectangles.width", Some(4), fixture.width)?;
            check_equal("clustered-rectangles.height", Some(4), fixture.height)?;
            check_equal("clustered-rectangles.gap", Some(2), fixture.gap)?;
            check_equal("clustered-rectangles.stride", Some(6), fixture.stride)?;
            check_equal(
                "clustered-rectangles.separation",
                Some("vertical-disjoint".to_owned()),
                fixture.separation.clone(),
            )?;
            check_equal(
                "clustered-rectangles.start",
                "fixed-canonical",
                &fixture.start,
            )?;
            check_equal(
                "clustered-rectangles.target_violations",
                Some(0),
                fixture.target_violations,
            )
        }
        "two-week" => {
            check_common(
                fixture,
                "scheduling",
                "two_week",
                0,
                3,
                2000,
                "late-acceptance",
            )?;
            check_equal("two-week.start", "random", &fixture.start)?;
            check_equal(
                "two-week.start_fork",
                Some("initial-assignment".to_owned()),
                fixture.start_fork.clone(),
            )?;
            check_equal(
                "two-week.start_seed_source",
                Some("scheduling_start_seeds".to_owned()),
                fixture.start_seed_source.clone(),
            )?;
            check_equal(
                "two-week.late_acceptance_history",
                Some(50),
                fixture.late_acceptance_history,
            )?;
            check_equal(
                "two-week.target_violations",
                None::<u16>,
                fixture.target_violations,
            )
        }
        _ => Err(ProtocolError::Mismatch {
            field: "fixtures.ids",
        }),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the common fixture tuple is the protocol's compact comparison surface"
)]
fn check_common(
    fixture: &StudyFixture,
    family: &str,
    instance: &str,
    order: u16,
    destroy_size: u16,
    budget_iterations: u64,
    acceptance: &str,
) -> Result<(), ProtocolError> {
    check_equal("fixture.family", family, &fixture.family)?;
    check_equal("fixture.instance", instance, &fixture.instance)?;
    if order == 0 {
        check_equal("fixture.order", None::<u16>, fixture.order)?;
    } else {
        check_equal("fixture.order", Some(order), fixture.order)?;
    }
    check_equal("fixture.destroy_size", destroy_size, fixture.destroy_size)?;
    check_equal(
        "fixture.budget_iterations",
        budget_iterations,
        fixture.budget_iterations,
    )?;
    check_equal("fixture.acceptance", acceptance, &fixture.acceptance)
}

fn check_exact<T>(field: &'static str, actual: &T, expected: T) -> Result<(), ProtocolError>
where
    T: PartialEq,
{
    if *actual == expected {
        Ok(())
    } else {
        Err(ProtocolError::Mismatch { field })
    }
}

fn check_equal<T>(field: &'static str, expected: T, actual: T) -> Result<(), ProtocolError>
where
    T: PartialEq,
{
    check_exact(field, &actual, expected)
}
