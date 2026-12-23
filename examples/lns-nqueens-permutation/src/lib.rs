// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Large neighborhood search on permutation-encoded n-queens: an executable
//! walkthrough of the destroy/repair layer.
//!
//! The encoding does half the work before search starts: `state[column] =
//! row` and the rows form a permutation of `0..n`, so two queens can never
//! share a row — row conflicts are unrepresentable by construction and only
//! diagonal attacks remain to be searched away. The repair keeps that
//! invariant closed: it frees the scheduled number of columns and reassigns
//! them a fresh random arrangement of exactly the freed rows, so every
//! candidate is a permutation again.
//!
//! This is also the payoff the single-queen walkthrough
//! (`constraint-solver-example-lns-nqueens-hill-climbing`) promises: first-choice hill
//! climbing routinely fails to solve within its budget — the textbook
//! explanation is local optima where no single queen move improves the
//! board. One repair move here rearranges several queens at once, crossing
//! valleys that single-queen moves cannot. The seed-scan runner in this
//! crate demonstrates it side by side.

use std::num::NonZeroU64;

use constraint_solver_lns::{
    AcceptancePolicy, CandidateFacts, CandidateValidationError, CandidateValidationErrorData,
    CountedWork, CountedWorkSpec, DeclaredAction, DestroyActionProblem, DestroySchedule,
    DestroySize, DeterministicRng, Engine, EvaluatedCandidateFacts, EvaluatedState,
    Evaluation as _, EvaluationContext, EventRecorder, FeasibilityFirstScore, IterationBudget,
    LnsProposer, NoQuality, Observers, OrderedValues, PhaseExecution, PhaseFailure,
    PhaseFailureCode, PhaseWorkBudget, PhaseWorkBudgetComponents, Problem, RandomK, Repair as _,
    ReproducibleRng as _, RunSequence, ShuffleRngExt as _, StoppingRule, TerminalResult,
    ValidationUsed, VariableId, ViolationCount,
};

mod repair;

pub use repair::{RepermuteColumns, RepermuteWorkspace};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Structural mismatch found before authoritative candidate evaluation.
pub enum PermutationValidationError {
    /// Requested scope did not equal the selected destroy action.
    RequestedScope,
    /// Realized columns did not equal candidate assignment order.
    RealizedScope,
    /// Selected-action edges did not cover every realized column.
    RequestedRelation,
    /// Changed values did not equal actual row differences.
    ChangedValues,
    /// Changed-value edges did not map each change to its column.
    ChangedRelation,
    /// Candidate evidence or the reconstructed permutation was invalid.
    InvalidCandidate,
}

/// The n-queens problem over permutation boards: place `n` queens, one per
/// column and one per row, so that no two share a diagonal.
#[derive(Clone, Copy, Debug)]
pub struct PermutationNQueens {
    n: u8,
    inventory: PermutationInventory,
}

/// Readable immutable problem declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PermutationInventory {
    /// Board side.
    pub side: u8,
}

/// Readable repaired-column assignments.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepermuteCandidate {
    /// Repaired columns and their submitted rows.
    pub assignments: Vec<(VariableId, u8)>,
}

impl PermutationNQueens {
    /// An `n`-queens instance. `n` is the board side; boards with `n < 4`
    /// exist but only `n = 1` and `n >= 4` have solutions.
    #[must_use]
    pub const fn new(n: u8) -> Self {
        Self {
            n,
            inventory: PermutationInventory { side: n },
        }
    }

    /// Returns the board side.
    #[must_use]
    pub const fn n(self) -> u8 {
        self.n
    }

    fn evaluate_board(state: &[u8]) -> FeasibilityFirstScore<NoQuality> {
        FeasibilityFirstScore::new(ViolationCount::new(diagonal_pairs(state)), NoQuality)
    }

    fn reconstruct_candidate(
        self,
        current: &EvaluatedState<Self>,
        candidate: &RepermuteCandidate,
    ) -> Option<Vec<u8>> {
        let mut reconstructed = current.state().clone();
        for (position, (variable, row)) in candidate.assignments.iter().enumerate() {
            if *row >= self.n
                || candidate.assignments[..position]
                    .iter()
                    .any(|(prior, _)| prior == variable)
            {
                return None;
            }
            let slot = variable.slot_within(reconstructed.len())?;
            reconstructed[slot] = *row;
        }
        Some(reconstructed)
    }
}

