// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Cross-checks raw rows against the parsed protocol and readable fixture manifest.

use std::collections::BTreeMap;

use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

use crate::manifest::FixtureManifest;
use crate::protocol::{ARMS, StudyProtocol};
use crate::report::{RowError, RunRow, StudyTerminal, validate_rows};
use crate::runner::run_full;

#[path = "verification/initial_score.rs"]
mod initial_score;

pub use initial_score::{InitialScore, recompute_initial_score};

/// Verifies the exact 1,300-row key set, configurations, and realized inputs.
pub fn verify_study_rows(
    rows: &[RunRow],
    protocol: &StudyProtocol,
    manifest: &FixtureManifest,
) -> Result<(), RowError> {
    validate_rows(rows)?;
    let expected_rows = usize::try_from(protocol.rows.expected_total).unwrap_or(usize::MAX);
    if rows.len() != expected_rows {
        return Err(RowError::UnexpectedRowCount {
            actual: rows.len(),
            expected: expected_rows,
        });
    }
    let mut cells: BTreeMap<(&str, u64), Vec<&RunRow>> = BTreeMap::new();
    for row in rows {
        if row.protocol != *protocol {
            return Err(RowError::ProtocolIdentityMismatch {
                fixture: row.fixture_id.clone(),
                search_seed: row.search_seed,
            });
        }
        if !protocol.search_seeds.contains(&row.search_seed) {
            return Err(RowError::SearchSeedOutsideProtocol {
                fixture: row.fixture_id.clone(),
                search_seed: row.search_seed,
            });
        }
        verify_run_binding(row, manifest)?;
        cells
            .entry((row.fixture_id.as_str(), row.search_seed))
            .or_default()
            .push(row);
    }
    let expected_cells = protocol
        .fixtures
        .len()
        .saturating_mul(protocol.search_seeds.len());
    if cells.len() != expected_cells {
        return Err(RowError::UnexpectedCellCount {
            actual: cells.len(),
            expected: expected_cells,
        });
    }
    for ((fixture, _seed), cell_rows) in cells {
        verify_arm_set(fixture, &cell_rows)?;
    }
    Ok(())
}

/// Verifies a retained full study by rerunning every 1,300 cells and
/// comparing every row field except wall-clock timing.
///
/// Structural validation is intentionally separate from this production
/// check: format-only consumers can inspect a bundle without executing the
/// study, while publication and rendering must prove that retained outcomes
/// came from the current runner.
pub fn verify_production_rows(
    rows: &[RunRow],
    protocol: &StudyProtocol,
    manifest: &FixtureManifest,
) -> Result<(), RowError> {
    verify_study_rows(rows, protocol, manifest)?;
    let rerun = run_full(protocol);
    if rerun.len() != rows.len() {
        return Err(RowError::ProductionReplayMismatch {
            fixture: "<study>".to_owned(),
            search_seed: 0,
            arm: format!("row-count:{}:rerun:{}", rows.len(), rerun.len()),
        });
    }
    for (retained, expected) in rows.iter().zip(rerun) {
        let mut retained_without_timing = retained.clone();
        let mut expected_without_timing = expected;
        retained_without_timing.wall_time_ns = 0;
        expected_without_timing.wall_time_ns = 0;
        if retained_without_timing != expected_without_timing {
            return Err(RowError::ProductionReplayMismatch {
                fixture: retained.fixture_id.clone(),
                search_seed: retained.search_seed,
                arm: retained.arm_label(),
            });
        }
    }
    Ok(())
}

/// Verifies the protocol's exact deterministic replay slice structurally.
pub fn verify_replay_rows(
    rows: &[RunRow],
    protocol: &StudyProtocol,
    manifest: &FixtureManifest,
) -> Result<(), RowError> {
    validate_rows(rows)?;
    let expected =
        usize::try_from(protocol.deterministic_slice.expected_rows).unwrap_or(usize::MAX);
    if rows.len() != expected {
        return Err(RowError::UnexpectedRowCount {
            actual: rows.len(),
            expected,
        });
    }
    let mut cells: BTreeMap<&str, Vec<&RunRow>> = BTreeMap::new();
    for row in rows {
        if row.search_seed != protocol.deterministic_slice.search_seed {
            return Err(RowError::SearchSeedOutsideProtocol {
                fixture: row.fixture_id.clone(),
                search_seed: row.search_seed,
            });
        }
        if row.protocol != *protocol {
            return Err(RowError::ProtocolIdentityMismatch {
                fixture: row.fixture_id.clone(),
                search_seed: row.search_seed,
            });
        }
        verify_run_binding(row, manifest)?;
        cells.entry(row.fixture_id.as_str()).or_default().push(row);
    }
    if cells.len() != protocol.fixtures.len() {
        return Err(RowError::UnexpectedCellCount {
            actual: cells.len(),
            expected: protocol.fixtures.len(),
        });
    }
    for (fixture, cell_rows) in cells {
        verify_arm_set(fixture, &cell_rows)?;
    }
    Ok(())
}

fn verify_arm_set(fixture: &str, rows: &[&RunRow]) -> Result<(), RowError> {
    let mut labels: Vec<String> = rows.iter().map(|row| row.arm_label()).collect();
    labels.sort_unstable();
    let mut expected: Vec<String> = ARMS.iter().map(|arm| (*arm).to_owned()).collect();
    if fixture == "two-week" {
        expected.push("RelatedWalk:unweighted-structural-mass".to_owned());
    }
    expected.sort_unstable();
    if labels == expected {
        Ok(())
    } else {
        Err(RowError::ArmSetMismatch {
            fixture: fixture.to_owned(),
        })
    }
}

