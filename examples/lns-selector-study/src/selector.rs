// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Study-local dispatch over the specified selector arms.

use std::num::NonZeroU64;

use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, ConflictWalk, ConflictWalkWorkspace, ConflictedK,
    DestroySize, DeterministicRng, EvaluatedCandidateFacts, EvaluatedState, EvaluationContext,
    IncidenceWeighted, IncidenceWeightedWorkspace, LegalVariables, MinConflictsProblem,
    PhaseExecution, Problem, RandomK, RelatedVariables, RelatedWalk, RelatedWalkWorkspace,
    SelectFreed, VariableId,
};

/// One of the five specified destroy-set selectors.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SelectorArm {
    /// Uniform selection over the whole variable vocabulary.
    RandomK(RandomK),
    /// Uniform selection over currently conflicted variables.
    ConflictedK(ConflictedK),
    /// Selection with mass `conflict incidence + 1`.
    IncidenceWeighted(IncidenceWeighted),
    /// Connected-frontier selection over current violated conflicts.
    ConflictWalk(ConflictWalk),
    /// Mixed uniform and arity-discounted static-relationship selection.
    RelatedWalk(RelatedWalk),
}

impl SelectorArm {
    /// Constructs every study arm in its canonical report order.
    #[must_use]
    pub fn all() -> [Self; 5] {
        [
            Self::RandomK(RandomK),
            Self::ConflictedK(ConflictedK),
            Self::IncidenceWeighted(IncidenceWeighted::with_floor(NonZeroU64::MIN)),
            Self::ConflictWalk(ConflictWalk),
            Self::RelatedWalk(RelatedWalk),
        ]
    }

    /// The stable specified protocol label for this arm.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::RandomK(_) => "RandomK",
            Self::ConflictedK(_) => "ConflictedK",
            Self::IncidenceWeighted(_) => "IncidenceWeighted(floor1)",
            Self::ConflictWalk(_) => "ConflictWalk",
            Self::RelatedWalk(_) => "RelatedWalk",
        }
    }
}

impl<P> SelectFreed<P> for SelectorArm
where
    P: MinConflictsProblem + RelatedVariables,
{
    type Workspace = SelectorWorkspace;

    fn select(
        &self,
        problem: &P,
        current: &EvaluatedState<P>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        match self {
            Self::RandomK(selector) => {
                selector.select(problem, current, legal, destroy, rng, &mut (), selected);
            }
            Self::ConflictedK(selector) => {
                selector.select(problem, current, legal, destroy, rng, &mut (), selected);
            }
            Self::IncidenceWeighted(selector) => {
                selector.select(
                    problem,
                    current,
                    legal,
                    destroy,
                    rng,
                    &mut workspace.incidence,
                    selected,
                );
            }
            Self::ConflictWalk(selector) => {
                selector.select(
                    problem,
                    current,
                    legal,
                    destroy,
                    rng,
                    &mut workspace.conflict,
                    selected,
                );
            }
            Self::RelatedWalk(selector) => {
                selector.select(
                    problem,
                    current,
                    legal,
                    destroy,
                    rng,
                    &mut workspace.related,
                    selected,
                );
            }
        }
    }
}

/// Reusable superset workspace for all selector-study policy arms.
#[derive(Debug, Default)]
pub struct SelectorWorkspace {
    incidence: IncidenceWeightedWorkspace,
    conflict: ConflictWalkWorkspace,
    related: RelatedWalkWorkspace,
}

/// A problem view that makes every static relationship occurrence unweighted.
///
/// It delegates state evaluation and repair menus without modification. Only
/// the arity attached to relationships is rewritten to two, so
/// [`RelatedWalk`]'s structural mass becomes proportional to occurrence count
/// while its branching, fallback, and sampling algorithm remain unchanged.
pub struct UnweightedRelated<P> {
    inner: P,
}

impl<P> UnweightedRelated<P> {
    /// Wraps `inner` without changing its state or evaluation contracts.
    #[must_use]
    pub const fn new(inner: P) -> Self {
        Self { inner }
    }

    /// Borrows the wrapped problem for shared run accounting.
    pub const fn inner(&self) -> &P {
        &self.inner
    }
}

