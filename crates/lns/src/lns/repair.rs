// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed producer results for the five proposer-owned LNS phases.

use deterministic_rng::DeterministicRng;

use crate::proposal::{ActionCapability, Actions};
use crate::relation::{ChangedValue, OrderedValues, RelationEdges};
use crate::search::{
    BackendUsed, EvaluatedState, MaterializationUsed, Problem, RealizationUsed,
    RepairConstructionUsed, SelectionUsed,
};
use crate::work::{
    BackendSlot, MaterializationSlot, PhaseSpec, RealizationSlot, RepairConstructionSlot,
    SelectionSlot, WorkSpec,
};

use super::DestroySize;

/// Exact changed-to-realized relation carried by materialization facts.
pub type ChangedToRealized<P> = RelationEdges<
    ChangedValue<<P as Problem>::DecisionAtom, <P as Problem>::DecisionValue>,
    <P as Problem>::RealizedAtom,
>;

type SelectionFailure<P> =
    <<<P as Problem>::Work as WorkSpec>::Selection as PhaseSpec<SelectionSlot>>::Failure;
type SelectionPrecondition<P> =
    <<<P as Problem>::Work as WorkSpec>::Selection as PhaseSpec<SelectionSlot>>::Precondition;
type RealizationFailure<P> =
    <<<P as Problem>::Work as WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Failure;
type RealizationPrecondition<P> =
    <<<P as Problem>::Work as WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Precondition;
type RepairConstructionFailure<P> = <<<P as Problem>::Work as WorkSpec>::RepairConstruction as PhaseSpec<
    RepairConstructionSlot,
>>::Failure;
type RepairConstructionPrecondition<P> = <<<P as Problem>::Work as WorkSpec>::RepairConstruction as PhaseSpec<
    RepairConstructionSlot,
>>::Precondition;
type BackendFailure<P> =
    <<<P as Problem>::Work as WorkSpec>::Backend as PhaseSpec<BackendSlot>>::Failure;
type BackendPrecondition<P> =
    <<<P as Problem>::Work as WorkSpec>::Backend as PhaseSpec<BackendSlot>>::Precondition;
type MaterializationFailure<P> = <<<P as Problem>::Work as WorkSpec>::Materialization as PhaseSpec<
    MaterializationSlot,
>>::Failure;
type MaterializationPrecondition<P> = <<<P as Problem>::Work as WorkSpec>::Materialization as PhaseSpec<
    MaterializationSlot,
>>::Precondition;

/// One producer-owned phase result.
///
/// Failure retains exact work because the phase executed. Unavailability is a
/// typed precondition-only exit and therefore carries no fabricated used work.
pub enum ProducerPhase<Output, Used, Failure, Precondition> {
    /// The phase completed with its output and exact executed work.
    Completed {
        /// Facts or value produced by the phase.
        output: Output,
        /// Exact work consumed while producing `output`.
        used: Used,
    },
    /// The phase executed but rejected or failed before producing valid output.
    Failed {
        /// Exact work consumed before the failure was established.
        used: Used,
        /// Typed producer-owned failure evidence.
        failure: Failure,
    },
    /// A typed precondition prevented the phase from starting.
    Unavailable {
        /// Exact reason execution could not begin.
        cause: Precondition,
    },
}

impl<Output, Used, Failure, Precondition> ProducerPhase<Output, Used, Failure, Precondition> {
    /// Records a phase that completed with exact output and work.
    pub fn completed(output: Output, used: Used) -> Self {
        Self::Completed { output, used }
    }

    /// Records a phase that executed and failed with exact work.
    pub fn failed(used: Used, failure: Failure) -> Self {
        Self::Failed { used, failure }
    }

    /// Records a typed precondition that prevented execution.
    pub fn unavailable(cause: Precondition) -> Self {
        Self::Unavailable { cause }
    }

