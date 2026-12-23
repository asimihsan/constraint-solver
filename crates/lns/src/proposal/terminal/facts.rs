// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Lifetime-free, lossless projections of terminal proposal authority.

use crate::event::{ActionOrdinal, CandidateOrdinal};
use crate::relation::{ChangedValue, OrderedValues, RelationEdges, RelationEdgesError};
use crate::search::Problem;
use crate::work::{
    BackendSlot, EvaluationSlot, MaterializationSlot, PhaseWork, PhaseWorkRemaining,
    PhaseWorkVector, RealizationSlot, RepairConstructionSlot, SelectionSlot, ValidationSlot,
    WorkAccountingError,
};

type CandidateRelationsFor<P> = crate::relation::CandidateRelations<
    <P as Problem>::RequestAtom,
    <P as Problem>::RealizedAtom,
    <P as Problem>::DecisionAtom,
    <P as Problem>::DecisionValue,
>;
type CompletionErrorFor<P> = CompletionErrorFacts<
    <P as Problem>::RequestAtom,
    <P as Problem>::RealizedAtom,
    <P as Problem>::DecisionAtom,
    <P as Problem>::DecisionValue,
>;

use super::super::ProposalRoot;

mod accounting;
mod projection;

pub(super) use accounting::accounting_rejection;
pub(super) use projection::{
    accounting, action_facts, from_completion_error, from_prefix_error, operator_selection,
    operator_selection_accounting, prefix_facts, selection_composition, stopped,
};

/// Exact operands and cause retained when portfolio selection work cannot compose.
pub(super) type SelectionCompositionErrorFacts<P> = super::SelectionCompositionErrorFor<P>;

fn consume_root<P: Problem>(actual: ProposalRoot<'_, P>, expected: &ProposalRoot<'_, P>) {
    let ProposalRoot {
        binding,
        problem,
        inventory,
        current_key,
        menu,
        state,
    } = actual;
    let matches = std::ptr::eq(binding, expected.binding)
        && std::ptr::eq(problem, expected.problem)
        && std::ptr::eq(inventory, expected.inventory)
        && std::ptr::eq(current_key, expected.current_key)
        && std::ptr::eq(menu, expected.menu)
        && state == expected.state;
    debug_assert!(
        matches,
        "proposal terminal root did not match engine context"
    );
}

/// Owned action evidence retained after a proposal menu borrow ends.
pub struct ActionFacts<P: Problem> {
    /// Position in the sealed menu.
    pub action_ordinal: ActionOrdinal,
    /// Readable action evidence.
    pub action: P::ActionEvidence,
}

/// Exact request-to-realization relation retained by a terminal proposal.
#[derive(Clone, Eq, PartialEq)]
pub struct RelationPrefixFacts<Req, Real> {
    /// Requested values in producer order.
    pub requested: OrderedValues<Req>,
    /// Realized values in producer order.
    pub realized: OrderedValues<Real>,
    /// Exact requested-to-realized edges.
    pub requested_to_realized: RelationEdges<Req, Real>,
}

/// Exact malformed requested relation, without a live prefix authority.
#[derive(Clone, Eq, PartialEq)]
pub struct PrefixErrorFacts<Req, Real> {
    /// Domains reached before relation validation failed.
    pub prefix: RelationPrefixFacts<Req, Real>,
    /// Exact typed validation cause.
    pub cause: RelationEdgesError<Req, Real>,
}

/// Exact malformed changed relation, including the reached prefix.
#[derive(Clone, Eq, PartialEq)]
pub struct CompletionErrorFacts<Req, Real, Dec, Val> {
    /// Domains reached before changed-relation validation failed.
    pub prefix: RelationPrefixFacts<Req, Real>,
    /// Submitted changed values.
    pub changed: OrderedValues<ChangedValue<Dec, Val>>,
    /// Submitted changed-to-realized relation.
    pub changed_to_realized: RelationEdges<ChangedValue<Dec, Val>, Real>,
    /// Exact typed validation cause.
    pub cause: RelationEdgesError<ChangedValue<Dec, Val>, Real>,
}

