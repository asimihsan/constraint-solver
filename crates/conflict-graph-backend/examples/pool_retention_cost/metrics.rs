// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent checked objective and descriptive retained-pool coverage.

use std::collections::BTreeSet;

use constraint_solver_model::CandidateSelectionPoolReport;
use serde::{Deserialize, Serialize};

use super::{Coordinates, Family};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent example serializes the matrix quality record"
)]
pub(super) struct Quality {
    score_values: Vec<i64>,
    assignments: Vec<Vec<String>>,
    represented_values: usize,
    represented_pairs: usize,
    minimum_hamming: Option<usize>,
    total_hamming: usize,
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent example computes the matrix quality record"
)]
pub(super) fn quality(
    report: &CandidateSelectionPoolReport,
    coordinates: &Coordinates,
) -> Result<Quality, String> {
    let mut assignments = Vec::new();
    let mut score_values = Vec::new();
    for solution in report.solutions() {
        let values = (0..coordinates.items)
            .map(|item| {
                let candidate = solution
                    .assignment
                    .get(&format!("i{item}"))
                    .ok_or_else(|| format!("missing item {item}"))?;
                candidate
                    .as_str()
                    .strip_prefix('c')
                    .ok_or("invalid candidate name")?
                    .parse::<usize>()
                    .map_err(|error| error.to_string())
            })
            .collect::<Result<Vec<_>, String>>()?;
        if values.iter().any(|value| *value >= coordinates.domain) {
            return Err("assignment selected an out-of-domain value".into());
        }
        let expected = match coordinates.family {
            Family::Equal => coordinates.items,
            Family::Mixed => values.iter().sum(),
            Family::Tuple => {
                coordinates.items
                    + values
                        .iter()
                        .enumerate()
                        .map(|(index, value)| {
                            values
                                .iter()
                                .skip(index + 1)
                                .filter(|other| *other == value)
                                .count()
                        })
                        .sum::<usize>()
            }
        };
        let expected_score = i64::try_from(expected).map_err(|error| error.to_string())?;
        if solution.score.values() != [0, expected_score] {
            return Err(format!(
                "objective mismatch: expected {expected_score}, got {:?}",
                solution.score.values()
            ));
        }
        score_values.push(expected_score);
        assignments.push(values);
    }
    if assignments.is_empty() {
        return Err("the unconstrained study fixture must yield a nonempty pool".into());
    }
    let readable_assignments = assignments
        .iter()
        .map(|assignment| {
            assignment
                .iter()
                .enumerate()
                .map(|(item, value)| format!("i{item}=c{value}"))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut represented_values = BTreeSet::new();
    let mut represented_pairs = BTreeSet::new();
    for assignment in &assignments {
        for (left, value) in assignment.iter().copied().enumerate() {
            represented_values.insert((left, value));
            for (right, other) in assignment.iter().copied().enumerate().skip(left + 1) {
                represented_pairs.insert((left, value, right, other));
            }
        }
    }
    let mut minimum_hamming = None;
    let mut total_hamming = 0;
    for (index, left) in assignments.iter().enumerate() {
        for right in assignments.iter().skip(index + 1) {
            let distance = left
                .iter()
                .zip(right)
                .filter(|(one, two)| one != two)
                .count();
            minimum_hamming =
                Some(minimum_hamming.map_or(distance, |minimum: usize| minimum.min(distance)));
            total_hamming += distance;
        }
    }
    Ok(Quality {
        score_values,
        assignments: readable_assignments,
        represented_values: represented_values.len(),
        represented_pairs: represented_pairs.len(),
        minimum_hamming,
        total_hamming,
    })
}