impl<P: Problem> Problem for UnweightedRelated<P> {
    type State = P::State;
    type Quality = P::Quality;
    type Evaluation = P::Evaluation;
    type Inventory = P::Inventory;
    type StateKey = P::StateKey;
    type Menu = P::Menu;
    type ActionEvidence = P::ActionEvidence;
    type CandidateEvidence = P::CandidateEvidence;
    type RequestAtom = P::RequestAtom;
    type RealizedAtom = P::RealizedAtom;
    type DecisionAtom = P::DecisionAtom;
    type DecisionValue = P::DecisionValue;
    type RealizationValidationError = P::RealizationValidationError;
    type FinalValidationError = P::FinalValidationError;
    type Work = P::Work;

    fn inventory(&self) -> &Self::Inventory {
        self.inner.inventory()
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        self.inner.state_key(state)
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        self.inner.legal_menu(state)
    }

    fn requested_scope(
        &self,
        action: &Self::ActionEvidence,
    ) -> constraint_solver_lns::OrderedValues<Self::RequestAtom> {
        self.inner.requested_scope(action)
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        self.inner
            .validate_candidate_submission(current, facts, state)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        self.inner.evaluate_with_work(state, context)
    }

    fn validate_evaluated_candidate(
        &self,
        current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), constraint_solver_lns::ValidationUsed<Self>, Self::FinalValidationError>
    {
        self.inner.validate_evaluated_candidate(current, candidate)
    }
}

impl<P: MinConflictsProblem> MinConflictsProblem for UnweightedRelated<P> {
    type Value = P::Value;

    fn candidates(&self, state: &[Self::Value], variable: VariableId, menu: &mut Vec<Self::Value>) {
        self.inner.candidates(state, variable, menu);
    }

    fn conflicts_incident_to(
        &self,
        state: &[Self::Value],
        variable: VariableId,
        scope_values: &mut Vec<Self::Value>,
    ) -> u32 {
        self.inner
            .conflicts_incident_to(state, variable, scope_values)
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence {
        self.inner.candidate_evidence(repaired, state)
    }

    fn min_conflicts_selection_used(
        &self,
        inspected: usize,
        action: &Self::ActionEvidence,
    ) -> constraint_solver_lns::SelectionUsed<Self> {
        self.inner.min_conflicts_selection_used(inspected, action)
    }

    fn min_conflicts_selection_unavailable(
        &self,
        destroy: DestroySize,
    ) -> constraint_solver_lns::min_conflicts::SelectionPrecondition<Self> {
        self.inner.min_conflicts_selection_unavailable(destroy)
    }

    fn min_conflicts_selection_failed(
        &self,
        inspected: usize,
        destroy: DestroySize,
    ) -> (
        constraint_solver_lns::SelectionUsed<Self>,
        constraint_solver_lns::min_conflicts::SelectionFailure<Self>,
    ) {
        self.inner
            .min_conflicts_selection_failed(inspected, destroy)
    }

    fn min_conflicts_realization(
        &self,
        requested: &constraint_solver_lns::OrderedValues<Self::RequestAtom>,
        repaired: &[VariableId],
    ) -> constraint_solver_lns::min_conflicts::MinConflictsRealization<Self> {
        self.inner
            .min_conflicts_realization(requested, repaired)
            .map_output(|output| constraint_solver_lns::RealizationFacts {
                realized: output.realized,
                requested_to_realized: output.requested_to_realized,
            })
    }

    fn min_conflicts_repair_construction(
        &self,
        realized: &constraint_solver_lns::RealizationFacts<Self>,
    ) -> constraint_solver_lns::min_conflicts::MinConflictsRepairConstruction<Self> {
        let inner_realized = constraint_solver_lns::RealizationFacts {
            realized: realized.realized.clone(),
            requested_to_realized: realized.requested_to_realized.clone(),
        };
        self.inner
            .min_conflicts_repair_construction(&inner_realized)
    }

    fn min_conflicts_backend(
        &self,
        realized: &constraint_solver_lns::RealizationFacts<Self>,
        probes: u64,
    ) -> constraint_solver_lns::min_conflicts::MinConflictsBackend<Self> {
        let inner_realized = constraint_solver_lns::RealizationFacts {
            realized: realized.realized.clone(),
            requested_to_realized: realized.requested_to_realized.clone(),
        };
        self.inner.min_conflicts_backend(&inner_realized, probes)
    }

    fn min_conflicts_materialization(
        &self,
        current: &EvaluatedState<Self>,
        state: Self::State,
        realized: &constraint_solver_lns::RealizationFacts<Self>,
    ) -> constraint_solver_lns::min_conflicts::MinConflictsMaterialization<Self> {
        let inner_realized = constraint_solver_lns::RealizationFacts {
            realized: realized.realized.clone(),
            requested_to_realized: realized.requested_to_realized.clone(),
        };
        self.inner
            .min_conflicts_materialization(current, state, &inner_realized)
            .map_output(|output| constraint_solver_lns::MaterializationFacts {
                state: output.state,
                changed: output.changed,
                changed_to_realized: output.changed_to_realized,
            })
    }
}

impl<P: constraint_solver_lns::DestroyActionProblem> constraint_solver_lns::DestroyActionProblem
    for UnweightedRelated<P>
{
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        self.inner.destroy_size(action)
    }
}