/// Lossless progress reached before a terminal proposal authority.
pub enum ProposalProgressFacts<P: Problem> {
    /// No action was selected.
    Unselected,
    /// Selection completed.
    Selected {
        /// Selected action.
        action: ActionFacts<P>,
        /// Requested scope.
        requested: OrderedValues<P::RequestAtom>,
    },
    /// Realization completed.
    Realized {
        /// Selected action.
        action: ActionFacts<P>,
        /// Exact realized prefix.
        relations: RelationPrefixFacts<P::RequestAtom, P::RealizedAtom>,
    },
    /// Repair construction completed.
    RepairConstructed {
        /// Selected action.
        action: ActionFacts<P>,
        /// Exact realized prefix.
        relations: RelationPrefixFacts<P::RequestAtom, P::RealizedAtom>,
    },
    /// Candidate backend completed.
    Attempted {
        /// Selected action.
        action: ActionFacts<P>,
        /// Exact realized prefix.
        relations: RelationPrefixFacts<P::RequestAtom, P::RealizedAtom>,
        /// Candidate ordinal.
        ordinal: CandidateOrdinal,
        /// Candidate evidence.
        evidence: P::CandidateEvidence,
    },
    /// Materialization completed.
    Materialized {
        /// Selected action and candidate evidence.
        attempted: crate::search::CandidateAttemptFacts<P>,
        /// Exact complete relation.
        relations: CandidateRelationsFor<P>,
        /// Engine-issued occurrence for the materialized candidate state.
        state_ordinal: crate::event::StateOrdinal,
        /// Exact submitted state key.
        state_key: P::StateKey,
    },
    /// An action capability was rejected before selection.
    InvalidAction {
        /// Rejected action evidence.
        action: ActionFacts<P>,
    },
    /// Requested relation validation failed.
    InvalidRequestedRelation {
        /// Selected action.
        action: ActionFacts<P>,
        /// Exact malformed relation operands.
        error: PrefixErrorFacts<P::RequestAtom, P::RealizedAtom>,
    },
    /// Changed relation validation failed.
    InvalidChangedRelation {
        /// Selected action.
        action: ActionFacts<P>,
        /// Candidate ordinal.
        ordinal: CandidateOrdinal,
        /// Candidate evidence.
        evidence: P::CandidateEvidence,
        /// Exact submitted state key.
        state_key: P::StateKey,
        /// Exact malformed relation operands.
        error: CompletionErrorFor<P>,
    },
}

/// Exact reports retained when one phase rejects accounting.
pub enum AccountingRejectionFacts<P: Problem> {
    /// Selection accounting rejection.
    Selection {
        /// Invalid selection report.
        invalid: SelectionWork<P>,
        /// Exact typed accounting error.
        error: WorkAccountingError<P::Work>,
        /// Last-valid remaining vector.
        remaining: PhaseWorkRemaining<P::Work>,
    },
    /// Realization accounting rejection.
    Realization {
        /// Successfully accounted selection.
        selection: SelectionWork<P>,
        /// Invalid realization report.
        invalid: RealizationWork<P>,
        /// Exact typed accounting error.
        error: WorkAccountingError<P::Work>,
        /// Last-valid remaining vector.
        remaining: PhaseWorkRemaining<P::Work>,
    },
    /// Repair construction accounting rejection.
    RepairConstruction {
        /// Successfully accounted selection.
        selection: SelectionWork<P>,
        /// Successfully accounted realization.
        realization: RealizationWork<P>,
        /// Invalid repair report.
        invalid: RepairWork<P>,
        /// Exact typed accounting error.
        error: WorkAccountingError<P::Work>,
        /// Last-valid remaining vector.
        remaining: PhaseWorkRemaining<P::Work>,
    },
    /// Backend accounting rejection.
    Backend {
        /// Successfully accounted selection.
        selection: SelectionWork<P>,
        /// Successfully accounted realization.
        realization: RealizationWork<P>,
        /// Successfully accounted repair construction.
        repair_construction: RepairWork<P>,
        /// Invalid backend report.
        invalid: BackendWork<P>,
        /// Exact typed accounting error.
        error: WorkAccountingError<P::Work>,
        /// Last-valid remaining vector.
        remaining: PhaseWorkRemaining<P::Work>,
    },
    /// Materialization accounting rejection.
    Materialization {
        /// Successfully accounted selection.
        selection: SelectionWork<P>,
        /// Successfully accounted realization.
        realization: RealizationWork<P>,
        /// Successfully accounted repair construction.
        repair_construction: RepairWork<P>,
        /// Successfully accounted backend.
        backend: BackendWork<P>,
        /// Invalid materialization report.
        invalid: MaterializationWork<P>,
        /// Exact typed accounting error.
        error: WorkAccountingError<P::Work>,
        /// Last-valid remaining vector.
        remaining: PhaseWorkRemaining<P::Work>,
    },
    /// Evaluation accounting rejection.
    Evaluation {
        /// Successfully accounted prefix reports.
        selection: SelectionWork<P>,
        /// Successfully accounted realization.
        realization: RealizationWork<P>,
        /// Successfully accounted repair construction.
        repair_construction: RepairWork<P>,
        /// Successfully accounted backend.
        backend: BackendWork<P>,
        /// Successfully accounted materialization.
        materialization: MaterializationWork<P>,
        /// Invalid evaluation report.
        invalid: EvaluationWork<P>,
        /// Exact typed accounting error.
        error: WorkAccountingError<P::Work>,
        /// Last-valid remaining vector.
        remaining: PhaseWorkRemaining<P::Work>,
    },
    /// Final validation accounting rejection.
    Validation {
        /// Successfully accounted prefix reports.
        selection: SelectionWork<P>,
        /// Successfully accounted realization.
        realization: RealizationWork<P>,
        /// Successfully accounted repair construction.
        repair_construction: RepairWork<P>,
        /// Successfully accounted backend.
        backend: BackendWork<P>,
        /// Successfully accounted materialization.
        materialization: MaterializationWork<P>,
        /// Successfully accounted evaluation.
        evaluation: EvaluationWork<P>,
        /// Invalid validation report.
        invalid: ValidationWork<P>,
        /// Exact typed accounting error.
        error: WorkAccountingError<P::Work>,
        /// Last-valid remaining vector.
        remaining: PhaseWorkRemaining<P::Work>,
    },
}

