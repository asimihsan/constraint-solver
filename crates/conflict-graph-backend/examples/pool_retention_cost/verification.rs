// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You may obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Complete-row and paired-mechanism validation for the retention matrix.

use super::super::{Coordinates, Mechanism, Row};
use constraint_solver_model::{CandidateSelectionPoolPolicy, CandidateSelectionSearchWork};

pub(super) fn verify_matrix(rows: &[Row], expected: &[Coordinates]) -> Result<(), String> {
    verify_complete_coordinate_set(rows, expected)?;
    verify_pairs(rows)?;
    verify_mechanisms(rows)
}

fn coordinate_key(coordinates: &Coordinates) -> String {
    serde_json::to_string(coordinates).expect("study coordinates serialize")
}

fn verify_complete_coordinate_set(rows: &[Row], expected: &[Coordinates]) -> Result<(), String> {
    if rows.is_empty() {
        return Err("matrix produced no rows".into());
    }
    let expected_keys = expected
        .iter()
        .map(coordinate_key)
        .collect::<std::collections::BTreeSet<_>>();
    if expected_keys.len() != expected.len() {
        return Err("matrix expectation contains duplicate coordinates".into());
    }
    let mut actual_keys = std::collections::BTreeSet::new();
    for row in rows {
        let key = coordinate_key(&row.coordinates);
        if !expected_keys.contains(&key) {
            return Err(format!(
                "unexpected matrix coordinate {:?}",
                row.coordinates
            ));
        }
        if !actual_keys.insert(key) {
            return Err(format!("duplicate matrix coordinate {:?}", row.coordinates));
        }
    }
    if actual_keys.len() != expected_keys.len() {
        let missing = expected_keys
            .difference(&actual_keys)
            .next()
            .expect("a shorter coordinate set has a missing key");
        return Err(format!("missing matrix coordinate {missing}"));
    }
    Ok(())
}

fn normalized_work(work: &CandidateSelectionSearchWork) -> CandidateSelectionSearchWork {
    let mut normalized = *work;
    normalized.pool_hamming_evaluations = 0;
    normalized.pool_hamming_coordinates = 0;
    normalized
}

fn verify_pairs(rows: &[Row]) -> Result<(), String> {
    for timing in rows
        .iter()
        .filter(|row| row.coordinates.measurement == super::super::MeasurementKind::Timing)
    {
        let matching_heaps = rows.iter().filter(|row| {
            row.coordinates.family == timing.coordinates.family
                && row.coordinates.capacity == timing.coordinates.capacity
                && row.coordinates.policy == timing.coordinates.policy
                && row.coordinates.mechanism == timing.coordinates.mechanism
                && row.coordinates.sweep == timing.coordinates.sweep
                && row.coordinates.measurement == super::super::MeasurementKind::Heap
        });
        let Some(heap) = matching_heaps.clone().next() else {
            return Err(format!("missing heap pair for {:?}", timing.coordinates));
        };
        if matching_heaps.count() != 1 {
            return Err(format!("duplicate heap pair for {:?}", timing.coordinates));
        }
        if timing.status != heap.status
            || timing.pool_status != heap.pool_status
            || timing.work != heap.work
            || timing.quality != heap.quality
        {
            return Err(format!(
                "timing/heap deterministic result mismatch for {:?}",
                timing.coordinates
            ));
        }
    }
    Ok(())
}

fn verify_mechanisms(rows: &[Row]) -> Result<(), String> {
    for timing in rows.iter().filter(|row| {
        row.coordinates.measurement == super::super::MeasurementKind::Timing
            && row.coordinates.mechanism == Mechanism::Original
    }) {
        let matching_incremental = rows.iter().filter(|row| {
            row.coordinates.family == timing.coordinates.family
                && row.coordinates.capacity == timing.coordinates.capacity
                && row.coordinates.policy == timing.coordinates.policy
                && row.coordinates.sweep == timing.coordinates.sweep
                && row.coordinates.measurement == super::super::MeasurementKind::Timing
                && row.coordinates.mechanism == Mechanism::Incremental
        });
        let Some(incremental) = matching_incremental.clone().next() else {
            return Err(format!(
                "missing incremental mechanism pair for {:?}",
                timing.coordinates
            ));
        };
        if matching_incremental.count() != 1 {
            return Err(format!(
                "duplicate incremental mechanism pair for {:?}",
                timing.coordinates
            ));
        }
        verify_mechanism_result(timing, incremental)?;
    }
    Ok(())
}

