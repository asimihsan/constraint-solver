// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_lns as kernel;

use super::work::ProjectedWorkSpec;
use crate::{
    ActionFactsEvidence, CandidateAttemptFactsEvidence, CandidateRelationsEvidence,
    ChangedValueEvidence, CompletionErrorEvidence, EvidenceValue, ExactProposalTerminalEvidence,
    OperatorSelectionErrorEvidence, OperatorSelectionRejectionEvidence, PhaseKind,
    PrefixErrorEvidence, ProposalProgressEvidence, RelationEdgeEvidence,
    RelationEdgesErrorEvidence, RelationPrefixEvidence, SelectionCompositionEvidence,
};

#[path = "proposal/portfolio.rs"]
mod portfolio;
use portfolio::operator_rejection;

#[doc(hidden)]
pub trait ProjectedProblem: kernel::Problem {
    type ActionWire: Clone + Eq;
    type CandidateWire: Clone + Eq;
    type StateWire: Clone + Eq;
    type RequestWire: Clone + Eq;
    type RealizedWire: Clone + Eq;
    type DecisionWire: Clone + Eq;
    type ValueWire: Clone + Eq;
    type EvaluationWire: Clone + Eq;
    type FinalValidationErrorWire: Clone + Eq;
    fn action(value: &Self::ActionEvidence) -> Self::ActionWire;
    fn candidate(value: &Self::CandidateEvidence) -> Self::CandidateWire;
    fn state(value: &Self::StateKey) -> Self::StateWire;
    fn request(value: &Self::RequestAtom) -> Self::RequestWire;
    fn realized(value: &Self::RealizedAtom) -> Self::RealizedWire;
    fn decision(value: &Self::DecisionAtom) -> Self::DecisionWire;
    fn value(value: &Self::DecisionValue) -> Self::ValueWire;
    fn evaluation(value: &Self::Evaluation) -> Self::EvaluationWire;
    fn final_validation_error(value: &Self::FinalValidationError)
    -> Self::FinalValidationErrorWire;
}

impl<P> ProjectedProblem for P
where
    P: kernel::Problem,
    P::ActionEvidence: EvidenceValue,
    P::CandidateEvidence: EvidenceValue,
    P::StateKey: EvidenceValue,
    P::RequestAtom: EvidenceValue,
    P::RealizedAtom: EvidenceValue,
    P::DecisionAtom: EvidenceValue,
    P::DecisionValue: EvidenceValue,
    P::Evaluation: EvidenceValue,
    P::FinalValidationError: EvidenceValue,
{
    type ActionWire = <P::ActionEvidence as EvidenceValue>::Evidence;
    type CandidateWire = <P::CandidateEvidence as EvidenceValue>::Evidence;
    type StateWire = <P::StateKey as EvidenceValue>::Evidence;
    type RequestWire = <P::RequestAtom as EvidenceValue>::Evidence;
    type RealizedWire = <P::RealizedAtom as EvidenceValue>::Evidence;
    type DecisionWire = <P::DecisionAtom as EvidenceValue>::Evidence;
    type ValueWire = <P::DecisionValue as EvidenceValue>::Evidence;
    type EvaluationWire = <P::Evaluation as EvidenceValue>::Evidence;
    type FinalValidationErrorWire = <P::FinalValidationError as EvidenceValue>::Evidence;
    fn action(value: &P::ActionEvidence) -> Self::ActionWire {
        value.to_evidence()
    }
    fn candidate(value: &P::CandidateEvidence) -> Self::CandidateWire {
        value.to_evidence()
    }
    fn state(value: &P::StateKey) -> Self::StateWire {
        value.to_evidence()
    }
    fn request(value: &P::RequestAtom) -> Self::RequestWire {
        value.to_evidence()
    }
    fn realized(value: &P::RealizedAtom) -> Self::RealizedWire {
        value.to_evidence()
    }
    fn decision(value: &P::DecisionAtom) -> Self::DecisionWire {
        value.to_evidence()
    }
    fn value(value: &P::DecisionValue) -> Self::ValueWire {
        value.to_evidence()
    }
    fn evaluation(value: &P::Evaluation) -> Self::EvaluationWire {
        value.to_evidence()
    }
    fn final_validation_error(value: &P::FinalValidationError) -> Self::FinalValidationErrorWire {
        value.to_evidence()
    }
}

