// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Laws for fallible, accounted exact-k variable scoring.

#![allow(
    clippy::expect_used,
    clippy::missing_assert_message,
    clippy::panic,
    reason = "law fixtures fail loudly"
)]

use std::cell::Cell;
use std::num::NonZeroUsize;

use constraint_solver_lns::{
    DestroySize, EvaluatedState, Problem, ReadyScorer, RunSetupEvaluation, ScoreFreed,
    ScoredSelectionFailure, ScoredSelectionOutcome, ScoredSelectionWorkspace, ScorerInvocation,
    ScorerPreflight, ScorerRuntimeIncompatibility, ScoringContext, VariableId, VariableScoreRow,
    with_scored_variables,
};
use proptest::prelude::*;

#[path = "support/variable_selection_domain.rs"]
mod domain_support;
mod support;

use domain_support::{CountingProblem, CountingState};

#[path = "scored_selection_laws/accounting.rs"]
mod accounting;
#[path = "scored_selection_laws/indexing.rs"]
mod indexing;
#[path = "scored_selection_laws/min_conflicts.rs"]
mod min_conflicts;
#[path = "scored_selection_laws/transaction.rs"]
mod transaction;

fn ready<S>(scorer: S) -> ReadyScorer<S> {
    ScorerPreflight::<S, ()>::ready(scorer)
        .into_ready()
        .expect("ready constructor is admitted")
}

