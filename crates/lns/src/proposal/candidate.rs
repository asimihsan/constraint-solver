// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use crate::event::CandidateOrdinal;
use crate::relation::{ChangedValue, OrderedValues, RelationEdges};
use crate::search::{
    CandidateAttemptFactsData, CandidateFacts, CandidateFactsData, MaterializationUsed, Problem,
};
use crate::work::{MaterializationSlot, MaterializationTransition, PhaseSpec, ProtocolRejection};

use super::terminal::ProposalProgress;
use super::{
    ActionCapability, ProposalData, ProposalRoot, ProposalStep, ProposalTerminal, UnavailableAction,
};

type ChangedRelation<P> = RelationEdges<
    ChangedValue<<P as Problem>::DecisionAtom, <P as Problem>::DecisionValue>,
    <P as Problem>::RealizedAtom,
>;

/// One engine-issued candidate attempt with materialization work authority.
pub struct CandidateAttempt<'menu, P: Problem> {
    pub(crate) action: ActionCapability<'menu, P>,
    pub(crate) relations:
        crate::relation::CandidateRelationsPrefix<P::RequestAtom, P::RealizedAtom>,
    pub(crate) ordinal: CandidateOrdinal,
    pub(crate) evidence: P::CandidateEvidence,
    pub(crate) work: crate::work::MaterializationStage<'menu, P::Work, ProposalRoot<'menu, P>>,
}

impl<'menu, P: Problem> CandidateAttempt<'menu, P> {
    /// Candidate occurrence within the selected action.
    pub const fn ordinal(&self) -> CandidateOrdinal {
        self.ordinal
    }

    /// Completes the exact changed relation and charges materialization work.
    pub fn materialize(
        self,
        state: P::State,
        changed: OrderedValues<ChangedValue<P::DecisionAtom, P::DecisionValue>>,
        changed_to_realized: ChangedRelation<P>,
        used: MaterializationUsed<P>,
    ) -> ProposalStep<CandidateSubmission<'menu, P>, ProposalTerminal<'menu, P>> {
        let Self {
            action,
            relations,
            ordinal,
            evidence,
            work,
        } = self;
        let completion = relations.complete(changed, changed_to_realized);
        match completion {
            Err(error) => match work
                .complete_then_protocol_rejected(used, ProtocolRejection::InvalidChangedRelation)
            {
                Ok(stop) => ProposalStep::Terminal(ProposalTerminal::invalid_changed_relation(
                    action, ordinal, evidence, state, error, stop,
                )),
                Err(rejection) => ProposalStep::Terminal(ProposalTerminal::accounting(
                    ProposalProgress::InvalidChangedRelation {
                        action,
                        ordinal,
                        evidence,
                        state,
                        error,
                    },
                    rejection.into_evidence(),
                )),
            },
            Ok(completed_relations) => match work.complete(used) {
                Err(rejection) => ProposalStep::Terminal(ProposalTerminal::accounting(
                    ProposalProgress::Materialized {
                        action,
                        relations: completed_relations,
                        ordinal,
                        evidence,
                        state,
                    },
                    rejection.into_evidence(),
                )),
                Ok(MaterializationTransition::Stopped(stop)) => {
                    ProposalStep::Terminal(ProposalTerminal::stopped(
                        ProposalProgress::Materialized {
                            action,
                            relations: completed_relations,
                            ordinal,
                            evidence,
                            state,
                        },
                        stop,
                    ))
                }
                Ok(MaterializationTransition::Advanced(evaluation_work)) => {
                    let attempted = CandidateAttemptFactsData::<
                        P::ActionEvidence,
                        P::CandidateEvidence,
                    >::new(
                        action.ordinal, action.evidence.clone(), ordinal, evidence
                    );
                    ProposalStep::Advanced(CandidateSubmission {
                        facts: CandidateFactsData::new(attempted, completed_relations),
                        state,
                        work: evaluation_work,
                    })
                }
            },
        }
    }

    /// Stops after an executed materialization failure.
    pub fn failed(
        self,
        used: MaterializationUsed<P>,
        failure: <<P::Work as crate::work::WorkSpec>::Materialization as PhaseSpec<
            MaterializationSlot,
        >>::Failure,
    ) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            relations,
            ordinal,
            evidence,
            work,
        } = self;
        let progress = ProposalProgress::Attempted {
            action,
            relations,
            ordinal,
            evidence,
        };
        match work.fail(used, failure) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }

    /// Stops when materialization could not start.
    pub fn unavailable(
        self,
        cause: <<P::Work as crate::work::WorkSpec>::Materialization as PhaseSpec<
            MaterializationSlot,
        >>::Precondition,
    ) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            relations,
            ordinal,
            evidence,
            work,
        } = self;
        let progress = ProposalProgress::Attempted {
            action,
            relations,
            ordinal,
            evidence,
        };
        match work.unavailable(cause) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }
}

/// Candidate facts and state awaiting engine-owned evaluation and validation.
pub struct CandidateSubmission<'menu, P: Problem> {
    pub(crate) facts: CandidateFacts<P>,
    pub(crate) state: P::State,
    pub(crate) work: crate::work::EvaluationStage<'menu, P::Work, ProposalRoot<'menu, P>>,
}

impl<'menu, P: Problem> CandidateSubmission<'menu, P> {
    /// Returns the one completed proposal value.
    pub fn propose(self, unavailable: Vec<UnavailableAction<'menu, P>>) -> ProposalData<'menu, P> {
        ProposalData::candidate(self, unavailable)
    }

    /// Returns the ordinary completed proposal when the menu scan observed no
    /// additional unavailable actions.
    pub fn propose_empty(self) -> ProposalData<'menu, P> {
        self.propose(Vec::new())
    }
}
