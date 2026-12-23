// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Hill-climbing n-queens: an executable walkthrough and lifecycle-law
//! harness for the local-search kernel.
//!
//! The complete-state formulation of Russell & Norvig, *Artificial
//! Intelligence: A Modern Approach* (4th ed., 2021), §4.1: every state places
//! one queen per column, and the violation count is the number of attacking
//! pairs. The operator moves one random queen to a random different row in
//! its column, which under the kernel's greedy acceptance implements
//! **first-choice (stochastic) hill climbing**. That is a recorded deviation
//! from the book's HILL-CLIMBING (Figure 4.2), which takes the *best*
//! successor and therefore needs neighborhood enumeration; a sampler cannot
//! express it.
//!
//! Expected behavior, not a bug: greedy hill climbing stalls at a local
//! optimum on most seeds (the same source reports ~86% of random 8-queens
//! starts), which is the documented motivation for the larger destroy/repair
//! neighborhoods built on top of this kernel.

use std::num::NonZeroU64;

use constraint_solver_lns::{
    AcceptancePolicy, CandidateFacts, CandidateValidationError, ChangedValue, CountedPrecondition,
    CountedWork, CountedWorkSpec, DeterministicRng, Engine, EvaluatedCandidateFacts,
    EvaluatedState, Evaluation as _, EvaluationContext, EventRecorder, FeasibilityFirstScore,
    IterationBudget, NoPolicy, NoQuality, Observers, OrderedValues, PhaseExecution, PhaseFailure,
    PhaseFailureCode, PhaseWorkBudget, PhaseWorkBudgetComponents, Problem, ProposalContext,
    ProposalData, ProposalMenu, Propose, RecordingRecorder, RelationEdge, RelationEdges,
    ReproducibleRng as _, RunSequence, StoppingRule, TerminalResult, ValidationUsed,
    ViolationCount, advance_or_finish,
};

/// Exact problem-owned reason a submitted successor disagrees with its facts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NQueensValidationError {
    /// The action, evidence, changed column, or submitted board disagreed.
    InvalidCandidate,
}

/// The n-queens problem: place `n` queens, one per column, so that no queen
/// attacks another.
#[derive(Clone, Copy, Debug)]
pub struct NQueens {
    n: u8,
    inventory: NQueensInventory,
}

/// Readable immutable problem declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NQueensInventory {
    /// Board side and queen count.
    pub side: u8,
}

/// One offered queen-move action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueenMoveAction {
    /// Column whose queen may move.
    pub column: usize,
}

/// Readable evidence for one generated successor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueenMoveCandidate {
    /// Changed column.
    pub column: usize,
    /// Row in the current state.
    pub from: u8,
    /// Row in the submitted state.
    pub to: u8,
}

impl NQueens {
    /// An `n`-queens instance. `n` is the board side; boards with `n < 4`
    /// exist but only `n = 1` and `n >= 4` have solutions.
    #[must_use]
    pub const fn new(n: u8) -> Self {
        Self {
            n,
            inventory: NQueensInventory { side: n },
        }
    }

    /// Returns the board side.
    #[must_use]
    pub const fn n(self) -> u8 {
        self.n
    }

    /// Evaluates a complete board with the independent attacking-pairs oracle.
    #[must_use]
    pub fn evaluate(&self, state: &[u8]) -> FeasibilityFirstScore<NoQuality> {
        FeasibilityFirstScore::new(ViolationCount::new(attacking_pairs(state)), NoQuality)
    }
}

/// Counts attacking pairs: same row, or same diagonal (an attack counts even
/// with an intervening queen, matching the book's formulation).
#[must_use]
pub fn attacking_pairs(board: &[u8]) -> u32 {
    let mut pairs = 0_u32;
    for (left, &left_row) in board.iter().enumerate() {
        for (right, &right_row) in board.iter().enumerate().skip(left.saturating_add(1)) {
            let same_row = left_row == right_row;
            let column_gap = right.saturating_sub(left);
            let row_gap = usize::from(left_row.abs_diff(right_row));
            let same_diagonal = row_gap == column_gap;
            if same_row || same_diagonal {
                pairs = pairs.saturating_add(1);
            }
        }
    }
    pairs
}

