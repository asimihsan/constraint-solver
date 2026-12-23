// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Honest exact transcript helpers for the named test selector.

pub(super) fn take_named_ordinal(
    next: &mut u64,
) -> Result<u64, constraint_solver_core::OperatorSelectionTranscriptError> {
    let ordinal = *next;
    *next = ordinal
        .checked_add(1)
        .ok_or(constraint_solver_core::OperatorSelectionTranscriptError::OccurrenceOverflow)?;
    Ok(ordinal)
}

#[expect(
    clippy::expect_used,
    reason = "the fixture's in-memory portfolio index fits in u64"
)]
pub(super) fn named_attempt(
    ordinal: u64,
    kind: constraint_solver_core::OperatorSelectionVisitKind,
    sweep_round: Option<u64>,
    record_index: usize,
    name: &str,
    neighborhood: Option<&constraint_solver_core::Neighborhood>,
) -> constraint_solver_core::OperatorSelectionAttemptRecord {
    let wire_record_index = u64::try_from(record_index).expect("fixture portfolio index");
    let selected = neighborhood.is_some();
    let action = constraint_solver_core::LnsOperatorAction::new(
        format!("operator:{name}"),
        constraint_solver_core::DestroyOperatorKind::selector("multi-repair-selector"),
    );
    constraint_solver_core::OperatorSelectionAttemptRecord {
        selection_record: constraint_solver_core::OperatorSelectionRecord {
            operator_id: action.operator_id.clone(),
            eligibility: if selected {
                constraint_solver_core::OperatorEligibility::Eligible
            } else {
                constraint_solver_core::OperatorEligibility::Ineligible {
                    reason: constraint_solver_core::OperatorIneligibilityReason::SelectorReturnedNoNeighborhood,
                }
            },
            static_weight: 1,
            current_weight: 1,
            probability_per_mille: 1_000,
            segment: constraint_solver_core::OperatorSegmentEvidence::default(),
            latest_reaction: None,
            ucb: None,
            dirichlet: None,
            selected,
        },
        action,
        occurrence: constraint_solver_core::OperatorSelectionVisitOccurrence {
            kind,
            selection_ordinal: ordinal,
            sweep_round,
            record_index: wire_record_index,
        },
        outcome: if selected {
            constraint_solver_core::OperatorSelectionAttemptOutcomeDraft::Selected
        } else {
            constraint_solver_core::OperatorSelectionAttemptOutcomeDraft::Ineligible {
                reason: constraint_solver_core::OperatorVisitIneligibleReason::SelectorReturnedNoNeighborhood,
            }
        },
        selected_receipt: neighborhood.map(|value| {
            constraint_solver_core::SelectedNeighborhoodReceipt::new(
                constraint_solver_core::OperatorSelectionVisitOccurrence {
                    kind,
                    selection_ordinal: ordinal,
                    sweep_round,
                    record_index: wire_record_index,
                },
                value,
            )
        }),
        domain_evidence: Vec::new(),
    }
}