#[derive(Clone, Debug)]
enum Script {
    Scores(Vec<VariableScoreRow>),
    Abstain(&'static str),
    Fail(&'static str),
}

#[derive(Debug)]
struct ScriptedScorer {
    script: Script,
    calls: Cell<usize>,
}

impl ScriptedScorer {
    fn scores(rows: Vec<VariableScoreRow>) -> Self {
        Self {
            script: Script::Scores(rows),
            calls: Cell::new(0),
        }
    }
}

impl<P: Problem> ScoreFreed<P> for ScriptedScorer {
    type Workspace = Vec<u32>;
    type ProjectionWork = u64;
    type ScorerWork = u64;
    type AbstentionCause = &'static str;
    type Failure = &'static str;

    fn score(
        &self,
        context: ScoringContext<'_, '_, P>,
        workspace: &mut Self::Workspace,
        rows: &mut Vec<VariableScoreRow>,
    ) -> ScorerInvocation<u64, u64, &'static str, &'static str> {
        let legal = context.legal();
        self.calls.set(self.calls.get().saturating_add(1));
        workspace.clear();
        workspace.extend(legal.iter().map(|variable| variable.0));
        let projected = u64::try_from(legal.len()).expect("legal length fits work counter");
        match &self.script {
            Script::Scores(scripted) => {
                rows.extend_from_slice(scripted);
                ScorerInvocation::Scores {
                    projection: projected,
                    scorer: u64::try_from(scripted.len()).expect("row length fits work counter"),
                }
            }
            Script::Abstain(cause) => ScorerInvocation::Abstained {
                cause: *cause,
                projection: projected,
                scorer: 1,
            },
            Script::Fail(error) => ScorerInvocation::Failed {
                error: *error,
                projection: projected,
                scorer: 1,
            },
        }
    }
}

fn destroy(cardinality: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(cardinality).expect("test cardinality is nonzero"))
}

fn evaluated(
    problem: &CountingProblem,
    legal: Vec<VariableId>,
    bound: usize,
) -> EvaluatedState<CountingProblem> {
    RunSetupEvaluation::evaluate(problem, CountingState::new(legal, bound))
        .into_parts()
        .0
}

#[derive(Debug, PartialEq)]
enum Observed {
    Selected {
        ids: Vec<VariableId>,
        rows: Vec<VariableScoreRow>,
        projection: u64,
        scorer: u64,
        inspected: usize,
        ranked: usize,
    },
    Abstained(&'static str, u64, u64),
    Failed(ScoredSelectionFailure<&'static str>, u64, u64, usize),
    DomainTooSmall {
        legal_count: usize,
        requested: usize,
    },
}

fn run_scoring(
    problem: &CountingProblem,
    current: &EvaluatedState<CountingProblem>,
    scorer: &ReadyScorer<ScriptedScorer>,
    cardinality: usize,
    workspace: &mut ScoredSelectionWorkspace<Vec<u32>>,
) -> Observed {
    with_scored_variables(
        problem,
        current,
        scorer,
        destroy(cardinality),
        workspace,
        |outcome| match outcome {
            ScoredSelectionOutcome::Selected {
                selection,
                scores,
                work,
            } => {
                let selected_work = work.work();
                Observed::Selected {
                    ids: selection.ids().collect(),
                    rows: scores.to_vec(),
                    projection: selected_work.projection,
                    scorer: selected_work.scorer,
                    inspected: selected_work.resolver.inspected_rows,
                    ranked: selected_work.resolver.ranked_rows,
                }
            }
            ScoredSelectionOutcome::Abstained { work } => {
                Observed::Abstained(work.cause(), work.work().projection, work.work().scorer)
            }
            ScoredSelectionOutcome::Failed { work } => Observed::Failed(
                work.failure().clone(),
                work.work().projection,
                work.work().scorer,
                work.work().resolver.inspected_rows,
            ),
            ScoredSelectionOutcome::DomainTooSmall { cause } => Observed::DomainTooSmall {
                legal_count: cause.legal_count,
                requested: cause.requested,
            },
        },
    )
}

#[test]
fn exact_k_uses_legal_ties_and_canonical_membership_order() {
    let problem = CountingProblem::new();
    let legal = vec![VariableId(9), VariableId(2), VariableId(7), VariableId(4)];
    let current = evaluated(&problem, legal, 10);
    let scorer = ready(ScriptedScorer::scores(vec![
        VariableScoreRow::new(VariableId(4), 5.0),
        VariableScoreRow::new(VariableId(9), 5.0),
        VariableScoreRow::new(VariableId(7), 1.0),
        VariableScoreRow::new(VariableId(2), 9.0),
    ]));
    let mut workspace = ScoredSelectionWorkspace::new(Vec::new());

    let observed = run_scoring(&problem, &current, &scorer, 2, &mut workspace);
    let Observed::Selected {
        ids,
        rows,
        projection,
        scorer: scorer_work,
        inspected,
        ranked,
    } = observed
    else {
        panic!("finite complete rows must select")
    };
    assert_eq!(ids, [VariableId(9), VariableId(2)]);
    assert_eq!(
        rows[0].variable(),
        VariableId(4),
        "proposal order is auxiliary"
    );
    assert_eq!((projection, scorer_work, inspected, ranked), (4, 4, 4, 4));
    assert_eq!(problem.enumeration_count(), 1);
    assert_eq!(scorer.get().calls.get(), 1);
}

#[test]
fn too_small_root_never_invokes_scorer_or_shrinks_k() {
    let problem = CountingProblem::new();
    let current = evaluated(&problem, vec![VariableId(1)], 2);
    let scorer = ready(ScriptedScorer::scores(Vec::new()));
    let mut workspace = ScoredSelectionWorkspace::new(Vec::new());

    assert_eq!(
        run_scoring(&problem, &current, &scorer, 2, &mut workspace),
        Observed::DomainTooSmall {
            legal_count: 1,
            requested: 2,
        }
    );
    assert_eq!(problem.enumeration_count(), 1);
    assert_eq!(scorer.get().calls.get(), 0);
}

#[test]
fn workspace_reuse_clears_grow_and_shrink_history() {
    let problem = CountingProblem::new();
    let mut workspace = ScoredSelectionWorkspace::new(Vec::new());
    let large = evaluated(
        &problem,
        vec![VariableId(0), VariableId(2), VariableId(4), VariableId(6)],
        8,
    );
    let large_scorer = ready(ScriptedScorer::scores(vec![
        VariableScoreRow::new(VariableId(0), 0.0),
        VariableScoreRow::new(VariableId(2), 1.0),
        VariableScoreRow::new(VariableId(4), 2.0),
        VariableScoreRow::new(VariableId(6), 3.0),
    ]));
    let Observed::Selected { ids: first, .. } =
        run_scoring(&problem, &large, &large_scorer, 2, &mut workspace)
    else {
        panic!("large root selects")
    };
    assert_eq!(first, [VariableId(4), VariableId(6)]);

    let small = evaluated(&problem, vec![VariableId(1), VariableId(3)], 4);
    let small_scorer = ready(ScriptedScorer::scores(vec![
        VariableScoreRow::new(VariableId(3), 0.0),
        VariableScoreRow::new(VariableId(1), 1.0),
    ]));
    let Observed::Selected { ids: second, .. } =
        run_scoring(&problem, &small, &small_scorer, 1, &mut workspace)
    else {
        panic!("small root selects")
    };
    assert_eq!(second, [VariableId(1)], "no large-root row may survive");
    assert_eq!(problem.enumeration_count(), 2);
    assert_eq!(large_scorer.get().calls.get(), 1);
    assert_eq!(small_scorer.get().calls.get(), 1);
}

#[test]
fn abstention_failure_and_malformed_rows_remain_distinct_without_fallback() {
    let problem = CountingProblem::new();
    let current = evaluated(&problem, vec![VariableId(1), VariableId(3)], 4);
    let mut workspace = ScoredSelectionWorkspace::new(Vec::new());
    let abstain = ready(ScriptedScorer {
        script: Script::Abstain("no confident score"),
        calls: Cell::new(0),
    });
    assert_eq!(
        run_scoring(&problem, &current, &abstain, 1, &mut workspace),
        Observed::Abstained("no confident score", 2, 1)
    );
    let failed = ready(ScriptedScorer {
        script: Script::Fail("backend invocation failed"),
        calls: Cell::new(0),
    });
    assert_eq!(
        run_scoring(&problem, &current, &failed, 1, &mut workspace),
        Observed::Failed(
            ScoredSelectionFailure::Scorer("backend invocation failed"),
            2,
            1,
            0,
        )
    );
    let malformed = ready(ScriptedScorer::scores(vec![
        VariableScoreRow::new(VariableId(1), f64::INFINITY),
        VariableScoreRow::new(VariableId(3), 0.0),
    ]));
    let Observed::Failed(ScoredSelectionFailure::InvalidScores(error), 2, 2, 1) =
        run_scoring(&problem, &current, &malformed, 1, &mut workspace)
    else {
        panic!("nonfinite score must be a charged malformed failure")
    };
    assert!(matches!(
        error,
        constraint_solver_lns::ScoredSelectionError::NonFiniteScore {
            variable: VariableId(1),
            position: 0,
            score_bits,
            class: constraint_solver_lns::NonFiniteScoreClass::PositiveInfinity,
        } if score_bits == f64::INFINITY.to_bits()
    ));
}

#[test]
fn preflight_categories_are_closed_and_incompatibility_mints_no_ready_scorer() {
    let ready: ScorerPreflight<_, &'static str> =
        ScorerPreflight::ready(ScriptedScorer::scores(Vec::new()));
    assert!(ready.is_ready());
    for incompatible in [
        ScorerRuntimeIncompatibility::Checkpoint("checkpoint"),
        ScorerRuntimeIncompatibility::DeclaredFamilySchema("schema"),
        ScorerRuntimeIncompatibility::Backend("backend"),
        ScorerRuntimeIncompatibility::DeviceMetadata("device"),
    ] {
        let preflight: ScorerPreflight<ScriptedScorer, _> =
            ScorerPreflight::RuntimeIncompatible(incompatible.clone());
        assert!(!preflight.is_ready());
        assert_eq!(
            preflight
                .into_ready()
                .expect_err("incompatible stays closed"),
            incompatible
        );
    }
}

#[test]
fn selecting_the_full_legal_domain_preserves_canonical_order() {
    let problem = CountingProblem::new();
    let current = evaluated(
        &problem,
        vec![VariableId(5), VariableId(1), VariableId(3)],
        6,
    );
    let scorer = ready(ScriptedScorer::scores(vec![
        VariableScoreRow::new(VariableId(3), -1.0),
        VariableScoreRow::new(VariableId(5), 9.0),
        VariableScoreRow::new(VariableId(1), 0.0),
    ]));
    let mut workspace = ScoredSelectionWorkspace::new(Vec::new());

    let Observed::Selected { ids, .. } =
        run_scoring(&problem, &current, &scorer, 3, &mut workspace)
    else {
        panic!("a complete finite domain must select")
    };
    assert_eq!(ids, [VariableId(5), VariableId(1), VariableId(3)]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn relabeling_legal_ids_and_rows_is_equivariant(
        scores in prop::collection::vec(-10_000_i32..10_000_i32, 4),
        offset in 0_u32..1_000,
    ) {
        let run = |base: u32| {
            let problem = CountingProblem::new();
            let ids: Vec<_> = [3_u32, 0, 7, 2]
                .into_iter()
                .map(|id| VariableId(id + base))
                .collect();
            let bound = usize::try_from(8 + base).expect("generated bound fits");
            let current = evaluated(&problem, ids.clone(), bound);
            let rows = ids
                .iter()
                .copied()
                .zip(scores.iter().copied())
                .map(|(id, score)| VariableScoreRow::new(id, f64::from(score)))
                .collect();
            let scorer = ready(ScriptedScorer::scores(rows));
            let mut workspace = ScoredSelectionWorkspace::new(Vec::new());
            let Observed::Selected { ids: selected_ids, .. } =
                run_scoring(&problem, &current, &scorer, 2, &mut workspace)
            else {
                panic!("finite complete rows select")
            };
            selected_ids
        };
        let baseline = run(0);
        let relabeled = run(offset);
        prop_assert_eq!(
            relabeled,
            baseline.into_iter().map(|id| VariableId(id.0 + offset)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn top_k_matches_a_full_total_order_oracle(
        scores in prop::collection::vec(-8_i32..=8_i32, 1..80),
        k_tag in any::<usize>(),
    ) {
        let legal: Vec<_> = (0..scores.len())
            .map(|position| {
                VariableId(u32::try_from(position.saturating_mul(101).saturating_add(3))
                    .expect("generated sparse id fits"))
            })
            .collect();
        let bound = legal.last().map_or(0, |variable| {
            usize::try_from(variable.0).expect("id fits").saturating_add(1)
        });
        let exact_count = k_tag.rem_euclid(scores.len()).saturating_add(1);
        let mut expected_positions: Vec<_> = (0..scores.len()).collect();
        expected_positions.sort_unstable_by(|left, right| {
            scores[*right]
                .cmp(&scores[*left])
                .then_with(|| left.cmp(right))
        });
        expected_positions.truncate(exact_count);
        expected_positions.sort_unstable();
        let expected: Vec<_> = expected_positions
            .into_iter()
            .map(|position| legal[position])
            .collect();
        let rows = legal
            .iter()
            .copied()
            .zip(scores.iter().copied())
            .rev()
            .map(|(variable, score)| VariableScoreRow::new(variable, f64::from(score)))
            .collect();
        let problem = CountingProblem::new();
        let current = evaluated(&problem, legal, bound);
        let scorer = ready(ScriptedScorer::scores(rows));
        let mut workspace = ScoredSelectionWorkspace::new(Vec::new());

        let Observed::Selected { ids, .. } =
            run_scoring(&problem, &current, &scorer, exact_count, &mut workspace)
        else {
            panic!("complete finite rows select")
        };
        prop_assert_eq!(ids, expected);
    }
}