impl Problem for NQueens {
    /// `state[column] = row` of the queen in that column.
    ///
    /// Contract: exactly `n` entries, each `< n`. Boards from
    /// [`random_board`] and [`climb`] always satisfy it; nothing validates a
    /// caller-built board — `evaluate` scores any slice, and
    /// [`MoveOneQueen`] panics on a board shorter than `n`. The declared
    /// declared-problem layer is where invalid states become unrepresentable.
    type State = Vec<u8>;
    /// No soft objective: the score is feasibility alone.
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = NQueensInventory;
    type StateKey = Vec<u8>;
    type Menu = Vec<QueenMoveAction>;
    type ActionEvidence = QueenMoveAction;
    type CandidateEvidence = QueenMoveCandidate;
    type RequestAtom = usize;
    type RealizedAtom = usize;
    type DecisionAtom = usize;
    type DecisionValue = u8;
    type RealizationValidationError = NQueensValidationError;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.inventory
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(action.column)
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        let side = usize::from(self.n);
        let pairs = (1..side).sum::<usize>();
        (
            self.evaluate(state),
            CountedWork(u64::try_from(pairs).unwrap_or(u64::MAX)),
        )
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        if state.state().len() != usize::from(self.n) || self.n < 2 {
            return Vec::new();
        }
        (0..usize::from(self.n))
            .map(|column| QueenMoveAction { column })
            .collect()
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let action = facts.attempted().action();
        let candidate = facts.attempted().candidate();
        let valid_column = action.column < current.state().len()
            && candidate.column == action.column
            && current.state()[action.column] == candidate.from;
        let row_is_on_board = candidate.to < self.n;
        let row_changed = candidate.to != candidate.from;
        let changed_once = state.len() == current.state().len()
            && state.iter().enumerate().all(|(column, row)| {
                if column == action.column {
                    *row == candidate.to
                } else {
                    *row == current.state()[column]
                }
            });
        if valid_column && row_is_on_board && row_changed && changed_once {
            Ok(())
        } else {
            Err(CandidateValidationError::<Self>::Realization(
                NQueensValidationError::InvalidCandidate,
            ))
        }
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        let valid = candidate.state().len() == usize::from(self.n)
            && candidate.state().iter().all(|row| *row < self.n)
            && candidate.evaluation().score() == self.evaluate(candidate.state()).score();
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

/// Moves one random queen to a random *different* row in its column.
///
/// Requires a board satisfying the state contract on
/// [`Problem::State`](NQueens); indexing panics on a board shorter than the
/// problem's `n`. Every column has the same number of alternative rows, so
/// when the drawn column has no other row (a 1x1 board) no column has one:
/// the operator is genuinely exhausted, never merely passing.
#[derive(Clone, Copy, Debug, Default)]
pub struct MoveOneQueen;

impl MoveOneQueen {
    /// Generates one complete move and readable evidence without lifecycle bookkeeping.
    #[must_use]
    pub fn generate(
        problem: &NQueens,
        current: &EvaluatedState<NQueens>,
        rng: &mut DeterministicRng,
    ) -> Option<(Vec<u8>, QueenMoveCandidate)> {
        let side = usize::from(problem.n());
        let column = rng.choose_index(side)?;
        let other_rows = side.checked_sub(1).filter(|rows| *rows > 0)?;
        let drawn = rng.choose_index(other_rows)?;
        let current_row = usize::from(current.state()[column]);
        let row = if drawn >= current_row {
            drawn.saturating_add(1)
        } else {
            drawn
        };
        let new_row = u8::try_from(row).ok()?;
        let from = current.state()[column];
        let mut next = current.state().clone();
        next[column] = new_row;
        Some((
            next,
            QueenMoveCandidate {
                column,
                from,
                to: new_row,
            },
        ))
    }
}

impl Propose<NQueens> for MoveOneQueen {
    type PolicyView = ();

