// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the conflict vocabulary and the conflict-bearing evaluation.
//!
//! The construction claims come first: the score's violation count equals
//! the conflict count by construction, and the incidence index equals a
//! recount over every scope. Then the composition claim: a problem whose
//! evaluation carries conflicts runs through the unmodified engine end to
//! end — deterministic per seed, target-stoppable at feasibility, with
//! the carried conflict set readable on every evaluated state exactly
//! where a repair would read it.
//!
//! The fixture is a deliberately held-out-safe toy (adjacent duplicates
//! in a byte vector). Graph coloring is reserved untouched as the
//! post-freeze change-surface proof and must not appear here.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::NonZeroU64;

use constraint_solver_lns::{
    AcceptancePolicy, CandidateFacts, CandidateValidationError, CandidateValidationErrorData,
    ChangedValue, Conflict, ConflictEvaluation, ConflictSet, CountedPrecondition, CountedWork,
    CountedWorkSpec, DeterministicRng, Engine, EvaluatedCandidateFacts, EvaluatedState,
    Evaluation as _, EvaluationContext, FeasibilityFirstScore, IterationBudget, NoPolicy,
    NoQuality, Observers, OrderedValues, PhaseExecution, PhaseFailure, PhaseFailureCode,
    PhaseWorkBudget, PhaseWorkBudgetComponents, Problem, ProposalContext, ProposalData,
    ProposalMenu, Propose, RecordingRecorder, RelationEdge, RelationEdges, ReproducibleRng as _,
    RunSequence, StoppingRule, TerminalCause, ValidationUsed, VariableId, ViolationCount,
    advance_or_finish,
};

const fn var(index: u32) -> VariableId {
    VariableId(index)
}

fn pair(left: u32, right: u32) -> Conflict {
    Conflict::new(vec![var(left), var(right)])
}

const fn budget(iterations: u64) -> IterationBudget {
    IterationBudget::iterations(NonZeroU64::new(iterations).expect("test budgets are non-zero"))
}

fn phase_budget(iterations: u64) -> PhaseWorkBudget<CountedWorkSpec> {
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(iterations.saturating_mul(32)),
        realization: CountedWork(iterations),
        repair_construction: CountedWork(iterations),
        backend: CountedWork(iterations),
        materialization: CountedWork(iterations),
        evaluation: CountedWork(iterations.saturating_mul(28)),
        validation: CountedWork(iterations),
    })
}

/// The held-out-safe fixture: one variable per position, a conflict for
/// every adjacent equal pair, scope = the two positions.
struct AdjacentDuplicates {
    values: [u8; 4],
}

impl AdjacentDuplicates {
    const fn new() -> Self {
        Self {
            values: [0, 1, 2, 3],
        }
    }

    fn conflicts_of(state: &[u8]) -> ConflictSet {
        let variable_count = u32::try_from(state.len()).expect("fixture states fit u32");
        let conflicts = state
            .windows(2)
            .enumerate()
            .filter(|(_index, window)| matches!(window, [first, second] if first == second))
            .map(|(index, _window)| {
                let left = u32::try_from(index).expect("fixture indices fit u32");
                pair(left, left + 1)
            })
            .collect();
        ConflictSet::new(variable_count, conflicts)
    }
}

impl Problem for AdjacentDuplicates {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = [u8; 4];
    type StateKey = Vec<u8>;
    type Menu = Vec<Mutation>;
    type ActionEvidence = Mutation;
    type CandidateEvidence = Mutation;
    type RequestAtom = usize;
    type RealizedAtom = usize;
    type DecisionAtom = usize;
    type DecisionValue = u8;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.values
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        state
            .state()
            .iter()
            .enumerate()
            .flat_map(|(index, _)| {
                self.values
                    .into_iter()
                    .map(move |value| Mutation { index, value })
            })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(action.index)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        (
            ConflictEvaluation::new(Self::conflicts_of(state), NoQuality),
            CountedWork(u64::try_from(state.len().saturating_sub(1)).expect("fixture fits u64")),
        )
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let action = facts.attempted().action();
        let candidate = facts.attempted().candidate();
        let mut expected = current.state().clone();
        let Some(slot) = expected.get_mut(action.index) else {
            return Err(CandidateValidationErrorData::Realization(
                PhaseFailure::new(
                    PhaseFailureCode::OutputRejected,
                    u64::try_from(action.index).unwrap_or(u64::MAX),
                ),
            ));
        };
        *slot = action.value;
        if action == candidate && state == &expected {
            Ok(())
        } else {
            Err(CandidateValidationErrorData::Realization(
                PhaseFailure::new(
                    PhaseFailureCode::OutputRejected,
                    u64::try_from(action.index).unwrap_or(u64::MAX),
                ),
            ))
        }
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        let expected = ConflictEvaluation::new(Self::conflicts_of(candidate.state()), NoQuality);
        if candidate.evaluation().score() == expected.score()
            && candidate.evaluation().conflicts() == expected.conflicts()
        {
            PhaseExecution::completed((), CountedWork(1))
        } else {
            PhaseExecution::failed(
                CountedWork(1),
                PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
            )
        }
    }
}

