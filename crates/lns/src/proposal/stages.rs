// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use crate::event::CandidateOrdinal;
use crate::relation::{CandidateRelationsPrefix, OrderedValues, RelationEdges};
use crate::search::{BackendUsed, Problem, RealizationUsed, RepairConstructionUsed};
use crate::work::{
    BackendSlot, PhaseSpec, ProtocolRejection, RealizationSlot, RepairConstructionSlot,
};
use crate::work::{BackendTransition, RealizationTransition, RepairConstructionTransition};

use super::terminal::ProposalProgress;
use super::{ActionCapability, CandidateAttempt, ProposalRoot, ProposalStep, ProposalTerminal};

/// A selected action, its one engine-derived requested scope, and realization
/// work authority.
pub struct SelectedAction<'menu, P: Problem> {
    pub(crate) action: ActionCapability<'menu, P>,
    pub(crate) requested: OrderedValues<P::RequestAtom>,
    pub(crate) work: crate::work::RealizationStage<'menu, P::Work, ProposalRoot<'menu, P>>,
}

impl<'menu, P: Problem> SelectedAction<'menu, P> {
    /// Requested scope derived exactly once from the selected action.
    pub const fn requested(&self) -> &OrderedValues<P::RequestAtom> {
        &self.requested
    }

    /// Retains the realized scope and exact request-to-realization relation,
    /// then charges realization work.
    pub fn realize(
        self,
        realized: OrderedValues<P::RealizedAtom>,
        requested_to_realized: RelationEdges<P::RequestAtom, P::RealizedAtom>,
        used: RealizationUsed<P>,
    ) -> ProposalStep<RealizedAction<'menu, P>, ProposalTerminal<'menu, P>> {
        let Self {
            action,
            requested,
            work,
        } = self;
        let relation =
            CandidateRelationsPrefix::try_new(requested, realized, requested_to_realized);
        match relation {
            Err(error) => match work
                .complete_then_protocol_rejected(used, ProtocolRejection::InvalidRequestedRelation)
            {
                Ok(stop) => ProposalStep::Terminal(ProposalTerminal::invalid_requested_relation(
                    action, error, stop,
                )),
                Err(rejection) => ProposalStep::Terminal(ProposalTerminal::accounting(
                    ProposalProgress::InvalidRequestedRelation { action, error },
                    rejection.into_evidence(),
                )),
            },
            Ok(relations) => match work.complete(used) {
                Err(rejection) => ProposalStep::Terminal(ProposalTerminal::accounting(
                    ProposalProgress::Realized { action, relations },
                    rejection.into_evidence(),
                )),
                Ok(RealizationTransition::Stopped(stop)) => {
                    ProposalStep::Terminal(ProposalTerminal::stopped(
                        ProposalProgress::Realized { action, relations },
                        stop,
                    ))
                }
                Ok(RealizationTransition::Advanced(construction_work)) => {
                    ProposalStep::Advanced(RealizedAction {
                        action,
                        relations,
                        work: construction_work,
                    })
                }
            },
        }
    }

    /// Stops after an executed realization failure.
    pub fn failed(
        self,
        used: RealizationUsed<P>,
        failure: <<P::Work as crate::work::WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Failure,
    ) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            requested,
            work,
        } = self;
        let progress = ProposalProgress::Selected { action, requested };
        match work.fail(used, failure) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }

    /// Stops after realization deliberately completed as a charged pass.
    pub fn passed(self, used: RealizationUsed<P>) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            requested,
            work,
        } = self;
        let progress = ProposalProgress::Selected { action, requested };
        match work.pass(used) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }

    /// Stops when realization could not start.
    pub fn unavailable(
        self,
        cause: <<P::Work as crate::work::WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Precondition,
    ) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            requested,
            work,
        } = self;
        let progress = ProposalProgress::Selected { action, requested };
        match work.unavailable(cause) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }
}

/// A realized action with sole ownership of its relation prefix.
pub struct RealizedAction<'menu, P: Problem> {
    pub(crate) action: ActionCapability<'menu, P>,
    pub(crate) relations: CandidateRelationsPrefix<P::RequestAtom, P::RealizedAtom>,
    pub(crate) work: crate::work::RepairConstructionStage<'menu, P::Work, ProposalRoot<'menu, P>>,
}