    fn propose<'menu>(
        &mut self,
        context: ProposalContext<'_, NQueens, Self::PolicyView>,
        menu: ProposalMenu<'menu, NQueens>,
    ) -> ProposalData<'menu, NQueens> {
        let (problem, current, _policy, rng, _transaction) = context.into_parts();
        // Draw from the n-1 rows other than the current one, so every
        // proposal is a real move. Zero-size boards and 1x1 boards have no
        // move from any draw: exhausted, not passing.
        let Some((next, evidence)) = Self::generate(problem, current, rng) else {
            return menu.unavailable(CountedPrecondition(0)).finish_empty();
        };
        let Some(action) = menu
            .actions()
            .find(|action| action.evidence().column == evidence.column)
        else {
            return menu
                .failed(
                    CountedWork(1),
                    PhaseFailure::new(
                        PhaseFailureCode::ProducerRejected,
                        u64::try_from(evidence.column).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let selected = advance_or_finish!(menu.select(action, CountedWork(1)));
        let realized_values = OrderedValues::singleton(evidence.column);
        let requested_relation_result = RelationEdges::try_new(
            vec![RelationEdge::new(evidence.column, evidence.column)],
            selected.requested(),
            &realized_values,
        );
        let Ok(requested_to_realized) = requested_relation_result else {
            return selected
                .failed(
                    CountedWork(1),
                    PhaseFailure::new(
                        PhaseFailureCode::ProducerRejected,
                        u64::try_from(evidence.column).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let realized_stage = advance_or_finish!(selected.realize(
            realized_values,
            requested_to_realized,
            CountedWork(1)
        ));
        let constructed = advance_or_finish!(realized_stage.repair_constructed(CountedWork(1)));
        let attempted = advance_or_finish!(constructed.attempt(evidence, CountedWork(2)));
        let Ok(changed_value) = ChangedValue::try_new(evidence.column, evidence.from, evidence.to)
        else {
            return attempted
                .failed(
                    CountedWork(1),
                    PhaseFailure::new(
                        PhaseFailureCode::OutputRejected,
                        u64::try_from(evidence.column).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        let changed = OrderedValues::singleton(changed_value.clone());
        let changed_relation_result = RelationEdges::try_new(
            vec![RelationEdge::new(changed_value, evidence.column)],
            &changed,
            &OrderedValues::singleton(evidence.column),
        );
        let Ok(changed_to_realized) = changed_relation_result else {
            return attempted
                .failed(
                    CountedWork(1),
                    PhaseFailure::new(
                        PhaseFailureCode::OutputRejected,
                        u64::try_from(evidence.column).unwrap_or(u64::MAX),
                    ),
                )
                .finish_empty();
        };
        advance_or_finish!(attempted.materialize(
            next,
            changed,
            changed_to_realized,
            CountedWork(1)
        ))
        .propose_empty()
    }
}

/// Renders a board as one line of row indices, e.g. `[1, 3, 0, 2]`.
#[must_use]
pub fn board_display(board: &[u8]) -> String {
    let rows: Vec<String> = board.iter().map(u8::to_string).collect();
    format!("[{}]", rows.join(", "))
}

/// A uniformly random starting board drawn from the run's RNG.
#[must_use]
pub fn random_board(n: u8, rng: &mut DeterministicRng) -> Vec<u8> {
    let side = usize::from(n);
    let mut board = Vec::with_capacity(side);
    for _column in 0..side {
        let row = rng.choose_index(side).unwrap_or(0);
        board.push(u8::try_from(row).unwrap_or(0));
    }
    board
}

/// Runs first-choice hill climbing and returns the typed report.
///
/// The caller owns the random stream: build one with
/// `DeterministicRng::new(seed)` for a standalone run, or pass a fork
/// of a larger program's root stream to compose this search into it. Forking
/// never consumes parent state — hence `&` rather than `&mut` — so passing a
/// stream here leaves the caller's own draws untouched. Two child streams
/// are derived inside: one for the initial board, one for the search, so the
/// starting board and the trajectory are independently reproducible.
///
/// The flip side of that determinism: two calls with the same parent stream
/// replay the identical run — forking never consumes parent state, so
/// "calling again for another attempt" repeats the first attempt. Fork a
/// distinct child per attempt (`rng.fork("restart-3")`) or build a fresh
/// root per seed, as the seed-scanning runner does.
#[must_use]
pub fn climb<Recorder>(
    n: u8,
    rng: &DeterministicRng,
    budget_iterations: NonZeroU64,
    recorder: Recorder,
) -> TerminalResult<ClimbConfiguration, NQueens, NoPolicy, Recorder>
where
    Recorder: EventRecorder<ClimbConfiguration, NQueens>,
{
    let mut init_rng = rng.fork("initial-board");
    let search_rng = rng.fork("search");
    let problem = NQueens::new(n);
    let initial = random_board(n, &mut init_rng);
    let configuration = ClimbConfiguration {
        board_side: n,
        budget_iterations: budget_iterations.get(),
    };
    let started = RunSequence::new().start_run(configuration);
    Engine::builder()
        .started(started)
        .problem(problem)
        .proposer(MoveOneQueen)
        .observers(Observers::new(NoPolicy, recorder))
        .initial(initial)
        .budget(IterationBudget::iterations(budget_iterations))
        .phase_work_budget(PhaseWorkBudget::<CountedWorkSpec>::from_components(
            PhaseWorkBudgetComponents {
                selection: CountedWork(budget_iterations.get().saturating_mul(2)),
                realization: CountedWork(budget_iterations.get()),
                repair_construction: CountedWork(budget_iterations.get()),
                backend: CountedWork(budget_iterations.get().saturating_mul(2)),
                materialization: CountedWork(budget_iterations.get()),
                evaluation: CountedWork(
                    budget_iterations.get().saturating_mul(u64::from(n).pow(2)),
                ),
                validation: CountedWork(budget_iterations.get()),
            },
        ))
        .rng(search_rng)
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

/// Readable caller-owned configuration recorded at run start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClimbConfiguration {
    /// Board side.
    pub board_side: u8,
    /// Whole charged-iteration budget.
    pub budget_iterations: u64,
}

/// Complete recorder type used by examples that inspect the event stream.
pub type ClimbRecorder = RecordingRecorder<ClimbConfiguration, NQueens>;