/// Counts diagonally attacking pairs (an attack counts even with an
/// intervening queen).
///
/// On a permutation board this equals the full attacking-pair count, because
/// the row contribution is structurally zero; on a non-permutation board the
/// two oracles diverge, which is exactly the encoding claim.
#[must_use]
pub fn diagonal_pairs(board: &[u8]) -> u32 {
    let mut pairs = 0_u32;
    for (left, &left_row) in board.iter().enumerate() {
        for (right, &right_row) in board.iter().enumerate().skip(left.saturating_add(1)) {
            let column_gap = right.saturating_sub(left);
            let row_gap = usize::from(left_row.abs_diff(right_row));
            if row_gap == column_gap {
                pairs = pairs.saturating_add(1);
            }
        }
    }
    pairs
}

impl Problem for PermutationNQueens {
    /// `state[column] = row` of the queen in that column.
    ///
    /// Contract: a permutation of `0..n` — exactly `n` entries, each `< n`,
    /// all distinct. Boards from [`random_permutation`] satisfy it and
    /// [`RepermuteColumns`] preserves it; nothing validates a caller-built
    /// board. The declared layer above this one is where invalid states
    /// become unrepresentable.
    type State = Vec<u8>;
    /// No soft objective: the score is feasibility alone.
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = PermutationInventory;
    type StateKey = Vec<u8>;
    type Menu = Vec<DeclaredAction>;
    type ActionEvidence = DeclaredAction;
    type CandidateEvidence = RepermuteCandidate;
    type RequestAtom = DeclaredAction;
    type RealizedAtom = VariableId;
    type DecisionAtom = VariableId;
    type DecisionValue = u8;
    type RealizationValidationError = PermutationValidationError;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &EvaluatedState<Self>) -> Self::Menu {
        (1..=usize::from(self.n))
            .filter_map(std::num::NonZeroUsize::new)
            .map(|amount| DeclaredAction {
                destroy: DestroySize::new(amount),
            })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(*action)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        let side = u64::from(self.n);
        let pairs = (1..side).sum::<u64>();
        (Self::evaluate_board(state), CountedWork(pairs))
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let action = facts.attempted().action();
        let candidate = facts.attempted().candidate();
        let relations = facts.relations();
        if relations.requested().as_slice() != [*action] {
            return Err(CandidateValidationErrorData::Realization(
                PermutationValidationError::RequestedScope,
            ));
        }
        if candidate.assignments.is_empty() || candidate.assignments.len() > action.destroy.get() {
            return Err(CandidateValidationErrorData::Realization(
                PermutationValidationError::InvalidCandidate,
            ));
        }
        let Some(reconstructed) = self.reconstruct_candidate(current, candidate) else {
            return Err(CandidateValidationErrorData::Realization(
                PermutationValidationError::InvalidCandidate,
            ));
        };
        let expected_realized: Vec<_> = candidate
            .assignments
            .iter()
            .map(|(variable, _)| *variable)
            .collect();
        if relations.realized().as_slice() != expected_realized {
            return Err(CandidateValidationErrorData::Realization(
                PermutationValidationError::RealizedScope,
            ));
        }
        let expected_requested_edges: Vec<_> = expected_realized
            .iter()
            .map(|variable| (*action, *variable))
            .collect();
        let actual_requested_edges: Vec<_> = relations
            .requested_to_realized()
            .iter()
            .map(|edge| (*edge.left(), *edge.right()))
            .collect();
        if actual_requested_edges != expected_requested_edges {
            return Err(CandidateValidationErrorData::Realization(
                PermutationValidationError::RequestedRelation,
            ));
        }
        let expected_changed: Vec<_> = candidate
            .assignments
            .iter()
            .filter_map(|(variable, after)| {
                let slot = variable.slot_within(current.state().len())?;
                let before = current.state()[slot];
                (before != *after).then_some((*variable, before, *after))
            })
            .collect();
        let actual_changed: Vec<_> = relations
            .changed()
            .iter()
            .map(|change| (*change.decision(), *change.before(), *change.after()))
            .collect();
        if actual_changed != expected_changed {
            return Err(CandidateValidationErrorData::Realization(
                PermutationValidationError::ChangedValues,
            ));
        }
        let expected_changed_edges: Vec<_> = relations
            .changed()
            .iter()
            .cloned()
            .map(|change| {
                let variable = *change.decision();
                (change, variable)
            })
            .collect();
        let actual_changed_edges: Vec<_> = relations
            .changed_to_realized()
            .iter()
            .map(|edge| (edge.left().clone(), *edge.right()))
            .collect();
        if actual_changed_edges != expected_changed_edges {
            return Err(CandidateValidationErrorData::Realization(
                PermutationValidationError::ChangedRelation,
            ));
        }
        let mut ordered_rows = state.clone();
        ordered_rows.sort_unstable();
        let permutation = ordered_rows == (0..self.n).collect::<Vec<_>>();
        if reconstructed == *state && permutation {
            Ok(())
        } else {
            Err(CandidateValidationErrorData::Realization(
                PermutationValidationError::InvalidCandidate,
            ))
        }
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        let mut rows = candidate.state().clone();
        rows.sort_unstable();
        let expected: Vec<u8> = (0..self.n).collect();
        let valid = rows == expected
            && candidate.evaluation().score() == Self::evaluate_board(candidate.state()).score();
        if valid {
            PhaseExecution::completed((), CountedWork(1))
        } else {
            PhaseExecution::failed(
                CountedWork(1),
                PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
            )
        }
    }
}

