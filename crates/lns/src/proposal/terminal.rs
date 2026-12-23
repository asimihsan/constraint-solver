// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

mod facts;

pub use facts::{
    AccountingRejectionFacts, ActionFacts, CompletionErrorFacts, PrefixErrorFacts,
    ProposalProgressFacts, ProposalTerminalFacts, RelationPrefixFacts,
};

use crate::event::{CandidateOrdinal, StateOrdinal};
use crate::relation::{
    CandidateRelations, CandidateRelationsCompletionError, CandidateRelationsPrefix,
    CandidateRelationsPrefixError, OrderedValues,
};
use crate::search::Problem;
use crate::work::{LiveAccountingRejectionEvidence, LivePhaseStop};

pub(super) type SelectionCompositionErrorFor<P> = crate::work::SelectionCompositionError<
    <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
    <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as crate::work::PhaseSpec<
        crate::work::SelectionSlot,
    >>::Used,
    <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::CompositionCause,
>;

use super::{ActionCapability, ProposalData, ProposalRoot, UnavailableAction};

type WorkStop<'menu, P> = LivePhaseStop<<P as Problem>::Work, ProposalRoot<'menu, P>>;
type AccountingRejection<'menu, P> =
    LiveAccountingRejectionEvidence<<P as Problem>::Work, ProposalRoot<'menu, P>>;
type Relations<P> = CandidateRelations<
    <P as Problem>::RequestAtom,
    <P as Problem>::RealizedAtom,
    <P as Problem>::DecisionAtom,
    <P as Problem>::DecisionValue,
>;
type CompletionError<P> = CandidateRelationsCompletionError<
    <P as Problem>::RequestAtom,
    <P as Problem>::RealizedAtom,
    <P as Problem>::DecisionAtom,
    <P as Problem>::DecisionValue,
>;

/// Result of one consuming public proposal transition.
#[must_use]
pub enum ProposalStep<Next, Terminal> {
    /// The phase completed and the sole legal successor now owns authority.
    Advanced(Next),
    /// Work stopped, accounting rejected a report, or protocol structure was
    /// invalid. No successor authority exists.
    Terminal(Terminal),
}

/// Advances a consuming proposal stage or returns its typed terminal.
///
/// This is intentionally a macro because the early return must preserve the
/// caller's concrete `ProposalData` lifetime and problem type while each
/// consuming stage keeps its own successor type. The terminal is consumed by
/// [`ProposalTerminal::finish_empty`] (or [`ProposalTerminal::finish`] when
/// retained unavailable actions are supplied); no permit, terminal authority,
/// or typed evidence is cloned or reconstructed.
///
/// ```
/// # use constraint_solver_lns::{advance_or_finish, ProposalStep};
/// # fn example<T, E>(step: ProposalStep<T, E>) -> Result<T, E> {
/// let next = match step {
///     ProposalStep::Advanced(next) => next,
///     ProposalStep::Terminal(terminal) => return Err(terminal),
/// };
/// # Ok(next)
/// # }
/// ```
///
/// Proposal code with no retained unavailable actions uses the empty form. If
/// menu scanning has retained unavailable actions, the same vector must be
/// passed through every later transition and finally to
/// `CandidateSubmission::propose`:
///
/// ```ignore
/// let selected = advance_or_finish!(menu.select(action, used)); // empty
/// let selected = advance_or_finish!(menu.select(action, used), unavailable);
/// ```
///
/// The consuming transition itself is not cloneable:
///
/// ```compile_fail
/// use constraint_solver_lns::ProposalStep;
/// fn cannot_clone(step: ProposalStep<(), ()>) {
///     let _duplicate = step.clone();
/// }
/// ```
#[macro_export]
macro_rules! advance_or_finish {
    ($step:expr, $unavailable:expr) => {{
        match $step {
            $crate::ProposalStep::Advanced(next) => next,
            $crate::ProposalStep::Terminal(terminal) => return terminal.finish($unavailable),
        }
    }};
    ($step:expr) => {{
        match $step {
            $crate::ProposalStep::Advanced(next) => next,
            $crate::ProposalStep::Terminal(terminal) => return terminal.finish_empty(),
        }
    }};
}

/// Facts retained at the last reached proposal stage.
pub(super) enum ProposalProgress<'menu, P: Problem> {
    Unselected,
    Selected {
        action: ActionCapability<'menu, P>,
        requested: OrderedValues<P::RequestAtom>,
    },
    Realized {
        action: ActionCapability<'menu, P>,
        relations: CandidateRelationsPrefix<P::RequestAtom, P::RealizedAtom>,
    },
    RepairConstructed {
        action: ActionCapability<'menu, P>,
        relations: CandidateRelationsPrefix<P::RequestAtom, P::RealizedAtom>,
    },
    Attempted {
        action: ActionCapability<'menu, P>,
        relations: CandidateRelationsPrefix<P::RequestAtom, P::RealizedAtom>,
        ordinal: CandidateOrdinal,
        evidence: P::CandidateEvidence,
    },
    Materialized {
        action: ActionCapability<'menu, P>,
        relations: Relations<P>,
        ordinal: CandidateOrdinal,
        evidence: P::CandidateEvidence,
        state: P::State,
    },
    InvalidAction {
        action: ActionCapability<'menu, P>,
    },
    InvalidRequestedRelation {
        action: ActionCapability<'menu, P>,
        error: CandidateRelationsPrefixError<P::RequestAtom, P::RealizedAtom>,
    },
    InvalidChangedRelation {
        action: ActionCapability<'menu, P>,
        ordinal: CandidateOrdinal,
        evidence: P::CandidateEvidence,
        state: P::State,
        error: Box<CompletionError<P>>,
    },
}

