// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical coupled-action witness for generic LNS.
//!
//! The four-queens board `[0, 1, 2, 3]` is deliberately a local optimum for
//! the *permutation-preserving* one-column neighborhood: changing one column
//! while retaining the permutation invariant is impossible unless its value
//! stays unchanged.  A two-column action can exchange the rows and reaches
//! `[1, 0, 2, 3]`, a domain-valid improvement reducing the diagonal attack
//! count from six to two. The target still has two attacks; this is not a
//! proof of full n-queens feasibility.
//!
//! This is a domain-legality witness for a coupled action and one complete LNS
//! transaction. It does not claim that unconstrained single-variable moves are
//! non-improving, nor that LNS has found a global optimum.

#![allow(
    clippy::expect_used,
    reason = "the fixture is intentionally small and fails loudly when malformed"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_nqueens_permutation::{
    PermutationConfiguration, PermutationNQueens, RepermuteColumns, diagonal_pairs,
};
use constraint_solver_lns::work::{ExecutionDisposition, PhaseWorkOutcome};
use constraint_solver_lns::{
    AcceptanceOutcome, AcceptancePolicy, CandidateValidationErrorData, ContractViolation,
    CountedWork, DeclaredAction, DestroySchedule, DestroySize, DeterministicRng, Engine,
    EvaluatedState, LegalVariables, LifecycleEvent, LnsProposer, Observers, OrderedValues,
    RecordingRecorder, RelationEdge, RelationEdges, ReproducibleRng as _, RunSequence, SelectFreed,
    StoppingRule, TerminalCause, TransactionOutcome, VariableId,
};

#[path = "coupled_action_contract/support.rs"]
pub mod support;

use support::{CandidateMutation, TamperedRepair};

const fn budget(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).expect("fixture budgets are nonzero")
}

const fn make_destroy(value: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(value).expect("fixture destroy sizes are nonzero"))
}

/// A deterministic two-column selector used only to make the witness's
/// requested and realized domains readable. The production repair remains
/// [`RepermuteColumns`].
#[derive(Clone, Copy, Debug, Default)]
struct SelectTwoColumns;

impl SelectFreed<PermutationNQueens> for SelectTwoColumns {
    type Workspace = ();

    fn select(
        &self,
        _problem: &PermutationNQueens,
        _current: &EvaluatedState<PermutationNQueens>,
        _legal: LegalVariables<'_>,
        destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        assert_eq!(
            destroy,
            make_destroy(2),
            "the coupled fixture must select exactly two columns"
        );
        selected.extend([VariableId(0), VariableId(1)]);
    }
}

/// A one-column selector is the negative control for the coupled action.
#[derive(Clone, Copy, Debug, Default)]
struct SelectOneColumn;

impl SelectFreed<PermutationNQueens> for SelectOneColumn {
    type Workspace = ();

    fn select(
        &self,
        _problem: &PermutationNQueens,
        _current: &EvaluatedState<PermutationNQueens>,
        _legal: LegalVariables<'_>,
        destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        assert_eq!(
            destroy,
            make_destroy(1),
            "the ablation fixture must select exactly one column"
        );
        selected.push(VariableId(0));
    }
}

type Recorder = RecordingRecorder<PermutationConfiguration, PermutationNQueens>;

fn run_witness<S>(
    selector: S,
    destroy_size: DestroySize,
    seed: u64,
) -> constraint_solver_lns::TerminalResult<
    PermutationConfiguration,
    PermutationNQueens,
    DestroySchedule,
    Recorder,
>
where
    S: SelectFreed<PermutationNQueens>,
{
    let repair = RepermuteColumns::new(selector);
    run_repair(repair, destroy_size, seed)
}

fn run_repair<R>(
    repair: R,
    destroy_size: DestroySize,
    seed: u64,
) -> constraint_solver_lns::TerminalResult<
    PermutationConfiguration,
    PermutationNQueens,
    DestroySchedule,
    Recorder,