/// Lifetime-free terminal evidence. It is data, not a proposal authority.
pub enum ProposalTerminalFacts<P: Problem> {
    /// A complete receipt ended the proposal.
    Stopped {
        /// Progress before the stop.
        progress: ProposalProgressFacts<P>,
        /// Complete seven-phase receipt.
        receipt: PhaseWorkVector<P::Work>,
        /// Exact remaining allowances.
        remaining: PhaseWorkRemaining<P::Work>,
    },
    /// Accounting rejected one report and retained the complete prefix.
    AccountingRejected {
        /// Progress before the rejection.
        progress: ProposalProgressFacts<P>,
        /// Exact rejection evidence.
        rejection: AccountingRejectionFacts<P>,
    },
    /// Portfolio arbitration and member selection work could not compose.
    SelectionCompositionRejected {
        /// Progress reached by the selected member.
        progress: ProposalProgressFacts<P>,
        /// Complete receipt ending at a protocol rejection.
        receipt: PhaseWorkVector<P::Work>,
        /// Exact remaining allowances.
        remaining: PhaseWorkRemaining<P::Work>,
        /// Exact arbitration/member operands and typed composition cause.
        error: SelectionCompositionErrorFacts<P>,
    },
    /// Portfolio policy returned a capability outside its sealed menu.
    OperatorSelectionRejected {
        /// Progress reached before portfolio dispatch.
        progress: ProposalProgressFacts<P>,
        /// Complete receipt ending at the protocol rejection.
        receipt: PhaseWorkVector<P::Work>,
        /// Exact remaining allowances.
        remaining: PhaseWorkRemaining<P::Work>,
        /// Consumed capability, attribution, arbitration work, and exact cause.
        rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
            <<P::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
        >,
    },
    /// Capability rejection whose arbitration work also exceeded allowance.
    OperatorSelectionAccountingRejected {
        /// Progress reached before portfolio dispatch.
        progress: ProposalProgressFacts<P>,
        /// Exact rejected capability facts and arbitration work.
        rejection: crate::portfolio::OperatorSelectionRejectionEvidence<
            <<P::Work as crate::work::WorkSpec>::Selection as crate::work::SelectionSpec>::ArbitrationUsed,
        >,
        /// Exact selection accounting rejection and last-valid allowance.
        accounting: AccountingRejectionFacts<P>,
    },
}

type SelectionWork<P> =
    PhaseWork<<<P as Problem>::Work as crate::work::WorkSpec>::Selection, SelectionSlot>;
type RealizationWork<P> =
    PhaseWork<<<P as Problem>::Work as crate::work::WorkSpec>::Realization, RealizationSlot>;
type RepairWork<P> = PhaseWork<
    <<P as Problem>::Work as crate::work::WorkSpec>::RepairConstruction,
    RepairConstructionSlot,
>;
type BackendWork<P> =
    PhaseWork<<<P as Problem>::Work as crate::work::WorkSpec>::Backend, BackendSlot>;
type MaterializationWork<P> = PhaseWork<
    <<P as Problem>::Work as crate::work::WorkSpec>::Materialization,
    MaterializationSlot,
>;
type EvaluationWork<P> =
    PhaseWork<<<P as Problem>::Work as crate::work::WorkSpec>::Evaluation, EvaluationSlot>;
type ValidationWork<P> =
    PhaseWork<<<P as Problem>::Work as crate::work::WorkSpec>::Validation, ValidationSlot>;