/// The terminal authority retained by a stopped proposal.
pub(super) enum ProposalTerminalAuthority<'menu, P: Problem> {
    Stopped(WorkStop<'menu, P>),
    AccountingRejected(AccountingRejection<'menu, P>),
    SelectionCompositionRejected {
        stop: WorkStop<'menu, P>,
        error: SelectionCompositionErrorFor<P>,
    },
    OperatorSelectionRejected {
        stop: WorkStop<'menu, P>,
        rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
            <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
        >,
    },
    OperatorSelectionAccountingRejected {
        rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
            <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
        >,
        accounting: AccountingRejection<'menu, P>,
    },
}

/// Non-cloneable terminal proposal authority.
///
/// `finish` adds the unavailable actions observed while scanning and produces
/// the one `ProposalData` returned by `Propose`.
pub struct ProposalTerminal<'menu, P: Problem> {
    progress: ProposalProgress<'menu, P>,
    authority: ProposalTerminalAuthority<'menu, P>,
}

impl<'menu, P: Problem> ProposalTerminal<'menu, P> {
    /// Completes the proposer result without reconstructing terminal evidence.
    pub fn finish(self, unavailable: Vec<UnavailableAction<'menu, P>>) -> ProposalData<'menu, P> {
        ProposalData::terminal(self, unavailable)
    }

    /// Completes the ordinary path when no additional unavailable actions
    /// were observed while scanning the sealed menu.
    pub fn finish_empty(self) -> ProposalData<'menu, P> {
        self.finish(Vec::new())
    }

    pub(crate) fn stopped_unselected(stop: WorkStop<'menu, P>) -> Self {
        Self::stopped(ProposalProgress::Unselected, stop)
    }

    pub(crate) fn stopped_selected(
        action: ActionCapability<'menu, P>,
        requested: OrderedValues<P::RequestAtom>,
        stop: WorkStop<'menu, P>,
    ) -> Self {
        Self::stopped(ProposalProgress::Selected { action, requested }, stop)
    }

    pub(crate) fn accounting_unselected(rejection: AccountingRejection<'menu, P>) -> Self {
        Self::accounting(ProposalProgress::Unselected, rejection)
    }

    pub(crate) fn accounting_selected(
        action: ActionCapability<'menu, P>,
        requested: OrderedValues<P::RequestAtom>,
        rejection: AccountingRejection<'menu, P>,
    ) -> Self {
        Self::accounting(ProposalProgress::Selected { action, requested }, rejection)
    }

    pub(crate) fn selection_composition_unselected(
        error: SelectionCompositionErrorFor<P>,
        stop: WorkStop<'menu, P>,
    ) -> Self {
        Self {
            progress: ProposalProgress::Unselected,
            authority: ProposalTerminalAuthority::SelectionCompositionRejected { stop, error },
        }
    }

    pub(crate) fn selection_composition_selected(
        action: ActionCapability<'menu, P>,
        requested: OrderedValues<P::RequestAtom>,
        error: SelectionCompositionErrorFor<P>,
        stop: WorkStop<'menu, P>,
    ) -> Self {
        Self {
            progress: ProposalProgress::Selected { action, requested },
            authority: ProposalTerminalAuthority::SelectionCompositionRejected { stop, error },
        }
    }

    pub(crate) fn operator_selection_rejected(
        rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
            <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
        >,
        stop: WorkStop<'menu, P>,
    ) -> Self {
        Self {
            progress: ProposalProgress::Unselected,
            authority: ProposalTerminalAuthority::OperatorSelectionRejected { stop, rejection },
        }
    }

    pub(crate) fn operator_selection_accounting_rejected(
        rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
            <<<P as Problem>::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
        >,
        accounting: AccountingRejection<'menu, P>,
    ) -> Self {
        Self {
            progress: ProposalProgress::Unselected,
            authority: ProposalTerminalAuthority::OperatorSelectionAccountingRejected {
                rejection,
                accounting,
            },
        }
    }

    pub(super) fn stopped(progress: ProposalProgress<'menu, P>, stop: WorkStop<'menu, P>) -> Self {
        Self {
            progress,
            authority: ProposalTerminalAuthority::Stopped(stop),
        }
    }