/// Verifies one row's fixture seeds, search stream, retained inputs, and start score.
pub fn verify_run_binding(row: &RunRow, manifest: &FixtureManifest) -> Result<(), RowError> {
    verify_fixture_seeds(row)?;
    verify_search_rng(row)?;
    let Some(expected_inputs) = manifest.find(&row.fixture_id, row.instance_seed, row.start_seed)
    else {
        return Err(RowError::ManifestSeedMissing {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
        });
    };
    let (generator, destroy, budget, acceptance, quality_terms) =
        fixture_configuration(&row.fixture_id).ok_or_else(|| RowError::UnknownFixture {
            fixture: row.fixture_id.clone(),
        })?;
    let matches = row.generator_id == generator
        && row.inputs == expected_inputs
        && row.destroy_size == destroy
        && row.budget_iterations == budget
        && row.acceptance_id == acceptance
        && row.initial_quality.len() == quality_terms
        && row.best_quality.len() == quality_terms;
    if !matches {
        return Err(RowError::FixtureInputMismatch {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
        });
    }
    let Some(expected_score) = recompute_initial_score(&row.inputs) else {
        return Err(RowError::FixtureInputMismatch {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
        });
    };
    if row.initial_violations != expected_score.violations
        || row.initial_quality != expected_score.quality
    {
        return Err(RowError::InitialScoreMismatch {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
            expected_violations: expected_score.violations,
            actual_violations: row.initial_violations,
            expected_quality: expected_score.quality,
            actual_quality: row.initial_quality.clone(),
        });
    }
    verify_terminal_semantics(row)
}

fn verify_fixture_seeds(row: &RunRow) -> Result<(), RowError> {
    let Some((expected_instance_seed, expected_start_seed)) =
        expected_fixture_seeds(&row.fixture_id, row.search_seed)
    else {
        return Err(RowError::UnknownFixture {
            fixture: row.fixture_id.clone(),
        });
    };
    if row.instance_seed == expected_instance_seed && row.start_seed == expected_start_seed {
        return Ok(());
    }
    Err(RowError::FixtureSeedMismatch {
        fixture: row.fixture_id.clone(),
        search_seed: row.search_seed,
        expected_instance_seed,
        actual_instance_seed: row.instance_seed,
        expected_start_seed,
        actual_start_seed: row.start_seed,
    })
}

fn expected_fixture_seeds(fixture: &str, search_seed: u64) -> Option<(Option<u64>, Option<u64>)> {
    match fixture {
        "q5" | "clustered-rectangles" => Some((None, None)),
        "sparse-er-24" => Some((Some(10_000_u64.checked_add(search_seed)?), None)),
        "declared-nqueens-16" => Some((None, Some(20_000_u64.checked_add(search_seed)?))),
        "two-week" => Some((None, Some(30_000_u64.checked_add(search_seed)?))),
        _ => None,
    }
}

fn verify_search_rng(row: &RunRow) -> Result<(), RowError> {
    let expected = DeterministicRng::new(row.search_seed)
        .fork("search")
        .evidence();
    if row.rng.algorithm == expected.algorithm
        && row.rng.seed == expected.seed
        && row.rng.stream_id == expected.stream_id
    {
        return Ok(());
    }
    let mut actual = row.rng.clone();
    actual.draws = 0;
    Err(RowError::SearchRngMismatch {
        fixture: row.fixture_id.clone(),
        search_seed: row.search_seed,
        expected: Box::new(expected),
        actual: Box::new(actual),
    })
}

fn fixture_configuration(fixture: &str) -> Option<(&'static str, usize, u64, &'static str, usize)> {
    match fixture {
        "q5" => Some(("queen-graph-v1:side=5:colours=5", 2, 2_000, "greedy", 0)),
        "sparse-er-24" => Some((
            "erdos-renyi-pair-order-v1:order=24:percent=25:colours=5",
            2,
            1_000,
            "greedy",
            0,
        )),
        "declared-nqueens-16" => Some(("declared-n-queens-v1:side=16", 2, 2_000, "greedy", 0)),
        "clustered-rectangles" => Some((
            "clustered-rectangle-path-v1:lanes=6,6:width=4:height=4:gap=2",
            5,
            3_000,
            "greedy",
            0,
        )),
        "two-week" => Some((
            "two-week-employee-scheduling-v1",
            3,
            2_000,
            "late-acceptance-history-50",
            2,
        )),
        _ => None,
    }
}

fn verify_terminal_semantics(row: &RunRow) -> Result<(), RowError> {
    let target_recorded = row.target_iteration.is_some();
    if target_recorded != (row.best_violations == 0) {
        return Err(RowError::TargetScoreMismatch {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
        });
    }
    let terminal_matches = if row.fixture_id == "two-week" {
        matches!(row.terminal, StudyTerminal::BudgetExhausted)
    } else {
        target_recorded == matches!(row.terminal, StudyTerminal::TargetReached { .. })
    };
    if terminal_matches {
        Ok(())
    } else {
        Err(RowError::CanonicalTerminalMismatch {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
        })
    }
}
