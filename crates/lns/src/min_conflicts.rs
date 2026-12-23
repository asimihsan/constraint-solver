// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Min-conflicts repair over conflict-bearing problems, and the solve
//! entry for declared ones.
//!
//! The repair is the local-search step of Russell & Norvig, *AIMA*
//! (4th ed.), §5.4, lifted into a destroy/repair move: free a set of
//! variables, then reassign each to a value from its candidate menu
//! minimizing the count of conflicts incident to it, ties broken
//! uniformly at random (the pseudocode's "randomly chosen from the
//! minima"). Incident counting is exact for this ranking: when only one
//! variable changes, only its incident conflicts can change.
//!
//! The repair searches any [`MinConflictsProblem`]: the declared layer
//! implements it for [`CspProblem`] with static domains, and problems
//! whose conflicts are computed rather than declared (geometry,
//! adjacency) implement it directly, including candidate menus
//! regenerated from the current state.
//!
//! One recorded deviation from the pseudocode: MIN-CONFLICTS returns
//! `failure` after `max_steps`, while this engine returns a typed
//! terminal with the best assignment so far retained — a run that did
//! not solve still reports what it found and why it stopped.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::conflict::{ConflictEvaluation, VariableId};
use crate::lns::{DestroySize, MaterializationFacts, ProducerPhase, RealizationFacts};
use crate::search::{
    BackendUsed, EvaluatedState, MaterializationUsed, Problem, RealizationUsed,
    RepairConstructionUsed, SelectionUsed,
};
use crate::variable_selection::VariableSelectionWorkspace;
use crate::variable_selection::{ScoredRealizationEvidence, VariableScoreRow};
use crate::work::{
    BackendSlot, MaterializationSlot, PhaseSpec, RealizationSlot, RepairConstructionSlot,
    SelectionSlot, WorkSpec,
};

mod repair;
mod scored;
mod selection;

use repair::{materialize, run_sequential_backend};
pub use scored::{ScoredMinConflictsRepair, ScoredMinConflictsWorkspace};

pub use selection::{
    ConflictWalk, ConflictWalkWorkspace, ConflictedK, IncidenceWeighted,
    IncidenceWeightedWorkspace, RandomK, RelatedWalk, RelatedWalkWorkspace, SelectFreed,
};

/// A search space for min-conflicts repair: total assignments over
/// per-variable candidate menus, evaluated to a conflict set.
///
/// The declared layer implements this for [`CspProblem`], serving each
/// variable's static domain as its menu. Problems whose conflicts are
/// *computed* rather than declared — geometric overlap, graph adjacency —
/// implement it directly on their own [`Problem`] type: the conflict
/// structure enters through the evaluation type equation
/// (`Evaluation = ConflictEvaluation<Quality>`) either way, and menus may
/// be regenerated from the current state (candidate positions derived
/// from current geometry, for example).
pub trait MinConflictsProblem:
    Problem<
        State = Vec<<Self as MinConflictsProblem>::Value>,
        Evaluation = ConflictEvaluation<<Self as Problem>::Quality>,
    > + Sized
{
    /// One assignable value.
    type Value: Copy + Eq;

    /// Appends `variable`'s candidate menu in the neighborhood of
    /// `state` to `menu` (the caller clears it first). The repair only
    /// asks about variables addressing the current state's slots, so
    /// implementations may index directly. The menu may depend on the
    /// current state, and it may be empty — the variable then keeps its
    /// value for this move. Menu order is part of the replay contract:
    /// identical states must yield identical menus. A repeated value is
    /// probed and charged once, in its first position — menus behave as
    /// ordered sets.
    fn candidates(&self, state: &[Self::Value], variable: VariableId, menu: &mut Vec<Self::Value>);

    /// How many conflicts are incident to `variable` on `state` — the
    /// counting probe of min-conflicts. Counting, not boolean: the
    /// repair ranks candidate values by this count, and only conflicts
    /// touching the probed variable can change when only that variable
    /// changes.
    ///
    /// The count must equal the incidence the evaluation derives —
    /// `evaluate(state)`'s conflict set counting the conflicts whose
    /// scope names `variable` — or ranking (this probe) and acceptance
    /// (the evaluated score) silently disagree and the search degrades
    /// with no error. State that law once here; the fixtures' agreement
    /// laws are the template for pinning it per implementation.
    /// `scope_values` is a reusable buffer for implementations that gather
    /// scope values per probe; implementations that need no buffer
    /// ignore it.
    fn conflicts_incident_to(
        &self,
        state: &[Self::Value],
        variable: VariableId,
        scope_values: &mut Vec<Self::Value>,
    ) -> u32;

    /// Builds readable candidate evidence from repaired variables and state.
    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence;

    /// Exact work used to scan `inspected` sealed actions and select `action`.
    fn min_conflicts_selection_used(
        &self,
        inspected: usize,
        action: &Self::ActionEvidence,
    ) -> SelectionUsed<Self>;

    /// Typed precondition when the sealed menu is empty before scanning.
    fn min_conflicts_selection_unavailable(
        &self,
        destroy: DestroySize,
    ) -> SelectionPrecondition<Self>;

    /// Exact executed work and failure after a non-empty scan found no match.
    fn min_conflicts_selection_failed(
        &self,
        inspected: usize,
        destroy: DestroySize,
    ) -> (SelectionUsed<Self>, SelectionFailure<Self>);

    /// Maps selected variables into exact problem-owned realized facts/work.
    fn min_conflicts_realization(
        &self,
        requested: &crate::OrderedValues<Self::RequestAtom>,
        repaired: &[VariableId],
    ) -> MinConflictsRealization<Self>;

    /// Reports construction of the repair backend request.
    fn min_conflicts_repair_construction(
        &self,
        realized: &RealizationFacts<Self>,
    ) -> MinConflictsRepairConstruction<Self>;

    /// Reports exact candidate probes spent by the deterministic backend.
    fn min_conflicts_backend(
        &self,
        realized: &RealizationFacts<Self>,
        probes: u64,
    ) -> MinConflictsBackend<Self>;

    /// Maps the backend state into exact changed facts and work.
    fn min_conflicts_materialization(
        &self,
        current: &EvaluatedState<Self>,
        state: Self::State,
        realized: &RealizationFacts<Self>,
    ) -> MinConflictsMaterialization<Self>;
}