    pub(super) fn accounting(
        progress: ProposalProgress<'menu, P>,
        rejection: AccountingRejection<'menu, P>,
    ) -> Self {
        Self {
            progress,
            authority: ProposalTerminalAuthority::AccountingRejected(rejection),
        }
    }

    pub(crate) fn invalid_action(
        action: ActionCapability<'menu, P>,
        stop: WorkStop<'menu, P>,
    ) -> Self {
        Self::stopped(ProposalProgress::InvalidAction { action }, stop)
    }

    pub(crate) fn invalid_requested_relation(
        action: ActionCapability<'menu, P>,
        error: CandidateRelationsPrefixError<P::RequestAtom, P::RealizedAtom>,
        stop: WorkStop<'menu, P>,
    ) -> Self {
        Self::stopped(
            ProposalProgress::InvalidRequestedRelation { action, error },
            stop,
        )
    }

    pub(crate) fn invalid_changed_relation(
        action: ActionCapability<'menu, P>,
        ordinal: CandidateOrdinal,
        evidence: P::CandidateEvidence,
        state: P::State,
        error: Box<CompletionError<P>>,
        stop: WorkStop<'menu, P>,
    ) -> Self {
        Self::stopped(
            ProposalProgress::InvalidChangedRelation {
                action,
                ordinal,
                evidence,
                state,
                error,
            },
            stop,
        )
    }

    /// Consumes every live root and terminal authority into event facts.
    ///
    /// The callback is owned by the engine and is invoked exactly when this
    /// terminal contains a genuinely materialized state. Proposal code may
    /// retain that state while the materialization phase is being charged,
    /// but it cannot mint the lifecycle occurrence itself.
    pub(crate) fn into_facts<M>(
        self,
        expected: &ProposalRoot<'_, P>,
        mut mint_materialized: M,
    ) -> ProposalTerminalFacts<P>
    where
        M: FnMut(&P::State) -> StateOrdinal,
    {
        let Self {
            progress,
            authority,
        } = self;
        let progress_facts = progress.into_facts(expected.problem, &mut mint_materialized);
        match authority {
            ProposalTerminalAuthority::Stopped(stop) => {
                facts::stopped(progress_facts, stop, expected)
            }
            ProposalTerminalAuthority::AccountingRejected(rejection) => {
                facts::accounting(progress_facts, rejection, expected)
            }
            ProposalTerminalAuthority::SelectionCompositionRejected { stop, error } => {
                facts::selection_composition(progress_facts, stop, error, expected)
            }
            ProposalTerminalAuthority::OperatorSelectionRejected { stop, rejection } => {
                facts::operator_selection(progress_facts, stop, rejection, expected)
            }
            ProposalTerminalAuthority::OperatorSelectionAccountingRejected {
                rejection,
                accounting,
            } => facts::operator_selection_accounting(
                progress_facts,
                rejection,
                accounting,
                expected,
            ),
        }
    }
}

impl<P: Problem> ProposalProgress<'_, P> {
    fn into_facts<M>(self, problem: &P, mint_materialized: &mut M) -> ProposalProgressFacts<P>
    where
        M: FnMut(&P::State) -> StateOrdinal,
    {
        match self {
            Self::Unselected => ProposalProgressFacts::Unselected,
            Self::Selected { action, requested } => ProposalProgressFacts::Selected {
                action: facts::action_facts(action),
                requested,
            },
            Self::Realized { action, relations } => ProposalProgressFacts::Realized {
                action: facts::action_facts(action),
                relations: facts::prefix_facts(relations),
            },
            Self::RepairConstructed { action, relations } => {
                ProposalProgressFacts::RepairConstructed {
                    action: facts::action_facts(action),
                    relations: facts::prefix_facts(relations),
                }
            }
            Self::Attempted {
                action,
                relations,
                ordinal,
                evidence,
            } => ProposalProgressFacts::Attempted {
                action: facts::action_facts(action),
                relations: facts::prefix_facts(relations),
                ordinal,
                evidence,
            },
            Self::Materialized {
                action,
                relations,
                ordinal,
                evidence,
                state,
            } => ProposalProgressFacts::Materialized {
                attempted: crate::search::CandidateAttemptFactsData::new(
                    action.ordinal,
                    action.evidence.clone(),
                    ordinal,
                    evidence,
                ),
                relations,
                state_ordinal: mint_materialized(&state),
                state_key: problem.state_key(&state).clone(),
            },
            Self::InvalidAction { action } => ProposalProgressFacts::InvalidAction {
                action: facts::action_facts(action),
            },
            Self::InvalidRequestedRelation { action, error } => {
                ProposalProgressFacts::InvalidRequestedRelation {
                    action: facts::action_facts(action),
                    error: facts::from_prefix_error(error),
                }
            }
            Self::InvalidChangedRelation {
                action,
                ordinal,
                evidence,
                state,
                error,
            } => ProposalProgressFacts::InvalidChangedRelation {
                action: facts::action_facts(action),
                ordinal,
                evidence,
                state_key: problem.state_key(&state).clone(),
                error: facts::from_completion_error(*error),
            },
        }
    }
}
