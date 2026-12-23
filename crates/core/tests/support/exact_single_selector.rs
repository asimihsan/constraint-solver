// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact one-child-selector transcript fixture.

#![allow(dead_code, reason = "each integration binary uses one helper shape")]

use constraint_solver_core::*;

/// Builds the canonical one-attempt transcript used by selector fixtures.
pub fn select_result(
    neighborhood: Option<Neighborhood>,
    selector_id: &str,
    ordinal: u64,
) -> OperatorSelectionAttemptResult {
    let selected = neighborhood.is_some();
    let name = neighborhood
        .as_ref()
        .map_or("selector:exhausted", |value| value.name.as_str());
    let action = LnsOperatorAction::new(
        format!("operator:{name}"),
        DestroyOperatorKind::selector(selector_id),
    );
    let attempt = OperatorSelectionAttemptRecord {
        selection_record: OperatorSelectionRecord {
            operator_id: action.operator_id.clone(),
            eligibility: if selected {
                OperatorEligibility::Eligible
            } else {
                OperatorEligibility::Ineligible {
                    reason: OperatorIneligibilityReason::SelectorReturnedNoNeighborhood,
                }
            },
            static_weight: 1,
            current_weight: 1,
            probability_per_mille: 1_000,
            segment: OperatorSegmentEvidence::default(),
            latest_reaction: None,
            ucb: None,
            dirichlet: None,
            selected,
        },
        action,
        occurrence: OperatorSelectionVisitOccurrence {
            kind: OperatorSelectionVisitKind::Selected,
            selection_ordinal: ordinal,
            sweep_round: None,
            record_index: 0,
        },
        outcome: if selected {
            OperatorSelectionAttemptOutcomeDraft::Selected
        } else {
            OperatorSelectionAttemptOutcomeDraft::Ineligible {
                reason: OperatorVisitIneligibleReason::SelectorReturnedNoNeighborhood,
            }
        },
        selected_receipt: neighborhood.as_ref().map(|value| {
            SelectedNeighborhoodReceipt::new(
                OperatorSelectionVisitOccurrence {
                    kind: OperatorSelectionVisitKind::Selected,
                    selection_ordinal: ordinal,
                    sweep_round: None,
                    record_index: 0,
                },
                value,
            )
        }),
        domain_evidence: Vec::new(),
    };
    OperatorSelectionAttemptResult {
        neighborhood,
        transcript: OperatorSelectionTranscript {
            selection_ordinal: ordinal,
            attempts: vec![attempt],
        },
        policy_error: None,
    }
}

/// Builds a canonical sweep transcript aligned with the supplied neighborhoods.
pub fn sweep_result(
    neighborhoods: Vec<Neighborhood>,
    selector_id: &str,
    ordinal: u64,
) -> OperatorSelectionSweepResult {
    let attempts = (0_u64..)
        .zip(&neighborhoods)
        .map(|(record_index, neighborhood)| {
            let action = LnsOperatorAction::new(
                format!("operator:{}", neighborhood.name),
                DestroyOperatorKind::selector(selector_id),
            );
            OperatorSelectionAttemptRecord {
                selection_record: OperatorSelectionRecord {
                    operator_id: action.operator_id.clone(),
                    eligibility: OperatorEligibility::Eligible,
                    static_weight: 1,
                    current_weight: 1,
                    probability_per_mille: 1_000,
                    segment: OperatorSegmentEvidence::default(),
                    latest_reaction: None,
                    ucb: None,
                    dirichlet: None,
                    selected: true,
                },
                action,
                occurrence: OperatorSelectionVisitOccurrence {
                    kind: OperatorSelectionVisitKind::Sweep,
                    selection_ordinal: ordinal,
                    sweep_round: Some(0),
                    record_index,
                },
                outcome: OperatorSelectionAttemptOutcomeDraft::Selected,
                selected_receipt: Some(SelectedNeighborhoodReceipt::new(
                    OperatorSelectionVisitOccurrence {
                        kind: OperatorSelectionVisitKind::Sweep,
                        selection_ordinal: ordinal,
                        sweep_round: Some(0),
                        record_index,
                    },
                    neighborhood,
                )),
                domain_evidence: Vec::new(),
            }
        })
        .collect();
    OperatorSelectionSweepResult {
        neighborhoods,
        transcript: OperatorSelectionTranscript {
            selection_ordinal: ordinal,
            attempts,
        },
    }
}
