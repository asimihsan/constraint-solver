// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::ptr;

use crate::event::{ActionOrdinal, StateOrdinal};
use crate::search::{LegalMenu as _, Problem, SelectionUsed};
use crate::work::{
    PhaseSpec, PhaseWorkRemaining, ProtocolRejection, SelectionSlot, SelectionSpec,
    WorkPermitBinding,
};
use crate::work::{SelectionStart, SelectionTransition};

use super::{
    ProposalRoot, ProposalStep, ProposalTerminal, RunBinding, SelectedAction, UnavailableAction,
};

/// Borrow-scoped capability for one menu-owned action.
///
/// It is deliberately neither cloneable nor copyable. The sealed menu is
/// consumed by selection, so no capability can authorize two selections.
///
/// ```compile_fail
/// use constraint_solver_lns::{ActionCapability, Problem};
/// fn cannot_clone<P: Problem>(action: ActionCapability<'_, P>) {
///     let _duplicate = action.clone();
/// }
/// ```
pub struct ActionCapability<'menu, P: Problem> {
    pub(crate) binding: &'menu RunBinding,
    pub(crate) inventory: &'menu P::Inventory,
    pub(crate) current_key: &'menu P::StateKey,
    pub(crate) menu: &'menu P::Menu,
    pub(crate) evidence: &'menu P::ActionEvidence,
    pub(crate) ordinal: ActionOrdinal,
    pub(crate) index: usize,
    pub(crate) state: StateOrdinal,
}

impl<'menu, P: Problem> ActionCapability<'menu, P> {
    /// Engine-issued position in the authoritative action order.
    pub const fn ordinal(&self) -> ActionOrdinal {
        self.ordinal
    }

    /// Readable action evidence owned by the sealed menu.
    pub const fn evidence(&self) -> &'menu P::ActionEvidence {
        self.evidence
    }

    /// Records this offered action as unavailable.
    pub const fn unavailable(self, cause: super::UnavailableCause) -> UnavailableAction<'menu, P> {
        UnavailableAction {
            action: self,
            cause,
        }
    }
}

/// Iterator over engine-minted action capabilities.
pub struct Actions<'menu, P: Problem> {
    binding: &'menu RunBinding,
    inventory: &'menu P::Inventory,
    current_key: &'menu P::StateKey,
    menu: &'menu P::Menu,
    state: StateOrdinal,
    next: usize,
}