    /// Transforms only completed output while retaining work and every stop
    /// fact unchanged.
    pub fn map_output<Mapped>(
        self,
        map: impl FnOnce(Output) -> Mapped,
    ) -> ProducerPhase<Mapped, Used, Failure, Precondition> {
        match self {
            Self::Completed { output, used } => ProducerPhase::Completed {
                output: map(output),
                used,
            },
            Self::Failed { used, failure } => ProducerPhase::Failed { used, failure },
            Self::Unavailable { cause } => ProducerPhase::Unavailable { cause },
        }
    }
}

/// The action-selection result returned by a repair implementation.
pub enum RepairSelection<'menu, P: Problem> {
    /// One engine-minted capability was selected after executing selection work.
    Selected {
        /// Consuming capability borrowed from this transaction's sealed menu.
        action: ActionCapability<'menu, P>,
        /// Exact selection work, including every inspected menu entry.
        used: SelectionUsed<P>,
    },
    /// Selection executed but could not return a valid action.
    Failed {
        /// Exact work consumed before selection failed.
        used: SelectionUsed<P>,
        /// Typed selection failure evidence.
        failure: SelectionFailure<P>,
    },
    /// Selection could not start because a typed precondition was unmet.
    Unavailable {
        /// Exact reason selection could not begin.
        cause: SelectionPrecondition<P>,
    },
}

/// Exact dependency-closed facts produced by realization.
pub struct RealizationFacts<P: Problem> {
    /// Dependency-closed atoms that the selected request actually affects.
    pub realized: OrderedValues<P::RealizedAtom>,
    /// Exact relation from every requested atom to its realized dependencies.
    pub requested_to_realized: RelationEdges<P::RequestAtom, P::RealizedAtom>,
}

/// Successfully realized facts plus their exact used work.
pub struct RealizedRepair<P: Problem> {
    /// Realized atoms and their relation to the selected request.
    pub facts: RealizationFacts<P>,
    /// Exact work consumed by realization.
    pub used: RealizationUsed<P>,
}

/// Realized repair whose backend construction completed.
pub struct ConstructedRepair<P: Problem> {
    /// Lossless output of the preceding realization phase.
    pub realized: RealizedRepair<P>,
    /// Exact work consumed while constructing the backend request.
    pub used: RepairConstructionUsed<P>,
}

/// Candidate-producing backend result awaiting materialization.
pub struct AttemptedRepair<P: Problem> {
    /// Lossless output through repair construction.
    pub constructed: ConstructedRepair<P>,
    /// Readable problem-owned evidence for the backend candidate attempt.
    pub evidence: P::CandidateEvidence,
    /// Exact work consumed by the backend attempt.
    pub used: BackendUsed<P>,
}

/// Exact state and changed facts produced by materialization.
pub struct MaterializationFacts<P: Problem> {
    /// Candidate state produced by applying the backend result.
    pub state: P::State,
    /// Exact decision values that differ from the current state.
    pub changed: OrderedValues<ChangedValue<P::DecisionAtom, P::DecisionValue>>,
    /// Exact relation proving that every changed value belongs to realized scope.
    pub changed_to_realized: ChangedToRealized<P>,
}

/// Borrowed engine state needed to select one sealed action capability.
pub struct SelectionContext<'menu, 'context, P: Problem> {
    /// Problem contract for this run.
    pub problem: &'context P,
    /// Current evaluated state from which the transaction starts.
    pub current: &'context EvaluatedState<P>,
    /// Policy-selected destroy size for this transaction.
    pub destroy: DestroySize,
    /// Engine-minted action capabilities for the current menu.
    pub actions: Actions<'menu, P>,
    /// Deterministic transaction RNG authority.
    pub rng: &'context mut DeterministicRng,
}

/// Borrowed engine state needed to execute a selected repair.
pub struct RepairContext<'context, P: Problem> {
    /// Problem contract for this run.
    pub problem: &'context P,
    /// Current evaluated state from which the transaction starts.
    pub current: &'context EvaluatedState<P>,
    /// Policy-selected destroy size for this transaction.
    pub destroy: DestroySize,
    /// Exact requested scope derived from the consumed action capability.
    pub requested: &'context OrderedValues<P::RequestAtom>,
    /// Deterministic transaction RNG authority.
    pub rng: &'context mut DeterministicRng,
}