>
where
    R: constraint_solver_lns::Repair<PermutationNQueens>,
{
    let workspace = repair.new_workspace();
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run(PermutationConfiguration {
            board_side: 4,
            destroy: destroy_size.get(),
            budget_iterations: 1,
        }))
        .problem(PermutationNQueens::new(4))
        .proposer(LnsProposer::new(repair, workspace))
        .observers(Observers::new(
            DestroySchedule::fixed(destroy_size),
            Recorder::default(),
        ))
        .initial(vec![0, 1, 2, 3])
        .budget(constraint_solver_lns::IterationBudget::iterations(budget(
            1,
        )))
        .phase_work_budget(
            constraint_solver_example_lns_nqueens_permutation::permutation_phase_work_budget(
                4,
                destroy_size,
                budget(1),
            ),
        )
        .rng(DeterministicRng::new(seed).fork("coupled-witness"))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

#[test]
#[expect(
    clippy::cognitive_complexity,
    reason = "the single contract test names every retained relation and phase receipt"
)]
fn two_column_exchange_is_one_real_improving_transaction() {
    let report = run_witness(SelectTwoColumns, make_destroy(2), 1);
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 1);
    assert_eq!(report.setup_work, CountedWork(6));

    let events = report.recorder().events();
    assert_eq!(events.len(), 3, "start, one transaction, and terminal");
    let transaction = events
        .iter()
        .find_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .expect("the one charged transaction is retained");

    assert!(
        matches!(transaction.outcome, TransactionOutcome::Decided(_)),
        "the coupled exchange must produce a decided candidate"
    );
    let TransactionOutcome::Decided(decided) = &transaction.outcome else {
        return;
    };
    assert_eq!(decided.acceptance, AcceptanceOutcome::NewBest);
    assert_eq!(transaction.started_from.key, vec![0, 1, 2, 3]);
    assert_eq!(decided.candidate_state.key, vec![1, 0, 2, 3]);
    assert_eq!(decided.candidate_score.violations().get(), 2);
    assert_eq!(diagonal_pairs(&decided.candidate_state.key), 2);

    let attempted = decided.attempted();
    assert_eq!(attempted.action().destroy, make_destroy(2));
    assert_eq!(
        attempted.candidate().assignments,
        vec![(VariableId(0), 1), (VariableId(1), 0)]
    );
    let relations = decided.candidate_facts.relations();
    assert_eq!(
        relations.requested().as_slice(),
        std::slice::from_ref(attempted.action())
    );
    assert_eq!(
        relations.realized().as_slice(),
        &[VariableId(0), VariableId(1)]
    );
    assert_eq!(
        relations
            .requested_to_realized()
            .iter()
            .map(|edge| (*edge.left(), *edge.right()))
            .collect::<Vec<_>>(),
        vec![
            (*attempted.action(), VariableId(0)),
            (*attempted.action(), VariableId(1)),
        ]
    );
    assert_eq!(
        relations
            .changed()
            .iter()
            .map(|change| (*change.decision(), *change.before(), *change.after()))
            .collect::<Vec<_>>(),
        vec![(VariableId(0), 0, 1), (VariableId(1), 1, 0),]
    );
    assert_eq!(
        relations
            .changed_to_realized()
            .iter()
            .map(|edge| (*edge.left().decision(), *edge.right()))
            .collect::<Vec<_>>(),
        vec![
            (VariableId(0), VariableId(0)),
            (VariableId(1), VariableId(1))
        ]
    );

    // The engine performs exactly one authoritative candidate evaluation.
    // Final validation independently recomputes the score, so its own work is
    // charged in the validation phase rather than being counted as another
    // evaluation. Setup evaluation is retained separately above.
    let phase_work = transaction
        .phase_work
        .as_ref()
        .expect("a decided candidate has a complete phase receipt");
    assert!(
        matches!(
            phase_work.evaluation().outcome(),
            PhaseWorkOutcome::Executed {
                used: CountedWork(6),
                disposition: ExecutionDisposition::Completed,
            }
        ),
        "the one candidate evaluation consumes the full objective work once"
    );
    assert!(
        matches!(
            phase_work.validation().outcome(),
            PhaseWorkOutcome::Executed {
                used: CountedWork(1),
                disposition: ExecutionDisposition::Completed,
            }
        ),
        "final validation is independently executed and charged"
    );
    assert_eq!(report.phase_work_remaining.evaluation(), &CountedWork(0));
    assert_eq!(report.phase_work_remaining.validation(), &CountedWork(0));
}

