// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
};
use constraint_solver_core::{
    CandidateCost, CandidateRef, CandidateSelectionBackend as _, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionPoolStatus, CandidateSelectionStatus,
    CandidateSelectionTerminationDisposition, ExhaustedSearchCycleLimit,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
};

use super::verification::compare_oracle;
use super::*;

#[test]
fn first_omitted_solution_proves_the_goal_but_does_not_prove_frontier_exhaustion() {
    use CandidateSelectionSearchTermination::{FrontierExhausted, GoalSatisfied};

    let problem =
        CandidateSelectionProblem::new("four-feasible").with_item(CandidateSelectionItem::new(
            "item",
            ["a", "b", "c", "d"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    let pool = CandidateSelectionPoolRequest::new(
        NonZeroUsize::MIN.saturating_add(1),
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    );
    let request = || {
        CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(&problem).expect("valid model"))
            .budget(CpSolveBudget::Unbounded)
            .pool(pool)
            .build()
    };
    let early_outcome =
        ConflictGraphCandidateSelectionBackend::with_inference(InferencePolicy::SingletonClosure)
            .solve_request(request());
    assert_eq!(
        early_outcome.termination(),
        &CandidateSelectionTerminationDisposition::Terminated(GoalSatisfied)
    );
    let early = early_outcome.into_pool_report().deterministic_projection();
    let oracle = SmallCandidateSelectionBackend
        .solve_request(request())
        .into_pool_report()
        .deterministic_projection();
    assert_eq!(early.status, oracle.status);
    assert_eq!(early.pool_status, oracle.pool_status);
    assert_eq!(early.solutions, oracle.solutions);
    assert_eq!(early.observed_solutions, 3);
    assert_eq!(oracle.observed_solutions, 4);
    assert!(matches!(
        compare_oracle(&problem, GoalSatisfied, &early, &oracle),
        Ok(StudyOracleVerification::ExactResults)
    ));
    assert!(matches!(
        compare_oracle(&problem, FrontierExhausted, &early, &oracle),
        Err(CandidateStudyError::ImpossibleStop {
            observed: 3,
            total: 4,
            ..
        })
    ));
    let overstated = DeterministicCandidateSelectionPoolReport {
        observed_solutions: 5,
        ..early
    };
    let budget = CandidateSelectionSearchTermination::AssignmentBudgetExhausted {
        limit: NonZeroU64::MIN.saturating_add(4),
    };
    assert!(matches!(
        compare_oracle(&problem, budget, &overstated, &oracle),
        Err(CandidateStudyError::ImpossibleStop {
            observed: 5,
            total: 4,
            ..
        })
    ));
}

#[test]
fn oracle_counts_respect_the_goal_and_budget_transition_order() {
    use CandidateSelectionSearchTermination::{
        AssignmentBudgetExhausted, FrontierExhausted, GoalSatisfied,
    };
    use StudyOracleVerification::{CanonicalBudgetPrefix, ExactResults};

    let replay = CandidateSelectionReplay::from_json(include_bytes!(
        "../../../../benchmarks/candidate-selection/replays/tiny-sat.json"
    ))
    .expect("archived model with exactly three feasible assignments");
    let problem = replay.model().problem();
    let scored = problem.clone().with_cost(CandidateCost::new(
        CandidateRef::new("a", "a0"),
        "oracle-boundary",
        1,
        1,
        "one weighted term disables the early canonical goal",
    ));
    let request = |model: &CandidateSelectionProblem, capacity, budget| {
        CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(model).expect("valid oracle model"))
            .budget(budget)
            .pool(CandidateSelectionPoolRequest::new(
                NonZeroUsize::new(capacity).expect("positive capacity"),
                CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            ))
            .build()
    };
    let backend =
        ConflictGraphCandidateSelectionBackend::with_inference(InferencePolicy::SingletonClosure);
    let one = NonZeroU64::MIN;
    let two = one.saturating_add(1);
    let three = two.saturating_add(1);
    let unbounded = CpSolveBudget::Unbounded;
    for (model, capacity, budget, stop, verification) in [
        (problem, 1, unbounded, GoalSatisfied, ExactResults),
        (problem, 2, unbounded, GoalSatisfied, ExactResults),
        (problem, 3, unbounded, FrontierExhausted, ExactResults),
        (
            problem,
            4,
            CpSolveBudget::AssignmentLimit(three),
            FrontierExhausted,
            ExactResults,
        ),
        (
            problem,
            4,
            CpSolveBudget::AssignmentLimit(two),
            AssignmentBudgetExhausted { limit: two },
            CanonicalBudgetPrefix,
        ),
        (&scored, 1, unbounded, FrontierExhausted, ExactResults),
    ] {
        let outcome = backend.solve_request(request(model, capacity, budget));
        assert_eq!(
            outcome.termination(),
            &CandidateSelectionTerminationDisposition::Terminated(stop)
        );
        let report = outcome.into_pool_report().deterministic_projection();
        let oracle = SmallCandidateSelectionBackend
            .solve_request(request(model, capacity, CpSolveBudget::Unbounded))
            .into_pool_report()
            .deterministic_projection();
        assert_eq!(oracle.observed_solutions, 3);
        assert_eq!(
            compare_oracle(model, stop, &report, &oracle).expect("real stop verifies"),
            verification
        );
        check_neighbor_stops(model, stop, &report, &oracle);
    }
}

fn check_neighbor_stops(
    model: &CandidateSelectionProblem,
    stop: CandidateSelectionSearchTermination,
    report: &DeterministicCandidateSelectionPoolReport,
    oracle: &DeterministicCandidateSelectionPoolReport,
) {
    use CandidateSelectionSearchTermination::{
        AssignmentBudgetExhausted, FrontierExhausted, GoalSatisfied, SearchCycleBudgetExhausted,
        TimeBudgetExhausted,
    };

    let one = NonZeroU64::MIN;
    let three = one.saturating_add(2);
    let cycles = SearchCycleBudgetExhausted {
        exhausted: ExhaustedSearchCycleLimit::Total(one),
    };
    let interrupted_report = DeterministicCandidateSelectionPoolReport {
        status: CandidateSelectionStatus::Feasible,
        pool_status: if report.requested_count == 1 {
            CandidateSelectionPoolStatus::SingleCandidate
        } else {
            CandidateSelectionPoolStatus::Truncated
        },
        ..report.clone()
    };
    match stop {
        GoalSatisfied => {
            assert!(matches!(
                compare_oracle(model, FrontierExhausted, report, oracle),
                Err(CandidateStudyError::ImpossibleStop { .. })
            ));
            for interrupted in [cycles, AssignmentBudgetExhausted { limit: one }] {
                assert!(matches!(
                    compare_oracle(model, interrupted, &interrupted_report, oracle),
                    Err(CandidateStudyError::ImpossibleStop { .. }
                        | CandidateStudyError::ObservedCount { .. })
                ));
            }
        }
        FrontierExhausted => {
            assert!(matches!(
                compare_oracle(
                    model,
                    AssignmentBudgetExhausted { limit: three },
                    &interrupted_report,
                    oracle
                ),
                Err(CandidateStudyError::ImpossibleStop { .. })
            ));
            assert!(matches!(
                compare_oracle(model, GoalSatisfied, report, oracle),
                Err(CandidateStudyError::ImpossibleStop { .. })
            ));
            let expected_budget = if model.costs.is_empty() {
                StudyOracleVerification::CanonicalBudgetPrefix
            } else {
                StudyOracleVerification::BudgetStopOnly
            };
            assert_eq!(
                compare_oracle(model, cycles, &interrupted_report, oracle)
                    .expect("a cycle stop can have the full count below the goal"),
                expected_budget
            );
        }
        AssignmentBudgetExhausted { .. } => {
            assert!(matches!(
                compare_oracle(
                    model,
                    AssignmentBudgetExhausted { limit: one },
                    report,
                    oracle
                ),
                Err(CandidateStudyError::ObservedCount { .. })
            ));
        }
        SearchCycleBudgetExhausted { .. } | TimeBudgetExhausted { .. } => {}
    }
}

#[test]
fn a_singleton_product_at_the_depth_cap_runs_but_one_more_item_is_refused() {
    let replay = |items| {
        let mut problem = CandidateSelectionProblem::new("one-raw-assignment");
        for item in 0..items {
            problem = problem.with_item(CandidateSelectionItem::new(
                format!("item-{item}"),
                vec![CandidateSelectionCandidate::new("only")],
            ));
        }
        CandidateSelectionReplay::new(
            problem,
            ReplayProvenance::SyntheticGenerated {
                generator: file!().to_owned(),
                fixture: "singleton-oracle-depth".to_owned(),
            },
        )
        .expect("valid singleton replay")
    };
    let at_limit = CandidateStudy::builder()
        .model(replay(MAX_ORACLE_ITEMS))
        .capacity(NonZeroU64::MIN)
        .oracle_limit(NonZeroU64::MIN)
        .build()
        .expect("oracle admits the documented cap")
        .run()
        .expect("oracle completes at the cap");
    assert_eq!(
        at_limit.oracle_verification,
        StudyOracleVerification::ExactResults
    );

    let deep = replay(MAX_ORACLE_ITEMS + 1);
    assert_eq!(
        deep.model().index().problem_shape().cartesian_product,
        Some(1)
    );
    assert!(matches!(
        CandidateStudy::builder()
            .model(deep)
            .capacity(NonZeroU64::MIN)
            .oracle_limit(NonZeroU64::MIN)
            .build(),
        Err(CandidateStudyError::OracleDepth {
            items: 129,
            limit: MAX_ORACLE_ITEMS,
        })
    ));
    let _ordinary_study = CandidateStudy::builder()
        .model(replay(MAX_ORACLE_ITEMS + 1))
        .capacity(NonZeroU64::MIN)
        .build()
        .expect("the oracle-only guard permits ordinary studies at this depth");
}

#[test]
fn explicit_study_modes_preserve_typed_admission_errors() {
    let unscored =
        include_bytes!("../../../../benchmarks/candidate-selection/replays/tiny-sat.json");
    let scored =
        include_bytes!("../../../../benchmarks/candidate-selection/replays/scored-late-tuple.json");
    let solve = |bytes: &[u8], mechanism, budget| {
        CandidateStudy::builder()
            .model(CandidateSelectionReplay::from_json(bytes).expect("checked fixture"))
            .capacity(NonZeroU64::MIN)
            .mechanism(mechanism)
            .budget(budget)
            .build()
            .expect("common request is admissible")
            .run()
    };
    let limit = CpSolveBudget::AssignmentLimit(NonZeroU64::MIN);
    assert!(matches!(
        solve(unscored, StudyMechanism::ComponentMerge, limit),
        Err(CandidateStudyError::Component(ComponentPrefixError::Budget { budget })) if budget == limit
    ));
    assert!(matches!(
        solve(
            scored,
            StudyMechanism::ComponentMerge,
            CpSolveBudget::Unbounded
        ),
        Err(CandidateStudyError::Component(
            ComponentPrefixError::Objective {
                unary: 1,
                tuples: 1
            }
        ))
    ));
    assert!(matches!(
        solve(
            unscored,
            StudyMechanism::ScoredBranchAndBound,
            CpSolveBudget::Unbounded
        ),
        Err(CandidateStudyError::Scored(
            RankBoundStudyError::ObjectiveRequired(_)
        ))
    ));
}

#[test]
fn time_limits_keep_the_selected_mechanisms_typed_refusal() {
    let unscored =
        include_bytes!("../../../../benchmarks/candidate-selection/replays/tiny-sat.json");
    let scored =
        include_bytes!("../../../../benchmarks/candidate-selection/replays/scored-late-tuple.json");
    let time = CpSolveBudget::time_limit(std::time::Duration::from_millis(5));
    let admit = |bytes: &[u8], mechanism, budget| {
        CandidateStudy::builder()
            .model(CandidateSelectionReplay::from_json(bytes).expect("checked fixture"))
            .capacity(NonZeroU64::MIN)
            .mechanism(mechanism)
            .budget(budget)
            .build()
    };

    for mechanism in [StudyMechanism::Baseline, StudyMechanism::Mac] {
        assert!(matches!(
            admit(unscored, mechanism, time),
            Err(CandidateStudyError::Budget(budget)) if budget == time
        ));
    }
    assert!(matches!(
        admit(unscored, StudyMechanism::ComponentMerge, time),
        Err(CandidateStudyError::Component(ComponentPrefixError::Budget { budget })) if budget == time
    ));
    assert!(matches!(
        admit(scored, StudyMechanism::ScoredBranchAndBound, time),
        Err(CandidateStudyError::Scored(RankBoundStudyError::Budget(budget))) if budget == time
    ));
    for mechanism in [
        StudyMechanism::BranchingCanonical,
        StudyMechanism::BranchingMrv,
        StudyMechanism::BranchingEffectiveDegree,
        StudyMechanism::BranchingFailureWeightedDegree,
    ] {
        assert!(matches!(
            admit(unscored, mechanism, time),
            Err(CandidateStudyError::Branching(BranchingStudyError::Request { pool, budget }))
                if pool.capacity() == NonZeroUsize::MIN && budget == time
        ));
    }
    for (bytes, mechanism) in [
        (unscored.as_slice(), StudyMechanism::Baseline),
        (unscored.as_slice(), StudyMechanism::Mac),
        (unscored.as_slice(), StudyMechanism::ComponentMerge),
        (scored.as_slice(), StudyMechanism::ScoredBranchAndBound),
    ] {
        let _admitted = admit(bytes, mechanism, CpSolveBudget::Unbounded)
            .expect("each mechanism still admits its supported unbounded request");
    }
}
