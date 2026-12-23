// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Typed authority joins between an exact operator visit and its proposal.

use crate::OperatorVisitParent;

/// Checks the lifecycle relationship after the proposal has joined the exact
/// producing [`OperatorVisitId`]. Selected visits own proposals from their
/// step; sweep visits already carry their exact action in the visit parent;
/// refinements are governed by their lineage rather than a copied action key.
pub(super) fn proposal_belongs_to_visit(
    parent: &OperatorVisitParent,
    proposal_step: &crate::LnsStepDecisionIdentity,
    proposal_action: Option<&crate::LnsOperatorAction>,
) -> bool {
    match parent {
        OperatorVisitParent::Neighborhood {
            step,
            occurrence:
                crate::OperatorSelectionVisitOccurrence {
                    kind: crate::OperatorSelectionVisitKind::Selected,
                    ..
                },
            action,
            ..
        } => step == proposal_step && proposal_action == Some(action.as_ref()),
        OperatorVisitParent::Neighborhood {
            action,
            occurrence:
                crate::OperatorSelectionVisitOccurrence {
                    kind: crate::OperatorSelectionVisitKind::Sweep,
                    ..
                },
            ..
        } => proposal_action == Some(action.as_ref()),
        OperatorVisitParent::ProposalRefinement { .. } => true,
        OperatorVisitParent::PreLns { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DestroyOperatorKind, LnsOperatorAction, LnsStepDecisionIdentity, OperatorSelectionRecord,
        OperatorSelectionVisitKind, OperatorSelectionVisitOccurrence, OperatorVisitParent,
        SearchStateVisitIdentity,
    };

    fn sweep_parent(action: LnsOperatorAction, record_index: u64) -> OperatorVisitParent {
        OperatorVisitParent::Neighborhood {
            step: LnsStepDecisionIdentity {
                run_id: "run:swap".into(),
                outer_iteration: 0,
                execution: crate::LnsDecisionExecutionContext::Ordinary,
                phase_instance_ordinal: None,
                trajectory_ordinal: None,
                step_decision_ordinal: 0,
            },
            occurrence: OperatorSelectionVisitOccurrence {
                kind: OperatorSelectionVisitKind::Sweep,
                selection_ordinal: 0,
                sweep_round: Some(0),
                record_index,
            },
            selection_record: Box::new(OperatorSelectionRecord {
                operator_id: action.operator_id.clone(),
                eligibility: crate::OperatorEligibility::Eligible,
                static_weight: 1,
                current_weight: 1,
                probability_per_mille: 500,
                segment: crate::OperatorSegmentEvidence {
                    index: 0,
                    event_count: 0,
                    quality_reward_sum: 0,
                    reliability_reward_sum: 0,
                },
                latest_reaction: None,
                ucb: None,
                dirichlet: None,
                selected: true,
            }),
            action: Box::new(action),
            source_visit: SearchStateVisitIdentity {
                run_id: "run:swap".into(),
                ordinal: crate::SearchStateVisitId::RUN_START,
            },
        }
    }

    #[test]
    fn sweep_action_permutation_is_rejected_even_when_visit_shape_matches() {
        let first = LnsOperatorAction::new(
            "operator:first",
            DestroyOperatorKind::domain("family:shared"),
        );
        let second = LnsOperatorAction::new(
            "operator:second",
            DestroyOperatorKind::domain("family:shared"),
        );
        let first_parent = sweep_parent(first.clone(), 0);
        let second_parent = sweep_parent(second.clone(), 1);
        let OperatorVisitParent::Neighborhood { step, .. } = &first_parent else {
            panic!("test parent is neighborhood");
        };

        assert!(proposal_belongs_to_visit(&first_parent, step, Some(&first)));
        assert!(proposal_belongs_to_visit(
            &second_parent,
            step,
            Some(&second)
        ));
        assert!(!proposal_belongs_to_visit(
            &first_parent,
            step,
            Some(&second)
        ));
        assert!(!proposal_belongs_to_visit(
            &second_parent,
            step,
            Some(&first)
        ));
    }
}
