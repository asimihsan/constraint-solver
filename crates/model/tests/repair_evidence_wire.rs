// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Wire and width controls for direct count operands of model-owned repair evidence.

#![cfg(not(target_arch = "wasm32"))]

use constraint_solver_model::RepairEvidence;
use proptest::prelude::*;
use serde_json::{Value, json};

fn count_evidence(count: u64) -> [(RepairEvidence, Value); 16] {
    [
        (
            RepairEvidence::ScopedCandidateSelectionItemCount { count },
            json!({"ScopedCandidateSelectionItemCount": {"count": count}}),
        ),
        (
            RepairEvidence::ScopedCandidateSelectionCandidateCount { count },
            json!({"ScopedCandidateSelectionCandidateCount": {"count": count}}),
        ),
        (
            RepairEvidence::ScopedCandidateSelectionConflictCount { count },
            json!({"ScopedCandidateSelectionConflictCount": {"count": count}}),
        ),
        (
            RepairEvidence::ScopedCandidateSelectionCostCount { count },
            json!({"ScopedCandidateSelectionCostCount": {"count": count}}),
        ),
        (
            RepairEvidence::ScopedCandidateSelectionTupleCostCount { count },
            json!({"ScopedCandidateSelectionTupleCostCount": {"count": count}}),
        ),
        (
            RepairEvidence::FrozenCandidateSelectionAssignmentCount { count },
            json!({"FrozenCandidateSelectionAssignmentCount": {"count": count}}),
        ),
        (
            RepairEvidence::CandidateSelectionFrozenConflictPrunedCandidateCount { count },
            json!({"CandidateSelectionFrozenConflictPrunedCandidateCount": {"count": count}}),
        ),
        (
            RepairEvidence::CandidateSelectionFrozenConflictPrunedPairCount { count },
            json!({"CandidateSelectionFrozenConflictPrunedPairCount": {"count": count}}),
        ),
        (
            RepairEvidence::CandidateSelectionDecisionItemCount { count },
            json!({"CandidateSelectionDecisionItemCount": {"count": count}}),
        ),
        (
            RepairEvidence::CandidateSelectionCompoundCandidateMetadataCount { count },
            json!({"CandidateSelectionCompoundCandidateMetadataCount": {"count": count}}),
        ),
        (
            RepairEvidence::RepairPoolRequestedCandidateCount { count },
            json!({"RepairPoolRequestedCandidateCount": {"count": count}}),
        ),
        (
            RepairEvidence::RepairPoolReturnedCandidateCount { count },
            json!({"RepairPoolReturnedCandidateCount": {"count": count}}),
        ),
        (
            RepairEvidence::RepairPoolDeduplicatedCandidateCount { count },
            json!({"RepairPoolDeduplicatedCandidateCount": {"count": count}}),
        ),
        (
            RepairEvidence::RepairPoolEvaluatedCandidateCount { count },
            json!({"RepairPoolEvaluatedCandidateCount": {"count": count}}),
        ),
        (
            RepairEvidence::LnsFilteredOutOfNeighborhoodAssignments { count },
            json!({"LnsFilteredOutOfNeighborhoodAssignments": {"count": count}}),
        ),
        (
            RepairEvidence::RepairAssignmentScoped {
                ignored_count: count,
            },
            json!({"RepairAssignmentScoped": {"ignored_count": count}}),
        ),
    ]
}

fn check_count_wire(count: u64) -> Result<(), TestCaseError> {
    for (evidence, expected) in count_evidence(count) {
        let encoded = serde_json::to_value(&evidence)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        prop_assert_eq!(
            &encoded,
            &expected,
            "the established wire field retains its exact count"
        );
        let decoded: RepairEvidence = serde_json::from_value(expected)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        prop_assert_eq!(
            decoded,
            evidence,
            "the wire count decodes without narrowing"
        );
    }
    Ok(())
}

#[test]
fn retained_counts_support_zero_and_values_beyond_wasm_pointer_width() {
    for count in [0, u64::from(u32::MAX) + 1, u64::MAX] {
        check_count_wire(count).expect("direct count operands preserve the full portable range");
    }
}

proptest! {
    #[test]
    fn direct_count_operands_preserve_arbitrary_exact_values(count in any::<u64>()) {
        check_count_wire(count)?;
    }
}