fn verify_mechanism_result(original: &Row, incremental: &Row) -> Result<(), String> {
    if original.status != incremental.status
        || original.pool_status != incremental.pool_status
        || original.quality != incremental.quality
    {
        return Err(format!(
            "mechanism result mismatch for {:?}",
            original.coordinates
        ));
    }
    match original.coordinates.policy {
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder => {
            if original.work != incremental.work {
                return Err(format!(
                    "canonical mechanism work mismatch for {:?}",
                    original.coordinates
                ));
            }
        }
        CandidateSelectionPoolPolicy::AssignmentCoverage => {
            if normalized_work(&original.work) != normalized_work(&incremental.work) {
                return Err(format!(
                    "coverage mechanism work mismatch for {:?}",
                    original.coordinates
                ));
            }
            if matches!(original.coordinates.capacity.get(), 8 | 32)
                && (original.work.pool_hamming_evaluations
                    <= incremental.work.pool_hamming_evaluations
                    || original.work.pool_hamming_coordinates
                        <= incremental.work.pool_hamming_coordinates)
            {
                return Err(format!(
                    "coverage mechanism lacks strict Hamming reduction for {:?}",
                    original.coordinates
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::super::Family;
    use super::*;
    use crate::Observations;
    use std::num::NonZeroUsize;

    fn sample_rows(
        policy: CandidateSelectionPoolPolicy,
        capacity: usize,
    ) -> (Vec<Row>, Vec<Coordinates>) {
        let mut rows = Vec::new();
        let mut expected = Vec::new();
        for (execution_order, (mechanism, measurement, repetitions)) in [
            (
                Mechanism::Original,
                super::super::MeasurementKind::Timing,
                1_usize,
            ),
            (
                Mechanism::Original,
                super::super::MeasurementKind::Heap,
                1_usize,
            ),
            (
                Mechanism::Incremental,
                super::super::MeasurementKind::Timing,
                1_usize,
            ),
            (
                Mechanism::Incremental,
                super::super::MeasurementKind::Heap,
                1_usize,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let coordinates = Coordinates {
                family: Family::Equal,
                capacity: NonZeroUsize::new(capacity).expect("positive sample capacity"),
                policy,
                mechanism,
                measurement,
                repetitions: NonZeroUsize::new(repetitions).expect("positive repetitions"),
                items: 6,
                domain: 3,
                sweep: 0,
                execution_order,
            };
            let report = super::super::super::solve(&coordinates, &coordinates.fixture());
            let quality = super::super::super::metrics::quality(&report, &coordinates)
                .expect("sample fixture has quality");
            rows.push(Row {
                status: report.status(),
                pool_status: report.pool_status(),
                work: super::super::super::work(&report).expect("sample has search work"),
                coordinates: coordinates.clone(),
                observations: Observations::InactiveAllocatorWrapperTiming {
                    warmup_solves: 1,
                    elapsed_micros: vec![1],
                },
                quality,
            });
            expected.push(coordinates);
        }
        (rows, expected)
    }

    fn replace_json_field(row: &mut Row, pointer: &str, replacement: serde_json::Value) {
        let mut value = serde_json::to_value(&*row).expect("sample row serializes");
        *value
            .pointer_mut(pointer)
            .expect("mutation pointer names an actual row field") = replacement;
        *row = serde_json::from_value(value).expect("mutated row remains typed");
    }

    fn mutate_original_rows(rows: &mut [Row], pointer: &str, replacement: serde_json::Value) {
        for row in rows
            .iter_mut()
            .filter(|row| row.coordinates.mechanism == Mechanism::Original)
        {
            replace_json_field(row, pointer, replacement.clone());
        }
    }

    #[test]
    fn coordinate_generator_is_complete_unique_and_counterbalanced() {
        let coordinates = super::super::coordinates_in_execution_order();
        assert_eq!(coordinates.len(), 288);
        let unique = coordinates
            .iter()
            .map(|coordinate| serde_json::to_string(coordinate).expect("coordinate serializes"))
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(unique.len(), coordinates.len(), "coordinates are unique");
        assert!(
            coordinates
                .windows(2)
                .all(|window| { window[1].execution_order == window[0].execution_order + 1 })
        );
        for coordinate in &coordinates {
            assert!(coordinates.iter().any(|candidate| {
                candidate.family == coordinate.family
                    && candidate.capacity == coordinate.capacity
                    && candidate.policy == coordinate.policy
                    && candidate.mechanism == coordinate.mechanism
                    && candidate.sweep == coordinate.sweep
                    && candidate.measurement != coordinate.measurement
            }));
        }
        for sweep in 0_u32..2_u32 {
            let first = coordinates
                .iter()
                .find(|coordinate| coordinate.sweep == sweep)
                .expect("sweep exists");
            assert_eq!(
                first.mechanism,
                if sweep == 0 {
                    Mechanism::Original
                } else {
                    Mechanism::Incremental
                }
            );
        }
    }

    #[test]
    fn verifier_rejects_empty_duplicate_missing_and_unexpected_coordinates() {
        let (rows, expected) = sample_rows(CandidateSelectionPoolPolicy::AssignmentCoverage, 8);
        assert!(verify_matrix(&rows, &expected).is_ok());
        assert!(verify_complete_coordinate_set(&[], &expected).is_err());

        let mut duplicate = rows.clone();
        duplicate.push(rows[0].clone());
        assert!(verify_complete_coordinate_set(&duplicate, &expected).is_err());

        let mut missing = rows.clone();
        missing.pop();
        assert!(verify_complete_coordinate_set(&missing, &expected).is_err());

        let mut unexpected = rows;
        unexpected[0].coordinates.sweep = 99;
        assert!(verify_complete_coordinate_set(&unexpected, &expected).is_err());
    }

    #[test]
    fn verifier_rejects_actual_same_mechanism_mutations() {
        for (pointer, replacement) in [
            ("/quality/assignments/0/0", serde_json::json!("mutated")),
            ("/status", serde_json::json!("Feasible")),
            ("/work/completed_assignments", serde_json::json!(1_u64)),
        ] {
            let (mut rows, expected) =
                sample_rows(CandidateSelectionPoolPolicy::AssignmentCoverage, 8);
            mutate_original_rows(&mut rows, pointer, replacement);
            assert!(
                verify_matrix(&rows, &expected).is_err(),
                "verifier must reject mutation at {pointer}"
            );
        }
    }

    #[test]
    fn verifier_requires_canonical_mechanisms_to_match_hamming_work() {
        let (mut rows, expected) =
            sample_rows(CandidateSelectionPoolPolicy::CanonicalAssignmentOrder, 8);
        assert!(verify_matrix(&rows, &expected).is_ok());
        mutate_original_rows(
            &mut rows,
            "/work/pool_hamming_evaluations",
            serde_json::json!(1_u64),
        );
        assert!(verify_matrix(&rows, &expected).is_err());
    }

    #[test]
    fn verifier_requires_strict_coverage_reduction_at_k8_and_k32() {
        for capacity in [8_usize, 32_usize] {
            let (rows, expected) =
                sample_rows(CandidateSelectionPoolPolicy::AssignmentCoverage, capacity);
            assert!(verify_matrix(&rows, &expected).is_ok());
            for increase in [0_u64, 1] {
                let mut changed = rows.clone();
                let original = changed[0].work;
                for row in changed
                    .iter_mut()
                    .filter(|row| row.coordinates.mechanism == Mechanism::Incremental)
                {
                    row.work.pool_hamming_evaluations =
                        original.pool_hamming_evaluations + increase;
                    row.work.pool_hamming_coordinates =
                        original.pool_hamming_coordinates + increase;
                }
                assert!(verify_matrix(&changed, &expected).is_err());
            }
        }
    }

    #[test]
    fn verifier_rejects_heap_only_hamming_corruption_for_both_policies() {
        for policy in [
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ] {
            let (rows, expected) = sample_rows(policy, 8);
            for field in ["pool_hamming_evaluations", "pool_hamming_coordinates"] {
                let mut changed = rows.clone();
                let heap = changed
                    .iter_mut()
                    .find(|row| row.coordinates.measurement == super::super::MeasurementKind::Heap)
                    .expect("sample retains a heap row");
                let value = serde_json::to_value(&heap.work).expect("work serializes");
                let observed = value[field].as_u64().expect("work counter is an integer");
                replace_json_field(
                    heap,
                    &format!("/work/{field}"),
                    serde_json::json!(observed + 1),
                );
                assert!(verify_matrix(&changed, &expected).is_err());
            }
        }
    }

    #[test]
    fn k2_retains_and_attributes_extra_hamming_work_without_rejecting_equal_results() {
        let (rows, expected) = sample_rows(CandidateSelectionPoolPolicy::AssignmentCoverage, 2);
        assert!(rows[2].work.pool_hamming_evaluations > rows[0].work.pool_hamming_evaluations);
        assert!(rows[2].work.pool_hamming_coordinates > rows[0].work.pool_hamming_coordinates);
        assert!(verify_matrix(&rows, &expected).is_ok());
    }
}