/// Problem-owned accounting boundary for scored exact-k realization.
///
/// The scored selector owns domain admission, score-row validation, exact-k
/// resolution, and its typed work evidence. A problem owns the meaning of
/// that evidence in its realization phase: it may retain the evidence in its
/// realization work, accept the selected cells, or classify an invocation as
/// an executed pass/failure. No default implementation exists, so a scored
/// repair cannot silently discard scorer evidence or fall back to another
/// selector.
pub trait AccountScoredRealization<S>: MinConflictsProblem
where
    S: crate::variable_selection::ScoreFreed<Self>,
{
    /// Maps a resolved exact-k selection into the ordinary realization phase.
    fn scored_selected(
        &self,
        requested: &crate::OrderedValues<Self::RequestAtom>,
        selected: &[VariableId],
        scores: &[VariableScoreRow],
        evidence: ScoredEvidence<Self, S>,
    ) -> MinConflictsRealization<Self>;

    /// Maps a deliberate scorer abstention to an executed realization pass.
    fn scored_abstained(&self, evidence: ScoredEvidence<Self, S>) -> RealizationUsed<Self>;

    /// Maps scorer or score-row failure to executed realization failure.
    fn scored_failed(
        &self,
        evidence: ScoredEvidence<Self, S>,
    ) -> (RealizationUsed<Self>, ScoredRealizationFailure<Self>);

    /// Maps exact-k domain admission failure to a realization precondition.
    fn scored_domain_too_small(
        &self,
        cause: crate::LegalDomainTooSmall,
    ) -> ScoredRealizationPrecondition<Self>;
}

/// Scorer evidence retained by a problem's realization work.
pub type ScoredEvidence<P, S> = ScoredRealizationEvidence<
    <S as crate::variable_selection::ScoreFreed<P>>::ProjectionWork,
    <S as crate::variable_selection::ScoreFreed<P>>::ScorerWork,
    crate::ScoredResolverWork,
    <S as crate::variable_selection::ScoreFreed<P>>::AbstentionCause,
    <S as crate::variable_selection::ScoreFreed<P>>::Failure,
>;

/// Realization failure type selected by a problem work specification.
pub type ScoredRealizationFailure<P> =
    <<<P as Problem>::Work as WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Failure;

/// Realization precondition type selected by a problem work specification.
pub type ScoredRealizationPrecondition<P> =
    <<<P as Problem>::Work as WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Precondition;

/// Converts caller-owned projection or scorer work into exact generic units.
pub trait ScoredWorkUnits {
    /// Exact count charged to the realization phase.
    fn scored_work_units(&self) -> u64;
}

impl ScoredWorkUnits for usize {
    fn scored_work_units(&self) -> u64 {
        u64::try_from(*self).unwrap_or(u64::MAX)
    }
}

impl ScoredWorkUnits for u64 {
    fn scored_work_units(&self) -> u64 {
        *self
    }
}

/// Selection precondition type chosen by a min-conflicts problem's work spec.
pub type SelectionPrecondition<P> =
    <<<P as Problem>::Work as WorkSpec>::Selection as PhaseSpec<SelectionSlot>>::Precondition;
/// Selection failure type chosen by a min-conflicts problem's work spec.
pub type SelectionFailure<P> =
    <<<P as Problem>::Work as WorkSpec>::Selection as PhaseSpec<SelectionSlot>>::Failure;