impl<'menu, P: Problem> Iterator for Actions<'menu, P>
where
    P::ActionEvidence: 'menu,
{
    type Item = ActionCapability<'menu, P>;

    fn next(&mut self) -> Option<Self::Item> {
        let index = self.next;
        let evidence = self.menu.action(index)?;
        let ordinal = u64::try_from(index).ok().map(ActionOrdinal::new)?;
        self.next += 1;
        Some(ActionCapability {
            binding: self.binding,
            inventory: self.inventory,
            current_key: self.current_key,
            menu: self.menu,
            evidence,
            ordinal,
            index,
            state: self.state,
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.menu.len().saturating_sub(self.next);
        (remaining, Some(remaining))
    }
}

impl<'menu, P: Problem> ExactSizeIterator for Actions<'menu, P> where P::ActionEvidence: 'menu {}

/// Engine-owned wrapper around one retained legal menu and selection permit.
///
/// ```compile_fail
/// use constraint_solver_lns::{Problem, ProposalMenu};
/// fn cannot_clone<P: Problem>(menu: ProposalMenu<'_, P>) {
///     let _duplicate = menu.clone();
/// }
/// ```
pub struct ProposalMenu<'menu, P: Problem> {
    pub(crate) binding: &'menu RunBinding,
    pub(crate) problem: &'menu P,
    pub(crate) inventory: &'menu P::Inventory,
    pub(crate) current_key: &'menu P::StateKey,
    pub(crate) menu: &'menu P::Menu,
    pub(crate) state: StateOrdinal,
    pub(crate) work: crate::work::SelectionStage<'menu, P::Work, ProposalRoot<'menu, P>>,
    pub(crate) arbitration: Option<
        <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as SelectionSpec>::ArbitrationUsed,
    >,
    pub(crate) portfolio_bound: bool,
}

impl<'menu, P: Problem> ProposalMenu<'menu, P> {
    /// Starts the private live work chain from the engine's current remaining
    /// allowances. Immediate selection exhaustion bypasses proposer code.
    pub(crate) fn begin(
        root: ProposalRoot<'menu, P>,
        remaining: PhaseWorkRemaining<P::Work>,
        work_binding: &'menu WorkPermitBinding,
    ) -> ProposalStep<Self, ProposalTerminal<'menu, P>> {
        let ProposalRoot {
            binding,
            problem,
            inventory,
            current_key,
            menu,
            state,
        } = root;
        let live_root = ProposalRoot {
            binding,
            problem,
            inventory,
            current_key,
            menu,
            state,
        };
        match crate::work::start(live_root, remaining, work_binding) {
            SelectionStart::Ready(work) => ProposalStep::Advanced(Self {
                binding,
                problem,
                inventory,
                current_key,
                menu,
                state,
                work,
                arbitration: None,
                portfolio_bound: false,
            }),
            SelectionStart::Stopped(stop) => {
                ProposalStep::Terminal(ProposalTerminal::stopped_unselected(stop))
            }
        }
    }

    /// Enumerates all legal actions in authoritative order.
    pub fn actions(&self) -> Actions<'menu, P> {
        Actions {
            binding: self.binding,
            inventory: self.inventory,
            current_key: self.current_key,
            menu: self.menu,
            state: self.state,
            next: 0,
        }
    }

    /// Selects exactly one capability and charges selection work.
    pub fn select(
        mut self,
        action: ActionCapability<'menu, P>,
        member_used: SelectionUsed<P>,
    ) -> ProposalStep<SelectedAction<'menu, P>, ProposalTerminal<'menu, P>> {
        if !self.issued(&action) {
            let stop = self
                .work
                .protocol_rejected(ProtocolRejection::InvalidActionCapability);
            return ProposalStep::Terminal(ProposalTerminal::invalid_action(action, stop));
        }
        let requested = self.problem.requested_scope(action.evidence());
        let composed_used = match self.compose_selection(member_used) {
            Ok(composed) => composed,
            Err(error) => {
                let stop = self
                    .work
                    .protocol_rejected(ProtocolRejection::InvalidSelectionComposition);
                return ProposalStep::Terminal(ProposalTerminal::selection_composition_selected(
                    action, requested, error, stop,
                ));
            }
        };
        match self.work.complete(composed_used) {
            Ok(SelectionTransition::Advanced(work)) => ProposalStep::Advanced(SelectedAction {
                action,
                requested,
                work,
            }),
            Ok(SelectionTransition::Stopped(stop)) => {
                ProposalStep::Terminal(ProposalTerminal::stopped_selected(action, requested, stop))
            }
            Err(rejection) => ProposalStep::Terminal(ProposalTerminal::accounting_selected(
                action,
                requested,
                rejection.into_evidence(),
            )),
        }
    }

    /// Stops after an executed selection failure.
    pub fn failed(
        mut self,
        member_used: SelectionUsed<P>,
        failure: <<P::Work as crate::work::WorkSpec>::Selection as PhaseSpec<SelectionSlot>>::Failure,
    ) -> ProposalTerminal<'menu, P> {
        let composed_used = match self.compose_selection(member_used) {
            Ok(composed) => composed,
            Err(error) => {
                let stop = self
                    .work
                    .protocol_rejected(ProtocolRejection::InvalidSelectionComposition);
                return ProposalTerminal::selection_composition_unselected(error, stop);
            }
        };
        match self.work.fail(composed_used, failure) {
            Ok(stop) => ProposalTerminal::stopped_unselected(stop),
            Err(rejection) => ProposalTerminal::accounting_unselected(rejection.into_evidence()),
        }
    }

    /// Stops when the selection precondition was not met.
    pub fn unavailable(
        mut self,
        cause: <<P::Work as crate::work::WorkSpec>::Selection as PhaseSpec<SelectionSlot>>::Precondition,
    ) -> ProposalTerminal<'menu, P> {
        let result = match self.arbitration.take() {
            Some(arbitration) => self.work.unavailable_after_work(
                <<P::Work as crate::work::WorkSpec>::Selection as SelectionSpec>::arbitration_only(
                    arbitration,
                ),
                crate::work::PhaseUnavailableCause::PreconditionFailed(cause),
            ),
            None => self.work.unavailable(cause),
        };
        match result {
            Ok(stop) => ProposalTerminal::stopped_unselected(stop),
            Err(rejection) => ProposalTerminal::accounting_unselected(rejection.into_evidence()),
        }
    }

    fn issued(&self, action: &ActionCapability<'menu, P>) -> bool {
        ptr::eq(self.binding, action.binding)
            && ptr::eq(self.inventory, action.inventory)
            && ptr::eq(self.current_key, action.current_key)
            && ptr::eq(self.menu, action.menu)
            && self.state == action.state
            && usize::try_from(action.ordinal.get()) == Ok(action.index)
            && self
                .menu
                .action(action.index)
                .is_some_and(|evidence| ptr::eq(evidence, action.evidence))
    }

    pub(crate) fn with_portfolio_arbitration(
        mut self,
        arbitration: <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as SelectionSpec>::ArbitrationUsed,
    ) -> Self {
        self.arbitration = Some(arbitration);
        self.portfolio_bound = true;
        self
    }

    pub(crate) const fn is_portfolio_bound(&self) -> bool {
        self.portfolio_bound
    }

    pub(crate) fn protocol_rejected(
        mut self,
        cause: ProtocolRejection,
    ) -> ProposalTerminal<'menu, P> {
        let Some(arbitration) = self.arbitration.take() else {
            return ProposalTerminal::stopped_unselected(self.work.protocol_rejected(cause));
        };
        let used =
            <<P::Work as crate::work::WorkSpec>::Selection as SelectionSpec>::arbitration_only(
                arbitration,
            );
        match self.work.protocol_rejected_after_work(used, cause) {
            Ok(stop) => ProposalTerminal::stopped_unselected(stop),
            Err(accounting) => ProposalTerminal::accounting_unselected(accounting.into_evidence()),
        }
    }

    pub(crate) fn operator_selection_rejected(
        self,
        rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
            <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as SelectionSpec>::ArbitrationUsed,
        >,
    ) -> ProposalTerminal<'menu, P> {
        let used =
            <<P::Work as crate::work::WorkSpec>::Selection as SelectionSpec>::arbitration_only(
                rejection.arbitration.clone(),
            );
        match self
            .work
            .protocol_rejected_after_work(used, ProtocolRejection::InvalidOperatorCapability)
        {
            Ok(stop) => ProposalTerminal::operator_selection_rejected(rejection, stop),
            Err(accounting) => ProposalTerminal::operator_selection_accounting_rejected(
                rejection,
                accounting.into_evidence(),
            ),
        }
    }

    fn compose_selection(
        &mut self,
        member: SelectionUsed<P>,
    ) -> Result<SelectionUsed<P>, super::terminal::SelectionCompositionErrorFor<P>> {
        match self.arbitration.take() {
            Some(arbitration) => {
                <<P::Work as crate::work::WorkSpec>::Selection as SelectionSpec>::compose(
                    arbitration,
                    member,
                )
            }
            None => Ok(member),
        }
    }
}