impl<P> RelatedVariables for UnweightedRelated<P>
where
    P: MinConflictsProblem + RelatedVariables,
{
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        let prefix_len = out.len();
        self.inner.related(variable, out);
        for (candidate, arity) in &mut out[prefix_len..] {
            assert!(
                *arity >= 2,
                "unweighted relationship view received invalid arity {} for candidate {}",
                arity,
                candidate.0,
            );
            *arity = 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use constraint_solver_lns::{
        ConflictWalk, ConflictedK, CspProblem, DestroySize, DeterministicRng, IncidenceWeighted,
        RandomK, RelatedVariables as _, RelatedWalk, ReproducibleRng as _, VariableId,
        VariableSelectionWorkspace, with_selected_variables,
    };

    use super::{SelectorArm, UnweightedRelated};

    #[test]
    fn canonical_arm_labels_are_complete_and_distinct() {
        let labels = SelectorArm::all().map(|arm| arm.label());
        assert_eq!(
            labels,
            [
                "RandomK",
                "ConflictedK",
                "IncidenceWeighted(floor1)",
                "ConflictWalk",
                "RelatedWalk",
            ]
        );
    }

    fn selected<S: constraint_solver_lns::SelectFreed<CspProblem<u8>>>(
        selector: S,
    ) -> (Vec<VariableId>, constraint_solver_lns::RngEvidence) {
        let mut problem = CspProblem::new();
        let variables = problem.variables(3, vec![0_u8, 1, 2]);
        problem.constraint(variables, |values| {
            matches!(values, [first, second, third]
                if first != second && second != third && first != third)
        });
        let current = constraint_solver_lns::RunSetupEvaluation::evaluate(&problem, vec![0, 0, 0])
            .into_parts()
            .0;
        let mut rng = DeterministicRng::new(29);
        let mut scratch = VariableSelectionWorkspace::new(selector.new_workspace());
        let freed = with_selected_variables(
            &problem,
            &current,
            &selector,
            DestroySize::new(NonZeroUsize::MIN.saturating_add(1)),
            &mut scratch,
            &mut rng,
            |selection, _rng| selection.ids().collect::<Vec<_>>(),
        );
        (freed, rng.evidence())
    }

    #[test]
    fn every_dispatch_arm_is_bit_identical_to_its_policy() {
        let floor_one = std::num::NonZeroU64::MIN;
        for (direct, dispatched) in [
            (selected(RandomK), selected(SelectorArm::RandomK(RandomK))),
            (
                selected(ConflictedK),
                selected(SelectorArm::ConflictedK(ConflictedK)),
            ),
            (
                selected(IncidenceWeighted::with_floor(floor_one)),
                selected(SelectorArm::IncidenceWeighted(
                    IncidenceWeighted::with_floor(floor_one),
                )),
            ),
            (
                selected(ConflictWalk),
                selected(SelectorArm::ConflictWalk(ConflictWalk)),
            ),
            (
                selected(RelatedWalk),
                selected(SelectorArm::RelatedWalk(RelatedWalk)),
            ),
        ] {
            assert_eq!(dispatched, direct);
        }
    }

    #[test]
    fn unweighted_view_rewrites_only_the_appended_suffix() {
        let mut problem = CspProblem::new();
        let variables = problem.variables(3, vec![0_u8, 1]);
        problem.constraint(variables.clone(), |_values| true);
        let wrapped = UnweightedRelated::new(problem);
        let sentinel = (constraint_solver_lns::VariableId(99), 17_u32);
        let mut related = vec![sentinel];

        wrapped.related(variables[0], &mut related);

        assert_eq!(related[0], sentinel, "the caller-owned prefix is untouched");
        assert_eq!(
            &related[1..],
            &[(variables[1], 2), (variables[2], 2)],
            "only provider-appended arities become unweighted"
        );
    }
}