impl<'menu, P: Problem> RealizedAction<'menu, P> {
    /// Charges repair-construction work and advances to backend work.
    pub fn repair_constructed(
        self,
        used: RepairConstructionUsed<P>,
    ) -> ProposalStep<RepairConstructed<'menu, P>, ProposalTerminal<'menu, P>> {
        let Self {
            action,
            relations,
            work,
        } = self;
        match work.complete(used) {
            Ok(RepairConstructionTransition::Advanced(backend_work)) => {
                ProposalStep::Advanced(RepairConstructed {
                    action,
                    relations,
                    work: backend_work,
                })
            }
            Ok(RepairConstructionTransition::Stopped(stop)) => {
                ProposalStep::Terminal(ProposalTerminal::stopped(
                    ProposalProgress::RepairConstructed { action, relations },
                    stop,
                ))
            }
            Err(rejection) => ProposalStep::Terminal(ProposalTerminal::accounting(
                ProposalProgress::Realized { action, relations },
                rejection.into_evidence(),
            )),
        }
    }

    /// Stops after an executed repair-construction failure.
    pub fn failed(
        self,
        used: RepairConstructionUsed<P>,
        failure: <<P::Work as crate::work::WorkSpec>::RepairConstruction as PhaseSpec<
            RepairConstructionSlot,
        >>::Failure,
    ) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            relations,
            work,
        } = self;
        let progress = ProposalProgress::Realized { action, relations };
        match work.fail(used, failure) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }

    /// Stops when repair construction could not start.
    pub fn unavailable(
        self,
        cause: <<P::Work as crate::work::WorkSpec>::RepairConstruction as PhaseSpec<
            RepairConstructionSlot,
        >>::Precondition,
    ) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            relations,
            work,
        } = self;
        let progress = ProposalProgress::Realized { action, relations };
        match work.unavailable(cause) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }
}

/// A completed repair construction with the sole backend work authority.
pub struct RepairConstructed<'menu, P: Problem> {
    pub(crate) action: ActionCapability<'menu, P>,
    pub(crate) relations: CandidateRelationsPrefix<P::RequestAtom, P::RealizedAtom>,
    pub(crate) work: crate::work::BackendStage<'menu, P::Work, ProposalRoot<'menu, P>>,
}

impl<'menu, P: Problem> RepairConstructed<'menu, P> {
    /// Records one generated candidate and charges backend work.
    pub fn attempt(
        self,
        evidence: P::CandidateEvidence,
        used: BackendUsed<P>,
    ) -> ProposalStep<CandidateAttempt<'menu, P>, ProposalTerminal<'menu, P>> {
        let Self {
            action,
            relations,
            work,
        } = self;
        let ordinal = CandidateOrdinal::new(0);
        match work.complete(used) {
            Ok(BackendTransition::Advanced(materialization_work)) => {
                ProposalStep::Advanced(CandidateAttempt {
                    action,
                    relations,
                    ordinal,
                    evidence,
                    work: materialization_work,
                })
            }
            Ok(BackendTransition::Stopped(stop)) => {
                ProposalStep::Terminal(ProposalTerminal::stopped(
                    ProposalProgress::Attempted {
                        action,
                        relations,
                        ordinal,
                        evidence,
                    },
                    stop,
                ))
            }
            Err(rejection) => ProposalStep::Terminal(ProposalTerminal::accounting(
                ProposalProgress::Attempted {
                    action,
                    relations,
                    ordinal,
                    evidence,
                },
                rejection.into_evidence(),
            )),
        }
    }

    /// Stops after an executed backend failure.
    pub fn failed(
        self,
        used: BackendUsed<P>,
        failure: <<P::Work as crate::work::WorkSpec>::Backend as PhaseSpec<BackendSlot>>::Failure,
    ) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            relations,
            work,
        } = self;
        let progress = ProposalProgress::RepairConstructed { action, relations };
        match work.fail(used, failure) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }

    /// Stops when backend work could not start.
    pub fn unavailable(
        self,
        cause: <<P::Work as crate::work::WorkSpec>::Backend as PhaseSpec<BackendSlot>>::Precondition,
    ) -> ProposalTerminal<'menu, P> {
        let Self {
            action,
            relations,
            work,
        } = self;
        let progress = ProposalProgress::RepairConstructed { action, relations };
        match work.unavailable(cause) {
            Ok(stop) => ProposalTerminal::stopped(progress, stop),
            Err(rejection) => ProposalTerminal::accounting(progress, rejection.into_evidence()),
        }
    }
}
