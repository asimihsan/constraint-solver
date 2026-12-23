// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Adapter from typed repair results to the consuming proposal chain.

use crate::advance_or_finish;
use crate::proposal::{ProposalContext, ProposalData, ProposalMenu, ProposalStep};
use crate::search::{Problem, Propose};

use super::repair::{RepairContext, SelectionContext};
use super::{
    AttemptedRepair, ConstructedRepair, DestroySize, RealizedRepair, Repair, RepairResult,
    RepairSelection,
};

/// An ordinary proposer owning one repair and its run-local workspace.
pub struct LnsProposer<R, W> {
    repair: R,
    workspace: W,
}

impl<R, W> LnsProposer<R, W> {
    /// Creates a proposer from a repair implementation and its run-local workspace.
    ///
    /// Keeping the workspace beside the repair lets repeated transactions reuse
    /// allocation without making that scratch state part of proposal evidence.
    #[must_use]
    pub const fn new(repair: R, workspace: W) -> Self {
        Self { repair, workspace }
    }
}

impl<P, R> Propose<P> for LnsProposer<R, R::Workspace>
where
    P: Problem,
    R: Repair<P>,
{
    type PolicyView = DestroySize;

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, P, Self::PolicyView>,
        menu: ProposalMenu<'menu, P>,
    ) -> ProposalData<'menu, P> {
        let destroy = *context.policy();
        let (problem, current, _policy, rng, _transaction) = context.into_parts();
        let selection = self.repair.select(
            SelectionContext {
                problem,
                current,
                destroy,
                actions: menu.actions(),
                rng,
            },
            &mut self.workspace,
        );
        let selected = match selection {
            RepairSelection::Selected { action, used } => {
                advance_or_finish!(menu.select(action, used))
            }
            RepairSelection::Failed { used, failure } => {
                return menu.failed(used, failure).finish_empty();
            }
            RepairSelection::Unavailable { cause } => {
                return menu.unavailable(cause).finish_empty();
            }
        };
        let result = self.repair.repair(
            RepairContext {
                problem,
                current,
                destroy,
                requested: selected.requested(),
                rng,
            },
            &mut self.workspace,
        );
        apply_repair_result(selected, result)
    }
}

fn realize<P: Problem>(
    selected: crate::proposal::SelectedAction<'_, P>,
    realized: RealizedRepair<P>,
) -> ProposalStep<crate::proposal::RealizedAction<'_, P>, ProposalData<'_, P>> {
    let RealizedRepair { facts, used } = realized;
    match selected.realize(facts.realized, facts.requested_to_realized, used) {
        ProposalStep::Advanced(next) => ProposalStep::Advanced(next),
        ProposalStep::Terminal(terminal) => ProposalStep::Terminal(terminal.finish_empty()),
    }
}

fn construct<P: Problem>(
    selected: crate::proposal::SelectedAction<'_, P>,
    constructed: ConstructedRepair<P>,
) -> ProposalStep<crate::proposal::RepairConstructed<'_, P>, ProposalData<'_, P>> {
    let ConstructedRepair {
        realized: realized_repair,
        used,
    } = constructed;
    let realized_action = match realize(selected, realized_repair) {
        ProposalStep::Advanced(realized_action) => realized_action,
        ProposalStep::Terminal(terminal) => return ProposalStep::Terminal(terminal),
    };
    match realized_action.repair_constructed(used) {
        ProposalStep::Advanced(next) => ProposalStep::Advanced(next),
        ProposalStep::Terminal(terminal) => ProposalStep::Terminal(terminal.finish_empty()),
    }
}

fn attempt<P: Problem>(
    selected: crate::proposal::SelectedAction<'_, P>,
    attempted: AttemptedRepair<P>,
) -> ProposalStep<crate::proposal::CandidateAttempt<'_, P>, ProposalData<'_, P>> {
    let AttemptedRepair {
        constructed: constructed_repair,
        evidence,
        used,
    } = attempted;
    let constructed_action = match construct(selected, constructed_repair) {
        ProposalStep::Advanced(constructed_action) => constructed_action,
        ProposalStep::Terminal(terminal) => return ProposalStep::Terminal(terminal),
    };
    match constructed_action.attempt(evidence, used) {
        ProposalStep::Advanced(next) => ProposalStep::Advanced(next),
        ProposalStep::Terminal(terminal) => ProposalStep::Terminal(terminal.finish_empty()),
    }
}

fn apply_repair_result<P: Problem>(
    selected: crate::proposal::SelectedAction<'_, P>,
    result: RepairResult<P>,
) -> ProposalData<'_, P> {
    match result {
        RepairResult::RealizationPassed { used } => selected.passed(used).finish_empty(),
        RepairResult::RealizationFailed { used, failure } => {
            selected.failed(used, failure).finish_empty()
        }
        RepairResult::RealizationUnavailable { cause } => {
            selected.unavailable(cause).finish_empty()
        }
        RepairResult::RepairConstructionFailed {
            realized,
            used,
            failure,
        } => match realize(selected, realized) {
            ProposalStep::Advanced(realized_action) => {
                realized_action.failed(used, failure).finish_empty()
            }
            ProposalStep::Terminal(terminal) => terminal,
        },
        RepairResult::RepairConstructionUnavailable { realized, cause } => {
            match realize(selected, realized) {
                ProposalStep::Advanced(realized_action) => {
                    realized_action.unavailable(cause).finish_empty()
                }
                ProposalStep::Terminal(terminal) => terminal,
            }
        }
        RepairResult::BackendFailed {
            constructed,
            used,
            failure,
        } => match construct(selected, constructed) {
            ProposalStep::Advanced(constructed_action) => {
                constructed_action.failed(used, failure).finish_empty()
            }
            ProposalStep::Terminal(terminal) => terminal,
        },
        RepairResult::BackendUnavailable { constructed, cause } => {
            match construct(selected, constructed) {
                ProposalStep::Advanced(constructed_action) => {
                    constructed_action.unavailable(cause).finish_empty()
                }
                ProposalStep::Terminal(terminal) => terminal,
            }
        }
        RepairResult::MaterializationFailed {
            attempted,
            used,
            failure,
        } => match attempt(selected, attempted) {
            ProposalStep::Advanced(candidate_attempt) => {
                candidate_attempt.failed(used, failure).finish_empty()
            }
            ProposalStep::Terminal(terminal) => terminal,
        },
        RepairResult::MaterializationUnavailable { attempted, cause } => {
            match attempt(selected, attempted) {
                ProposalStep::Advanced(candidate_attempt) => {
                    candidate_attempt.unavailable(cause).finish_empty()
                }
                ProposalStep::Terminal(terminal) => terminal,
            }
        }
        RepairResult::Candidate {
            attempted,
            materialized,
            used,
        } => match attempt(selected, attempted) {
            ProposalStep::Advanced(candidate_attempt) => {
                advance_or_finish!(candidate_attempt.materialize(
                    materialized.state,
                    materialized.changed,
                    materialized.changed_to_realized,
                    used,
                ))
                .propose_empty()
            }
            ProposalStep::Terminal(terminal) => terminal,
        },
    }
}