/// Lossless result of realization through materialization.
pub enum RepairResult<P: Problem> {
    /// Realization executed and deliberately produced no candidate.
    RealizationPassed {
        /// Exact realization work, including typed pass evidence.
        used: RealizationUsed<P>,
    },
    /// Realization executed and failed before producing valid realized facts.
    RealizationFailed {
        /// Exact realization work consumed before failure.
        used: RealizationUsed<P>,
        /// Typed realization failure evidence.
        failure: RealizationFailure<P>,
    },
    /// Realization could not start because a precondition was unmet.
    RealizationUnavailable {
        /// Exact reason realization could not begin.
        cause: RealizationPrecondition<P>,
    },
    /// Repair construction failed after successful realization.
    RepairConstructionFailed {
        /// Successfully realized facts and their work evidence.
        realized: RealizedRepair<P>,
        /// Exact construction work consumed before failure.
        used: RepairConstructionUsed<P>,
        /// Typed repair-construction failure evidence.
        failure: RepairConstructionFailure<P>,
    },
    /// Repair construction could not start after successful realization.
    RepairConstructionUnavailable {
        /// Successfully realized facts and their work evidence.
        realized: RealizedRepair<P>,
        /// Exact reason construction could not begin.
        cause: RepairConstructionPrecondition<P>,
    },
    /// The backend executed and failed after successful construction.
    BackendFailed {
        /// Lossless facts and work through repair construction.
        constructed: ConstructedRepair<P>,
        /// Exact backend work consumed before failure.
        used: BackendUsed<P>,
        /// Typed backend failure evidence.
        failure: BackendFailure<P>,
    },
    /// The backend could not start after successful construction.
    BackendUnavailable {
        /// Lossless facts and work through repair construction.
        constructed: ConstructedRepair<P>,
        /// Exact reason backend execution could not begin.
        cause: BackendPrecondition<P>,
    },
    /// Materialization executed and failed after a completed backend attempt.
    MaterializationFailed {
        /// Lossless facts and work through the backend attempt.
        attempted: AttemptedRepair<P>,
        /// Exact materialization work consumed before failure.
        used: MaterializationUsed<P>,
        /// Typed materialization failure evidence.
        failure: MaterializationFailure<P>,
    },
    /// Materialization could not start after a completed backend attempt.
    MaterializationUnavailable {
        /// Lossless facts and work through the backend attempt.
        attempted: AttemptedRepair<P>,
        /// Exact reason materialization could not begin.
        cause: MaterializationPrecondition<P>,
    },
    /// All five producer phases completed with one candidate state.
    Candidate {
        /// Lossless facts and work through the backend attempt.
        attempted: AttemptedRepair<P>,
        /// Candidate state, changed values, and their realized-scope relation.
        materialized: MaterializationFacts<P>,
        /// Exact work consumed by materialization.
        used: MaterializationUsed<P>,
    },
}

/// One deterministic destroy/repair producer.
///
/// Selection receives engine-minted capabilities and must return one of them;
/// the subsequent call receives the requested scope derived exactly once by
/// `ProposalMenu::select`. Every result explicitly reports the reached phase's
/// work, failure, or precondition without exposing raw work permits.
pub trait Repair<P: Problem> {
    /// Reusable run-local scratch state owned by [`crate::lns::LnsProposer`].
    type Workspace;

    /// Creates fresh scratch state for a run of this repair.
    fn new_workspace(&self) -> Self::Workspace;

    /// Selects one capability from the current transaction's sealed action menu.
    ///
    /// An unavailable result is valid only when selection could not begin. Once
    /// any action is inspected, a non-selection must retain executed work as a
    /// typed failure.
    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, P>,
        workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, P>
    where
        P::ActionEvidence: 'menu;

    /// Executes realization through materialization for the selected request.
    ///
    /// Every exit retains all successfully completed prefix facts and the exact
    /// work, failure, or precondition belonging to the current phase.
    fn repair(
        &self,
        context: RepairContext<'_, P>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<P>;
}