type Progress<P> = ProposalProgressEvidence<
    <P as ProjectedProblem>::ActionWire,
    <P as ProjectedProblem>::CandidateWire,
    <P as ProjectedProblem>::StateWire,
    <P as ProjectedProblem>::RequestWire,
    <P as ProjectedProblem>::RealizedWire,
    <P as ProjectedProblem>::DecisionWire,
    <P as ProjectedProblem>::ValueWire,
>;
type Selection<P> = <<P as kernel::Problem>::Work as kernel::work::WorkSpec>::Selection;
pub(super) type Arbitration<P> = <Selection<P> as kernel::work::SelectionSpec>::ArbitrationUsed;
pub(super) type SelectionUsed<P> =
    <Selection<P> as kernel::work::PhaseSpec<kernel::work::SelectionSlot>>::Used;
pub(super) type CompositionCause<P> =
    <Selection<P> as kernel::work::SelectionSpec>::CompositionCause;
type CompositionWire<P> = SelectionCompositionEvidence<
    <Arbitration<P> as EvidenceValue>::Evidence,
    <SelectionUsed<P> as EvidenceValue>::Evidence,
    <CompositionCause<P> as EvidenceValue>::Evidence,
>;
pub(super) type OperatorWire<P> = OperatorSelectionRejectionEvidence<
    <Arbitration<P> as EvidenceValue>::Evidence,
    OperatorSelectionErrorEvidence,
>;
pub(super) type ProposalTerminal<P> = ExactProposalTerminalEvidence<
    Progress<P>,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::ReceiptWire,
    super::rejection::ProposalRejection<P>,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::RemainingWire,
    CompositionWire<P>,
    OperatorWire<P>,
>;

type ChangedRelationEdges<P> = kernel::RelationEdgesError<
    kernel::ChangedValue<
        <P as kernel::Problem>::DecisionAtom,
        <P as kernel::Problem>::DecisionValue,
    >,
    <P as kernel::Problem>::RealizedAtom,
>;
type FullRelations<P> = kernel::CandidateRelations<
    <P as kernel::Problem>::RequestAtom,
    <P as kernel::Problem>::RealizedAtom,
    <P as kernel::Problem>::DecisionAtom,
    <P as kernel::Problem>::DecisionValue,
>;
type ChangedRelationEvidence<P> = RelationEdgesErrorEvidence<
    ChangedValueEvidence<<P as ProjectedProblem>::DecisionWire, <P as ProjectedProblem>::ValueWire>,
    <P as ProjectedProblem>::RealizedWire,
>;
pub(super) type FullRelationEvidence<P> = CandidateRelationsEvidence<
    <P as ProjectedProblem>::RequestWire,
    <P as ProjectedProblem>::RealizedWire,
    <P as ProjectedProblem>::DecisionWire,
    <P as ProjectedProblem>::ValueWire,
>;

pub(super) fn terminal<P>(facts: &kernel::ProposalTerminalFacts<P>) -> ProposalTerminal<P>
where
    P: ProjectedProblem,
    P::Work: ProjectedWorkSpec,
    Arbitration<P>: EvidenceValue,
    SelectionUsed<P>: EvidenceValue,
    CompositionCause<P>: EvidenceValue,
{
    match facts {
        kernel::ProposalTerminalFacts::Stopped {
            progress,
            receipt,
            remaining,
        } => ExactProposalTerminalEvidence::Stopped {
            progress: progress_evidence(progress),
            receipt: P::Work::receipt(receipt),
            remaining: P::Work::remaining(remaining),
        },
        kernel::ProposalTerminalFacts::AccountingRejected {
            progress,
            rejection,
        } => ExactProposalTerminalEvidence::AccountingRejected {
            progress: progress_evidence(progress),
            rejection: super::rejection::evidence(rejection),
        },
        kernel::ProposalTerminalFacts::SelectionCompositionRejected {
            progress,
            receipt,
            remaining,
            error,
        } => ExactProposalTerminalEvidence::SelectionCompositionRejected {
            progress: progress_evidence(progress),
            receipt: P::Work::receipt(receipt),
            remaining: P::Work::remaining(remaining),
            error: SelectionCompositionEvidence {
                arbitration: error.arbitration.to_evidence(),
                member: error.member.to_evidence(),
                cause: error.cause.to_evidence(),
            },
        },
        kernel::ProposalTerminalFacts::OperatorSelectionRejected {
            progress,
            receipt,
            remaining,
            rejection,
        } => ExactProposalTerminalEvidence::OperatorSelectionRejected {
            progress: progress_evidence(progress),
            receipt: P::Work::receipt(receipt),
            remaining: P::Work::remaining(remaining),
            rejection: operator_rejection::<P>(rejection),
        },
        kernel::ProposalTerminalFacts::OperatorSelectionAccountingRejected {
            progress,
            rejection,
            accounting,
        } => ExactProposalTerminalEvidence::OperatorSelectionAccountingRejected {
            progress: progress_evidence(progress),
            rejection: operator_rejection::<P>(rejection),
            accounting: super::rejection::evidence(accounting),
        },
    }
}