/// Rewrites one random position to a random byte in `0..4`.
struct MutateOne;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Mutation {
    index: usize,
    value: u8,
}

impl Propose<AdjacentDuplicates> for MutateOne {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, AdjacentDuplicates, Self::PolicyView>,
        menu: ProposalMenu<'menu, AdjacentDuplicates>,
    ) -> ProposalData<'menu, AdjacentDuplicates> {
        let (_problem, current, _policy, rng, _transaction) = context.into_parts();
        let Some(index) = rng.choose_index(menu.actions().len()) else {
            return menu.unavailable(CountedPrecondition(0)).finish_empty();
        };
        let action = menu
            .actions()
            .nth(index)
            .expect("the chosen menu index must name an offered action");
        let evidence = *action.evidence();
        let mut next = current.state().clone();
        next[evidence.index] = evidence.value;
        let selected = advance_or_finish!(menu.select(
            action,
            CountedWork(u64::try_from(index.saturating_add(1)).expect("menu fits u64")),
        ));
        let realized_domain = OrderedValues::singleton(evidence.index);
        let requested_to_realized = RelationEdges::try_new(
            vec![RelationEdge::new(evidence.index, evidence.index)],
            selected.requested(),
            &realized_domain,
        )
        .expect("the selected index realizes itself");
        let realized_stage = advance_or_finish!(selected.realize(
            realized_domain,
            requested_to_realized,
            CountedWork(1)
        ));
        let constructed = advance_or_finish!(realized_stage.repair_constructed(CountedWork(1)));
        let attempted = advance_or_finish!(constructed.attempt(evidence, CountedWork(1)));
        let Ok(changed_value) = ChangedValue::try_new(
            evidence.index,
            current.state()[evidence.index],
            evidence.value,
        ) else {
            return attempted
                .failed(
                    CountedWork(1),
                    PhaseFailure::new(
                        PhaseFailureCode::OutputRejected,
                        u64::try_from(evidence.index).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let changed = OrderedValues::singleton(changed_value.clone());
        let changed_to_realized = RelationEdges::try_new(
            vec![RelationEdge::new(changed_value, evidence.index)],
            &changed,
            &OrderedValues::singleton(evidence.index),
        )
        .expect("the changed index is realized");
        advance_or_finish!(attempted.materialize(
            next,
            changed,
            changed_to_realized,
            CountedWork(1)
        ))
        .propose_empty()
    }
}

#[test]
fn violations_are_the_conflict_count_by_construction() {
    // [3, 3, 3, 5]: conflicts {0,1} and {1,2}; the derived score must say
    // exactly two violations — the constructor is the single site where
    // score and conflicts meet, so this pins the derivation, not a law
    // that two independent computations happen to agree.
    let problem = AdjacentDuplicates::new();
    let evaluation = problem
        .evaluate_with_work(&vec![3, 3, 3, 5], EvaluationContext::RunSetup)
        .0;
    assert_eq!(evaluation.conflicts().len(), 2);
    assert_eq!(
        evaluation.score(),
        FeasibilityFirstScore::new(ViolationCount::new(2), NoQuality),
    );

    // The feasible case: no conflicts, zero violations.
    let feasible = problem
        .evaluate_with_work(&vec![1, 2, 1, 2], EvaluationContext::RunSetup)
        .0;
    assert!(feasible.conflicts().is_empty());
    assert_eq!(feasible.score().violations(), ViolationCount::new(0));
}

#[test]
fn incidence_matches_a_recount_over_every_scope() {
    // [3, 3, 3, 5]: variable 1 sits in both conflicts — the fixture is
    // non-vacuous for multiplicity, not just membership.
    let conflicts = AdjacentDuplicates::conflicts_of(&[3, 3, 3, 5]);

    let mut recount = vec![0_u32; 4];
    for conflict in conflicts.conflicts() {
        for variable in conflict.scope() {
            recount[usize::try_from(variable.0).expect("fits")] += 1;
        }
    }
    for (index, expected) in recount.iter().enumerate() {
        let id = var(u32::try_from(index).expect("fits"));
        assert_eq!(conflicts.incidence(id), *expected, "variable {index}");
    }
    assert_eq!(recount, vec![1, 2, 1, 0]);
    // Outside the vocabulary: answerable, and the answer is zero.
    assert_eq!(conflicts.incidence(var(99)), 0);
}

#[test]
fn variables_in_conflict_are_ascending_and_exactly_the_incident_ones() {
    let conflicts = AdjacentDuplicates::conflicts_of(&[7, 7, 1, 2, 2, 9]);
    let listed: Vec<VariableId> = conflicts.variables_in_conflict().collect();
    assert_eq!(listed, vec![var(0), var(1), var(3), var(4)]);

    let empty = ConflictSet::empty(5);
    assert_eq!(empty.variables_in_conflict().count(), 0);
    assert_eq!(empty.variable_count(), 5);
}

#[test]
#[should_panic(expected = "a conflict must name at least one variable")]
fn an_empty_scope_is_unconstructible() {
    drop(Conflict::new(Vec::new()));
}

#[test]
#[should_panic(expected = "a conflict's scope must name distinct variables")]
fn a_duplicated_variable_in_one_scope_is_unconstructible() {
    // A scope is a set; admitting [1, 1] would double-count incidence
    // while the conflict count stayed one — the drift the recount law is
    // structurally blind to, closed at construction instead.
    drop(Conflict::new(vec![var(1), var(1)]));
}

#[test]
#[should_panic(expected = "a conflict must name variables inside the declared count")]
fn an_out_of_vocabulary_variable_is_unconstructible() {
    // Boundary: id == variable_count is the first out-of-vocabulary id.
    drop(ConflictSet::new(2, vec![pair(1, 2)]));
}

#[test]
fn quality_passes_through_beside_the_derived_violations() {
    // A quality-bearing conflict evaluation: violations come from the
    // conflict count, quality from the caller, and the two occupy their
    // own score tiers — equal conflict counts are ordered by quality.
    let one_conflict = ConflictSet::new(3, vec![pair(0, 1)]);
    let better = ConflictEvaluation::new(one_conflict.clone(), 7_u32);
    let worse = ConflictEvaluation::new(one_conflict, 9_u32);
    assert_eq!(
        better.score(),
        FeasibilityFirstScore::new(ViolationCount::new(1), 7_u32),
    );
    assert!(better.score() < worse.score());
}

#[test]
fn scope_order_is_preserved_verbatim() {
    // Scope order is the problem's to choose; the kernel must preserve it.
    let conflict = Conflict::new(vec![var(4), var(1), var(2)]);
    assert_eq!(conflict.scope(), &[var(4), var(1), var(2)]);
}

#[test]
fn the_engine_runs_conflict_evaluated_problems_end_to_end() {
    // The composition claim: conflict-bearing evaluation flows through
    // the unmodified engine — deterministic per seed with a divergence
    // control, and a feasibility target ends the run in success with an
    // empty carried conflict set, read from the evaluated state exactly
    // where a repair would read it.
    let feasibility = FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality);
    let run = |seed: u64| {
        let mut runs = RunSequence::new();
        let report = Engine::builder()
            .started(runs.start_run("conflict-law configuration"))
            .problem(AdjacentDuplicates::new())
            .proposer(MutateOne)
            .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
            .initial(vec![2; 8])
            .budget(budget(4_000))
            .phase_work_budget(phase_budget(4_000))
            .rng(DeterministicRng::new(seed).fork("conflict-laws"))
            .stopping(StoppingRule::none().with_target(feasibility))
            .acceptance(AcceptancePolicy::greedy())
            .build()
            .run_to_terminal();
        (report.recorder().events().to_vec(), report)
    };

    let (events_a, report_a) = run(1);
    let (events_b, report_b) = run(1);
    assert_eq!(events_a, events_b);
    assert_eq!(report_a.best.state(), report_b.best.state());
    assert_eq!(report_a.rng, report_b.rng);

    assert!(
        matches!(report_a.cause, TerminalCause::TargetReached { .. }),
        "an eight-byte state over four values must reach feasibility in 4000 iterations",
    );
    assert!(report_a.best.evaluation().conflicts().is_empty());
    assert_eq!(report_a.best.score(), feasibility);

    // Negative control: a different seed diverges.
    let (events_c, _) = run(2);
    assert_ne!(events_a, events_c);
}