impl DestroyActionProblem for PermutationNQueens {
    fn destroy_size(&self, action: &Self::ActionEvidence) -> DestroySize {
        action.destroy
    }
}

/// A uniformly random permutation board drawn from the run's RNG.
#[must_use]
pub fn random_permutation(n: u8, rng: &mut DeterministicRng) -> Vec<u8> {
    let mut board: Vec<u8> = (0..n).collect();
    board.shuffle_with_rng(rng);
    board
}

/// Run-level deterministic allowances for the permutation producer.
#[must_use]
pub fn permutation_phase_work_budget(
    n: u8,
    destroy: DestroySize,
    iterations: NonZeroU64,
) -> PhaseWorkBudget<CountedWorkSpec> {
    let transactions = iterations.get();
    let side = u64::from(n);
    let repaired = u64::try_from(destroy.get()).unwrap_or(u64::MAX).min(side);
    let pair_checks = (1..side).sum::<u64>();
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(transactions.saturating_mul(side.max(1))),
        realization: CountedWork(transactions.saturating_mul(repaired)),
        repair_construction: CountedWork(transactions.saturating_mul(repaired)),
        backend: CountedWork(transactions.saturating_mul(repaired)),
        materialization: CountedWork(transactions.saturating_mul(repaired)),
        evaluation: CountedWork(transactions.saturating_mul(pair_checks.max(1))),
        validation: CountedWork(transactions),
    })
}

/// Runs LNS with a fixed degree of destruction and returns the typed report.
///
/// The caller owns the random stream: build one with
/// `DeterministicRng::new(seed)` for a standalone run, or pass a fork
/// of a larger program's root stream to compose this search into it. Forking
/// never consumes parent state — hence `&` rather than `&mut` — and two
/// calls with the same parent stream replay the identical run, so fork a
/// distinct child per attempt. Two child streams are derived inside: one for
/// the initial board, one for the search, so the starting board and the
/// trajectory are independently reproducible.
#[must_use]
pub fn solve<Recorder>(
    n: u8,
    destroy: DestroySize,
    rng: &DeterministicRng,
    budget_iterations: NonZeroU64,
    recorder: Recorder,
) -> TerminalResult<PermutationConfiguration, PermutationNQueens, DestroySchedule, Recorder>
where
    Recorder: EventRecorder<PermutationConfiguration, PermutationNQueens>,
{
    let mut init_rng = rng.fork("initial-board");
    let search_rng = rng.fork("search");
    let problem = PermutationNQueens::new(n);
    let initial = random_permutation(n, &mut init_rng);
    let repair = RepermuteColumns::new(RandomK);
    let workspace = repair.new_workspace();
    let schedule = DestroySchedule::fixed(destroy);
    let configuration = PermutationConfiguration {
        board_side: n,
        destroy: destroy.get(),
        budget_iterations: budget_iterations.get(),
    };
    Engine::builder()
        .started(RunSequence::new().start_run(configuration))
        .problem(problem)
        .proposer(LnsProposer::new(repair, workspace))
        .observers(Observers::new(schedule, recorder))
        .initial(initial)
        .budget(IterationBudget::iterations(budget_iterations))
        .phase_work_budget(permutation_phase_work_budget(n, destroy, budget_iterations))
        .rng(search_rng)
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

/// Readable caller-owned run configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PermutationConfiguration {
    /// Board side.
    pub board_side: u8,
    /// Columns repaired per candidate.
    pub destroy: usize,
    /// Whole charged-iteration budget.
    pub budget_iterations: u64,
}