fn action<P: ProjectedProblem>(
    value: &kernel::ActionFacts<P>,
) -> ActionFactsEvidence<P::ActionWire> {
    ActionFactsEvidence {
        ordinal: crate::ActionOrdinal::new(value.action_ordinal.get()),
        action: P::action(&value.action),
    }
}

fn prefix<P: ProjectedProblem>(
    value: &kernel::RelationPrefixFacts<P::RequestAtom, P::RealizedAtom>,
) -> RelationPrefixEvidence<P::RequestWire, P::RealizedWire> {
    RelationPrefixEvidence {
        requested: value.requested.iter().map(P::request).collect(),
        realized: value.realized.iter().map(P::realized).collect(),
        requested_to_realized: value
            .requested_to_realized
            .iter()
            .map(|edge| RelationEdgeEvidence {
                left: P::request(edge.left()),
                right: P::realized(edge.right()),
            })
            .collect(),
    }
}

fn relation_error<P: ProjectedProblem>(
    value: &kernel::RelationEdgesError<P::RequestAtom, P::RealizedAtom>,
) -> RelationEdgesErrorEvidence<P::RequestWire, P::RealizedWire> {
    match value {
        kernel::RelationEdgesError::LeftOutsideDomain {
            edge_position,
            endpoint,
        } => RelationEdgesErrorEvidence::LeftOutsideDomain {
            edge_position: *edge_position,
            endpoint: P::request(endpoint),
        },
        kernel::RelationEdgesError::RightOutsideDomain {
            edge_position,
            endpoint,
        } => RelationEdgesErrorEvidence::RightOutsideDomain {
            edge_position: *edge_position,
            endpoint: P::realized(endpoint),
        },
        kernel::RelationEdgesError::Duplicate {
            left,
            right,
            first_position,
            duplicate_position,
        } => RelationEdgesErrorEvidence::Duplicate {
            left: P::request(left),
            right: P::realized(right),
            first_position: *first_position,
            duplicate_position: *duplicate_position,
        },
    }
}

fn changed<P: ProjectedProblem>(
    value: &kernel::ChangedValue<P::DecisionAtom, P::DecisionValue>,
) -> ChangedValueEvidence<P::DecisionWire, P::ValueWire> {
    ChangedValueEvidence {
        decision: P::decision(value.decision()),
        before: P::value(value.before()),
        after: P::value(value.after()),
    }
}

fn changed_error<P: ProjectedProblem>(
    value: &ChangedRelationEdges<P>,
) -> ChangedRelationEvidence<P> {
    match value {
        kernel::RelationEdgesError::LeftOutsideDomain {
            edge_position,
            endpoint,
        } => RelationEdgesErrorEvidence::LeftOutsideDomain {
            edge_position: *edge_position,
            endpoint: changed::<P>(endpoint),
        },
        kernel::RelationEdgesError::RightOutsideDomain {
            edge_position,
            endpoint,
        } => RelationEdgesErrorEvidence::RightOutsideDomain {
            edge_position: *edge_position,
            endpoint: P::realized(endpoint),
        },
        kernel::RelationEdgesError::Duplicate {
            left,
            right,
            first_position,
            duplicate_position,
        } => RelationEdgesErrorEvidence::Duplicate {
            left: changed::<P>(left),
            right: P::realized(right),
            first_position: *first_position,
            duplicate_position: *duplicate_position,
        },
    }
}

pub(super) fn full_relations_for_event<P: ProjectedProblem>(
    value: &FullRelations<P>,
) -> FullRelationEvidence<P> {
    CandidateRelationsEvidence {
        prefix: RelationPrefixEvidence {
            requested: value.requested().iter().map(P::request).collect(),
            realized: value.realized().iter().map(P::realized).collect(),
            requested_to_realized: value
                .requested_to_realized()
                .iter()
                .map(|edge| RelationEdgeEvidence {
                    left: P::request(edge.left()),
                    right: P::realized(edge.right()),
                })
                .collect(),
        },
        changed: value.changed().iter().map(changed::<P>).collect(),
        changed_to_realized: value
            .changed_to_realized()
            .iter()
            .map(|edge| RelationEdgeEvidence {
                left: changed::<P>(edge.left()),
                right: P::realized(edge.right()),
            })
            .collect(),
    }
}