#[test]
fn the_carried_conflicts_match_a_fresh_evaluation_of_the_carried_state() {
    // What a repair will rely on: the conflict set carried on an evaluated
    // state is the state's own — pinned against a fresh recount through
    // the problem, on a state with live conflicts.
    let mut runs = RunSequence::new();
    let report = Engine::builder()
        .started(runs.start_run("conflict-law short configuration"))
        .problem(AdjacentDuplicates::new())
        .proposer(MutateOne)
        .observers(Observers::new(NoPolicy, RecordingRecorder::default()))
        .initial(vec![2; 8])
        .budget(budget(3))
        .phase_work_budget(phase_budget(3))
        .rng(DeterministicRng::new(3).fork("conflict-laws"))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();

    assert_eq!(
        report.cause,
        TerminalCause::BudgetExhausted,
        "the short run must end by budget with conflicts remaining",
    );
    let fresh = AdjacentDuplicates::conflicts_of(report.current.state());
    assert_eq!(report.current.evaluation().conflicts(), &fresh);
    assert!(
        !fresh.is_empty(),
        "non-vacuity: three iterations from an all-equal start must leave conflicts",
    );
    // The best-so-far pairing gets the same independent recount.
    let fresh_best = AdjacentDuplicates::conflicts_of(report.best.state());
    assert_eq!(report.best.evaluation().conflicts(), &fresh_best);
}
