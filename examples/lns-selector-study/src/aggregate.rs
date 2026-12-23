// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Aggregates derived solely from retained per-run rows.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::manifest::FixtureInputs;
use crate::report::{RowError, RunRow, validate_rows};

const MATCHED_CELLS: u32 = 50;

/// A specified descriptive paired verdict.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Net paired advantage above ten percentage points.
    Beats,
    /// Net paired advantage inside the inclusive equivalence band.
    RoughlyTies,
    /// Net paired advantage below negative ten percentage points.
    Loses,
}

/// One ordered arm-pair result on one fixture.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairwiseAggregate {
    /// Fixture identity.
    pub fixture_id: String,
    /// Left-hand arm identity.
    pub left_arm: String,
    /// Right-hand arm identity.
    pub right_arm: String,
    /// Cells where the left endpoint is better.
    pub wins: u32,
    /// Cells with exactly equal primary endpoints.
    pub ties: u32,
    /// Cells where the left endpoint is worse.
    pub losses: u32,
    /// Frozen descriptive band verdict.
    pub verdict: Verdict,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct CellKey {
    fixture: String,
    search_seed: u64,
    inputs: FixtureInputs,
    destroy_size: usize,
    budget_iterations: u64,
    acceptance_id: String,
    initial_violations: u32,
    initial_quality: Vec<u32>,
}

type PairKey = (String, String, String);

#[derive(Default)]
struct Tally {
    wins: u32,
    ties: u32,
    losses: u32,
}

fn endpoint(row: &RunRow) -> Vec<u64> {
    if row.fixture_id == "two-week" {
        let mut rank = vec![u64::from(row.best_violations)];
        rank.extend(row.best_quality.iter().copied().map(u64::from));
        rank
    } else {
        row.target_iteration.map_or_else(
            || vec![1, u64::from(row.best_violations)],
            |iteration| vec![0, iteration],
        )
    }
}

fn verdict(wins: u32, losses: u32) -> Verdict {
    let net = i64::from(wins) - i64::from(losses);
    // Ten percent of the frozen fifty cells is exactly five; using counts
    // avoids a float boundary in the protocol verdict.
    if net > 5 {
        Verdict::Beats
    } else if net < -5 {
        Verdict::Loses
    } else {
        Verdict::RoughlyTies
    }
}

/// Recounts every ordered pair from raw rows and rejects unmatched cells.
pub fn derive_pairwise(rows: &[RunRow]) -> Result<Vec<PairwiseAggregate>, RowError> {
    validate_rows(rows)?;
    let mut cells: BTreeMap<CellKey, BTreeMap<String, &RunRow>> = BTreeMap::new();
    for row in rows {
        let key = CellKey {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
            inputs: row.inputs.clone(),
            destroy_size: row.destroy_size,
            budget_iterations: row.budget_iterations,
            acceptance_id: row.acceptance_id.clone(),
            initial_violations: row.initial_violations,
            initial_quality: row.initial_quality.clone(),
        };
        let arms = cells.entry(key).or_default();
        let label = row.arm_label();
        if arms.insert(label.clone(), row).is_some() {
            return Err(RowError::DuplicateArm {
                fixture: row.fixture_id.clone(),
                search_seed: row.search_seed,
                arm: label,
            });
        }
    }

    let mut counts: BTreeMap<PairKey, Tally> = BTreeMap::new();
    for (key, arms) in &cells {
        let expected_arms = if key.fixture == "two-week" { 6 } else { 5 };
        if arms.len() != expected_arms {
            return Err(RowError::UnexpectedArmCount {
                fixture: key.fixture.clone(),
                search_seed: key.search_seed,
                actual: arms.len(),
                expected: expected_arms,
            });
        }
        let values: Vec<(&String, &&RunRow)> = arms.iter().collect();
        for (left_label, left) in &values {
            for (right_label, right) in &values {
                if left_label == right_label {
                    continue;
                }
                assert_matched_inputs(left, right)?;
                let tally = counts
                    .entry((
                        key.fixture.clone(),
                        (*left_label).clone(),
                        (*right_label).clone(),
                    ))
                    .or_default();
                match endpoint(left).cmp(&endpoint(right)) {
                    Ordering::Less => tally.wins = tally.wins.saturating_add(1),
                    Ordering::Equal => tally.ties = tally.ties.saturating_add(1),
                    Ordering::Greater => tally.losses = tally.losses.saturating_add(1),
                }
            }
        }
    }

    let mut aggregates = Vec::with_capacity(counts.len());
    for ((fixture_id, left_arm, right_arm), tally) in counts {
        let Tally { wins, ties, losses } = tally;
        if wins.saturating_add(ties).saturating_add(losses) != MATCHED_CELLS {
            return Err(RowError::UnexpectedPairCellCount {
                fixture: fixture_id,
                left_arm,
                right_arm,
                actual: wins.saturating_add(ties).saturating_add(losses),
            });
        }
        aggregates.push(PairwiseAggregate {
            fixture_id,
            left_arm,
            right_arm,
            wins,
            ties,
            losses,
            verdict: verdict(wins, losses),
        });
    }
    Ok(aggregates)
}

fn assert_matched_inputs(left: &RunRow, right: &RunRow) -> Result<(), RowError> {
    let matched = left.inputs == right.inputs
        && left.destroy_size == right.destroy_size
        && left.budget_iterations == right.budget_iterations
        && left.acceptance_id == right.acceptance_id
        && left.initial_violations == right.initial_violations
        && left.initial_quality == right.initial_quality;
    if matched {
        Ok(())
    } else {
        Err(RowError::UnmatchedCellInputs {
            fixture: left.fixture_id.clone(),
            search_seed: left.search_seed,
        })
    }
}