#[test]
fn one_column_ablation_cannot_reach_the_coupled_improvement() {
    // Exhaustive legality scan is non-vacuous: twelve non-identity row edits
    // are considered, and no one-column edit remains a permutation.
    let start = [0_u8, 1, 2, 3];
    let mut tested = 0_usize;
    let mut legal_nonidentity = 0_usize;
    for column in 0..4 {
        for row in 0..4 {
            if row == usize::from(start[column]) {
                continue;
            }
            tested += 1;
            let mut candidate = start;
            candidate[column] = u8::try_from(row).expect("row is inside the board");
            let mut sorted = candidate;
            sorted.sort_unstable();
            if sorted == [0, 1, 2, 3] {
                legal_nonidentity += 1;
            }
        }
    }
    assert_eq!(tested, 12);
    assert_eq!(legal_nonidentity, 0);

    let report = run_witness(SelectOneColumn, make_destroy(1), 0);
    assert_eq!(report.best.state(), &start);
    assert_eq!(report.best.score().violations().get(), 6);
    assert_eq!(report.iterations, 1);
}

fn assert_tampered_candidate_is_rejected(
    mutation: CandidateMutation,
    expected: constraint_solver_example_lns_nqueens_permutation::PermutationValidationError,
) {
    let report = run_repair(TamperedRepair::new(mutation), make_destroy(2), 1);
    assert!(
        matches!(
            report.cause,
            TerminalCause::ContractViolation(ContractViolation::InvalidCandidateSubmission(_))
        ),
        "tampered candidate must stop with a typed contract violation"
    );
    let TerminalCause::ContractViolation(ContractViolation::InvalidCandidateSubmission(invalid)) =
        report.cause
    else {
        return;
    };
    assert_eq!(
        invalid.error,
        CandidateValidationErrorData::Realization(expected),
        "candidate tampering must retain its precise typed realization diagnosis",
    );
}

#[test]
fn malformed_changed_relation_is_a_typed_rejection() {
    assert_tampered_candidate_is_rejected(
        CandidateMutation::MalformedRelation,
        constraint_solver_example_lns_nqueens_permutation::PermutationValidationError::
            ChangedRelation,
    );
}

#[test]
fn incomplete_requested_relation_is_a_typed_engine_rejection() {
    assert_tampered_candidate_is_rejected(
        CandidateMutation::RequestedRelation,
        constraint_solver_example_lns_nqueens_permutation::PermutationValidationError::
            RequestedRelation,
    );
}

#[test]
fn one_coordinate_change_omission_is_a_typed_rejection() {
    assert_tampered_candidate_is_rejected(
        CandidateMutation::OneChangedValue,
        constraint_solver_example_lns_nqueens_permutation::PermutationValidationError::ChangedValues,
    );
}

#[test]
fn full_candidate_value_omission_is_a_typed_rejection() {
    assert_tampered_candidate_is_rejected(
        CandidateMutation::FullValueOmission,
        constraint_solver_example_lns_nqueens_permutation::PermutationValidationError::RealizedScope,
    );
}

#[test]
fn malformed_requested_relation_endpoint_is_rejected_by_constructor() {
    let requested = OrderedValues::singleton(DeclaredAction {
        destroy: make_destroy(2),
    });
    let realized = OrderedValues::try_new(vec![VariableId(0), VariableId(1)])
        .expect("canonical realized scope is unique");
    let outside = DeclaredAction {
        destroy: make_destroy(1),
    };
    let error = RelationEdges::try_new(
        vec![RelationEdge::new(outside, VariableId(0))],
        &requested,
        &realized,
    )
    .expect_err("a relation edge outside the requested domain is malformed");
    assert!(matches!(
        error,
        constraint_solver_lns::RelationEdgesError::LeftOutsideDomain {
            edge_position: 0,
            endpoint,
        } if endpoint.destroy == make_destroy(1)
    ));
}
