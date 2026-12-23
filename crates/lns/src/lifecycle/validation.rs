// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! The engine-side validation boundary for consuming proposal data.

use std::sync::Arc;

use crate::event::{StateOccurrence, TransactionOrdinal, UnavailableActionEvidence};
use crate::proposal::{ProposalData, ProposalRoot};
use crate::search::{LegalMenu as _, Problem};

use super::transaction::ValidatedTransaction;

/// Validates the immutable run/menu portion of a proposal and retains the
/// consuming proposal data for the transaction executor. Domain candidate
/// validation happens immediately before evaluation, while the candidate's
/// private evaluation stage is still live.
pub(super) fn validate_proposal<'menu, P: Problem>(
    root: &ProposalRoot<'menu, P>,
    baseline_inventory: &Arc<P::Inventory>,
    current_occurrence: &StateOccurrence<P::StateKey>,
    transaction: TransactionOrdinal,
    proposal_data: ProposalData<'menu, P>,
) -> ValidatedTransaction<'menu, P> {
    assert!(root.binding.is_occupied(), "a run binding must be live");
    assert!(
        root.problem.inventory() == baseline_inventory.as_ref(),
        "the problem inventory must equal the run-start baseline after proposal construction"
    );
    let crate::proposal::ProposalData {
        unavailable: raw_unavailable,
        decision,
        selected_operator,
    } = proposal_data;
    let unavailable = raw_unavailable
        .into_iter()
        .map(|item| {
            let action = item.action;
            assert!(
                std::ptr::eq(root.binding, action.binding)
                    && std::ptr::eq(root.problem.inventory(), action.inventory)
                    && action.current_key == &current_occurrence.key
                    && action.state == current_occurrence.ordinal
                    && usize::try_from(action.ordinal.get()) == Ok(action.index)
                    && action.index < root.menu.len()
                    && root
                        .menu
                        .action(action.index)
                        .is_some_and(|evidence| std::ptr::eq(evidence, action.evidence)),
                "unavailable action must retain its exact run/menu/state binding"
            );
            UnavailableActionEvidence {
                action_ordinal: action.ordinal,
                action: action.evidence().clone(),
                cause: item.cause,
            }
        })
        .collect();
    let retained_proposal = ProposalData {
        unavailable: Vec::new(),
        decision,
        selected_operator: selected_operator.clone(),
    };
    ValidatedTransaction::new(
        transaction,
        current_occurrence.clone(),
        Arc::clone(baseline_inventory),
        unavailable,
        selected_operator,
        retained_proposal,
    )
}