/// Realization result with problem-selected work, failure, and precondition types.
pub type MinConflictsRealization<P> = ProducerPhase<
    RealizationFacts<P>,
    RealizationUsed<P>,
    <<<P as Problem>::Work as WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Failure,
    <<<P as Problem>::Work as WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Precondition,
>;
/// Repair-construction result with problem-selected evidence types.
pub type MinConflictsRepairConstruction<P> =
    ProducerPhase<
        (),
        RepairConstructionUsed<P>,
        <<<P as Problem>::Work as WorkSpec>::RepairConstruction as PhaseSpec<
            RepairConstructionSlot,
        >>::Failure,
        <<<P as Problem>::Work as WorkSpec>::RepairConstruction as PhaseSpec<
            RepairConstructionSlot,
        >>::Precondition,
    >;
/// Backend result with problem-selected work, failure, and precondition types.
pub type MinConflictsBackend<P> = ProducerPhase<
    (),
    BackendUsed<P>,
    <<<P as Problem>::Work as WorkSpec>::Backend as PhaseSpec<BackendSlot>>::Failure,
    <<<P as Problem>::Work as WorkSpec>::Backend as PhaseSpec<BackendSlot>>::Precondition,
>;
/// Materialization result carrying exact candidate state and changed facts.
pub type MinConflictsMaterialization<P> = ProducerPhase<
    MaterializationFacts<P>,
    MaterializationUsed<P>,
    <<<P as Problem>::Work as WorkSpec>::Materialization as PhaseSpec<
        MaterializationSlot,
    >>::Failure,
    <<<P as Problem>::Work as WorkSpec>::Materialization as PhaseSpec<
        MaterializationSlot,
    >>::Precondition,
>;

/// Cumulative candidate-probe evidence for min-conflicts repair.
///
/// One probe is one candidate value evaluated against its variable's
/// incident conflicts ([`MinConflictsProblem::conflicts_incident_to`]);
/// a reassignment spends exactly one probe per menu entry, so a run's
/// total is derivable from its freed-set sizes and menu sizes. Probes
/// are **evidence, not budget**: the engine's horizon stays counted in
/// whole iterations ([`crate::IterationBudget`]), and probe-based charging
/// remains evidence-gated. Handles are cheap clones of one shared
/// counter — keep one and give another to
/// [`MinConflictsRepair::metered`]; totals accumulate across every run
/// that repair touches.
#[derive(Clone, Debug, Default)]
pub struct ProbeMeter(Arc<AtomicU64>);

impl ProbeMeter {
    /// A fresh meter at zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Total candidate probes charged so far.
    #[must_use]
    pub fn probes(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    fn charge(&self, probes: u64) {
        self.0.fetch_add(probes, Ordering::Relaxed);
    }
}

/// The library-owned destroy/repair move for conflict-bearing problems:
/// free variables per [`SelectFreed`], then reassign each by
/// min-conflicts over its candidate menu.
///
/// RNG discipline: the selector owns its selection order and RNG
/// consumption. The provided [`RandomK`] and [`ConflictedK`] selectors perform
/// one reservoir
/// sample; its draw count grows with the pool beyond the sample size.
/// After selection, repair draws exactly once per freed variable whose menu
/// is non-empty (an empty menu keeps the value and draws nothing). Variables
/// are reassigned in selector output order, and each reassignment regenerates
/// its menu from the partially-updated state. These facts are part of the
/// replay contract.
#[derive(Clone, Debug)]
pub struct MinConflictsRepair<S> {
    selector: S,
    meter: Option<ProbeMeter>,
}

/// Execution workspace for [`MinConflictsRepair`].
#[derive(Debug)]
pub struct MinConflictsWorkspace<S, V> {
    selection: VariableSelectionWorkspace<S>,
    repair: MinConflictsRepairBuffers<V>,
}

#[derive(Debug)]
pub(crate) struct MinConflictsRepairBuffers<V> {
    menu: Vec<V>,
    scope_values: Vec<V>,
    minima: Vec<V>,
}

impl<V> Default for MinConflictsRepairBuffers<V> {
    fn default() -> Self {
        Self {
            menu: Vec::new(),
            scope_values: Vec::new(),
            minima: Vec::new(),
        }
    }
}

impl<S, V> MinConflictsWorkspace<S, V> {
    fn new(selector: S) -> Self {
        Self {
            selection: VariableSelectionWorkspace::new(selector),
            repair: MinConflictsRepairBuffers::default(),
        }
    }
}

impl<S: Default, V> Default for MinConflictsWorkspace<S, V> {
    fn default() -> Self {
        Self::new(S::default())
    }
}

impl<S> MinConflictsRepair<S> {
    /// A repair freeing variables per `selector`.
    #[must_use]
    pub const fn new(selector: S) -> Self {
        Self {
            selector,
            meter: None,
        }
    }

    /// The same repair, charging every candidate probe to `meter`.
    #[must_use]
    pub fn metered(self, meter: ProbeMeter) -> Self {
        Self {
            meter: Some(meter),
            ..self
        }
    }
}