fn progress_evidence<P: ProjectedProblem>(value: &kernel::ProposalProgressFacts<P>) -> Progress<P> {
    match value {
        kernel::ProposalProgressFacts::Unselected => ProposalProgressEvidence::Unselected,
        kernel::ProposalProgressFacts::Selected {
            action: action_facts,
            requested,
        } => ProposalProgressEvidence::Selected {
            action: action(action_facts),
            requested: requested.iter().map(P::request).collect(),
        },
        kernel::ProposalProgressFacts::Realized {
            action: action_facts,
            relations,
        } => ProposalProgressEvidence::Realized {
            action: action(action_facts),
            relations: prefix::<P>(relations),
        },
        kernel::ProposalProgressFacts::RepairConstructed {
            action: action_facts,
            relations,
        } => ProposalProgressEvidence::RepairConstructed {
            action: action(action_facts),
            relations: prefix::<P>(relations),
        },
        kernel::ProposalProgressFacts::Attempted {
            action: action_facts,
            relations,
            ordinal,
            evidence,
        } => ProposalProgressEvidence::Attempted {
            action: action(action_facts),
            relations: prefix::<P>(relations),
            ordinal: crate::CandidateOrdinal::new(ordinal.get()),
            evidence: P::candidate(evidence),
        },
        kernel::ProposalProgressFacts::Materialized {
            attempted,
            relations,
            state_ordinal,
            state_key,
        } => ProposalProgressEvidence::Materialized {
            attempted: CandidateAttemptFactsEvidence {
                action_ordinal: crate::ActionOrdinal::new(attempted.action_ordinal().get()),
                action: P::action(attempted.action()),
                candidate_ordinal: crate::CandidateOrdinal::new(
                    attempted.candidate_ordinal().get(),
                ),
                candidate: P::candidate(attempted.candidate()),
            },
            relations: full_relations_for_event::<P>(relations),
            state_ordinal: crate::StateOrdinal::new(state_ordinal.get()),
            state_key: P::state(state_key),
        },
        kernel::ProposalProgressFacts::InvalidAction {
            action: action_facts,
        } => ProposalProgressEvidence::InvalidAction {
            action: action(action_facts),
        },
        kernel::ProposalProgressFacts::InvalidRequestedRelation {
            action: action_facts,
            error,
        } => ProposalProgressEvidence::InvalidRequestedRelation {
            action: action(action_facts),
            error: PrefixErrorEvidence {
                prefix: prefix::<P>(&error.prefix),
                cause: relation_error::<P>(&error.cause),
            },
        },
        kernel::ProposalProgressFacts::InvalidChangedRelation {
            action: action_facts,
            ordinal,
            evidence,
            state_key,
            error,
        } => ProposalProgressEvidence::InvalidChangedRelation {
            action: action(action_facts),
            ordinal: crate::CandidateOrdinal::new(ordinal.get()),
            evidence: P::candidate(evidence),
            state_key: P::state(state_key),
            error: CompletionErrorEvidence {
                prefix: prefix::<P>(&error.prefix),
                changed: error.changed.iter().map(changed::<P>).collect(),
                changed_to_realized: error
                    .changed_to_realized
                    .iter()
                    .map(|edge| RelationEdgeEvidence {
                        left: changed::<P>(edge.left()),
                        right: P::realized(edge.right()),
                    })
                    .collect(),
                cause: changed_error::<P>(&error.cause),
            },
        },
    }
}

pub(super) fn phase_kind(value: kernel::PhaseKind) -> PhaseKind {
    match value {
        kernel::PhaseKind::Selection => PhaseKind::Selection,
        kernel::PhaseKind::Realization => PhaseKind::Realization,
        kernel::PhaseKind::RepairConstruction => PhaseKind::RepairConstruction,
        kernel::PhaseKind::Backend => PhaseKind::Backend,
        kernel::PhaseKind::Materialization => PhaseKind::Materialization,
        kernel::PhaseKind::Evaluation => PhaseKind::Evaluation,
        kernel::PhaseKind::Validation => PhaseKind::Validation,
    }
}
