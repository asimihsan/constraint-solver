// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Core API contract tests.

#![allow(
    clippy::expect_used,
    reason = "contract fixtures fail loudly when their static schemas are invalid"
)]

use std::collections::BTreeSet;

use constraint_solver_core::{
    ConstraintBackend as _, ConstraintProblem, CpAssignment, CpConstraint, CpModel,
    CpObjectiveTerm, CpSolveBudget, CpSolveReport, CpSolveStatus, CpVariable, EntityId,
    EvaluationStatus, FeatureKey, MoveKey, MultiLevelScore, RegionKey, RepairEvidence,
    ReversibleProblem, SEARCH_REPORT_SCHEMA_VERSION, ScoreSchema, SearchBudget, SearchOptions,
    SmallFiniteDomainBackend, StateFingerprint, StopReason, ViolationKey,
    lns::{extract_subproblem, run_repair},
    repair::{HeuristicRepairBackend, RepairAssignment, RepairResult},
    run_search,
    tabu::{TabuKey, TabuMemory},
    telemetry::TraceEventKind,
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct CounterProblem {
    value: i64,
}

fn score(required: i64, quality: i64) -> constraint_solver_core::EvaluatedScore {
    MultiLevelScore::from_values(
        ScoreSchema::new("core-counter", 1, ["required", "quality"])
            .expect("static counter schema is valid"),
        [required, quality],
    )
    .expect("two values match two levels")
    .evaluated(EvaluationStatus::ModelFeasible)
}

#[test]
fn state_fingerprint_and_tabu_key_variants_are_stable_and_serializable() {
    let fingerprint = StateFingerprint::from("state:focus=1");
    let same_fingerprint = StateFingerprint::new("state:focus=1");
    assert_eq!(fingerprint, same_fingerprint);
    assert_eq!(fingerprint.as_str(), "state:focus=1");

    let mut ordered = BTreeSet::new();
    ordered.insert(StateFingerprint::from("state:b"));
    ordered.insert(StateFingerprint::from("state:a"));
    assert_eq!(
        ordered.into_iter().collect::<Vec<_>>(),
        vec![
            StateFingerprint::from("state:a"),
            StateFingerprint::from("state:b")
        ]
    );

    let keys = vec![
        TabuKey::Entity(EntityId::from("entity:focus")),
        TabuKey::Move(MoveKey::from("move:focus=1")),
        TabuKey::Feature(FeatureKey::from("feature:crossing")),
        TabuKey::Violation(ViolationKey::from("violation:overlap")),
        TabuKey::State(fingerprint.clone()),
    ];
    let Ok(json) = serde_json::to_string(&keys) else {
        panic!("expected tabu keys to serialize");
    };
    let Ok(roundtrip) = serde_json::from_str::<Vec<TabuKey>>(&json) else {
        panic!("expected tabu keys to deserialize");
    };
    assert_eq!(roundtrip, keys);

    let mut tabu = TabuMemory::default();
    let key = TabuKey::State(fingerprint);
    tabu.remember(key.clone(), 10, 2);
    assert!(tabu.is_tabu(&key, 11));
    assert!(tabu.is_tabu(&key, 12));
    assert!(!tabu.is_tabu(&key, 13));
}

impl CounterProblem {
    const fn new(value: i64) -> Self {
        Self { value }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CounterMove {
    next_value: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct CounterUndo {
    previous_value: i64,
}

impl ReversibleProblem for CounterProblem {
    type Move = CounterMove;
    type Undo = CounterUndo;

    fn fixture_name(&self) -> &str {
        "counter-contract"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        score(self.value.abs(), 0)
    }

    fn propose_moves(&self, _iteration: u64, _seed: u64) -> Vec<Self::Move> {
        if self.value == 0 {
            return Vec::new();
        }
        let step = if self.value > 0 { -1 } else { 1 };
        vec![
            CounterMove {
                next_value: self.value,
            },
            CounterMove {
                next_value: self.value.saturating_add(step),
            },
        ]
    }

    fn move_key(&self, candidate: &Self::Move) -> MoveKey {
        MoveKey::new(format!("counter:{}", candidate.next_value))
    }

    fn apply(&mut self, candidate: &Self::Move) -> Self::Undo {
        let previous_value = self.value;
        self.value = candidate.next_value;
        CounterUndo { previous_value }
    }

    fn undo(&mut self, undo: Self::Undo) {
        self.value = undo.previous_value;
    }

    fn dirty_regions(&self, _candidate: &Self::Move) -> Vec<RegionKey> {
        vec![RegionKey::from("counter")]
    }
}

impl ConstraintProblem for CounterProblem {
    fn cp_model(&self) -> CpModel {
        CpModel::new("counter-cp-contract")
            .with_variable(CpVariable::new("counter", vec![-1, 0, 1]))
            .with_constraint(CpConstraint::EqualsConstant {
                variable: EntityId::from("counter"),
                value: 0,
            })
            .with_objective_term(CpObjectiveTerm::MinimizeAbs {
                variable: EntityId::from("counter"),
                target: 0,
                weight: 1,
                feature: FeatureKey::from("distance_to_zero"),
            })
    }

    fn apply_assignment(&mut self, assignment: &CpAssignment) {
        if let Some(value) = assignment.get("counter") {
            self.value = value;
        }
    }
}

fn unsupported_reason(report: CpSolveReport) -> String {
    match report.status() {
        CpSolveStatus::Unsupported { reason } => reason,
        CpSolveStatus::Optimal
        | CpSolveStatus::Feasible
        | CpSolveStatus::Infeasible
        | CpSolveStatus::Unknown => String::new(),
    }
}

#[test]
fn reversible_move_restores_score_and_dirty_scope() {
    let mut problem = CounterProblem::new(2);
    let initial = problem.current_score();
    let candidate = CounterMove { next_value: 1 };
    let dirty_regions = problem.dirty_regions(&candidate);

    let undo = problem.apply(&candidate);
    let candidate_score = problem.current_score();
    problem.undo(undo);

    assert!(
        candidate_score
            .compare_score(&initial)
            .is_ok_and(std::cmp::Ordering::is_lt)
    );
    assert_eq!(dirty_regions, vec![RegionKey::from("counter")]);
    assert_eq!(problem.current_score(), initial);
}

#[test]
fn search_records_accepted_rejected_and_stop_evidence() {
    let mut problem = CounterProblem::new(3);
    let report = run_search(
        &mut problem,
        SearchBudget::iterations(99, 3).with_target_score(score(0, 0)),
        SearchOptions::default(),
    )
    .expect("counter search scores share a schema");

    assert_eq!(report.fixture, "counter-contract");
    assert_eq!(report.schema_version, SEARCH_REPORT_SCHEMA_VERSION);
    assert_eq!(report.stop_reason, StopReason::TargetScoreReached);
    assert_eq!(report.final_score.score.values(), &[0, 0]);
    assert_eq!(report.accepted_count, 3);
    assert!(report.rejected_count >= 3);
    assert!(
        report
            .events
            .iter()
            .any(|event| event.kind == TraceEventKind::MoveAccepted)
    );
    assert!(
        report
            .events
            .iter()
            .any(|event| event.kind == TraceEventKind::SearchStopped && event.iteration == 2)
    );
}

#[test]
fn finite_domain_backend_solves_any_constraint_problem_model() {
    let mut problem = CounterProblem::new(1);
    let backend = SmallFiniteDomainBackend;
    let report = backend.solve(&problem.cp_model(), CpSolveBudget::assignment_limit(16));
    let Some(assignment) = report.assignment() else {
        panic!("expected a finite-domain assignment");
    };

    problem.apply_assignment(assignment);

    assert_eq!(report.status(), CpSolveStatus::Optimal);
    assert_eq!(assignment.get("counter"), Some(0));
    assert_eq!(problem.current_score().score.values(), &[0, 0]);
}

#[test]
fn finite_domain_backend_rejects_invalid_models() {
    let backend = SmallFiniteDomainBackend;
    let duplicate_variable = CpModel::new("duplicate-variable")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_variable(CpVariable::new("x", vec![1]));
    let missing_objective = CpModel::new("missing-objective")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("missing"),
            target: 0,
            weight: 1,
            feature: FeatureKey::from("missing-objective"),
        });
    let negative_weight = CpModel::new("negative-weight")
        .with_variable(CpVariable::new("x", vec![0]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: EntityId::from("x"),
            target: 0,
            weight: -1,
            feature: FeatureKey::from("negative-weight"),
        });

    assert!(
        unsupported_reason(backend.solve(&duplicate_variable, CpSolveBudget::assignment_limit(16)))
            .contains("duplicate")
    );
    assert!(
        unsupported_reason(backend.solve(&missing_objective, CpSolveBudget::assignment_limit(16)))
            .contains("missing")
    );
    assert!(
        unsupported_reason(backend.solve(&negative_weight, CpSolveBudget::assignment_limit(16)))
            .contains("negative")
    );
}

#[test]
fn tabu_memory_expires_and_aspiration_tracks_better_scores() {
    let mut tabu = TabuMemory::default();
    let key = TabuKey::Move(MoveKey::from("counter:1"));
    tabu.remember(key.clone(), 2, 3);

    assert!(tabu.is_tabu(&key, 4));
    assert!(tabu.is_tabu(&key, 5));
    let decision = tabu.decision(vec![key.clone()], 4, &score(1, 0), &score(0, 0));
    assert_eq!(decision.hit_keys, vec![key.clone()]);
    assert!(decision.rejected);
    assert!(tabu.rejects(&key, 4, &score(1, 0), &score(0, 0),));

    let aspirational = tabu.decision(vec![key.clone()], 4, &score(0, 0), &score(1, 0));
    assert!(aspirational.aspiration);
    assert!(!aspirational.rejected);
    assert!(!tabu.rejects(&key, 4, &score(0, 0), &score(1, 0),));

    tabu.expire(5);
    assert!(tabu.is_tabu(&key, 5));
    tabu.expire(6);
    assert!(!tabu.is_tabu(&key, 6));
    assert!(TabuMemory::aspiration_allows(&score(0, 1), &score(1, 0),));
}

#[test]
fn repair_backend_reports_improvement_and_unsupported_scope() {
    let backend = HeuristicRepairBackend;
    let supported = extract_subproblem(
        "counter-neighborhood",
        vec![EntityId::from("counter")],
        score(2, 2),
    );
    let unsupported = extract_subproblem("empty-neighborhood", Vec::new(), score(0, 0));

    match run_repair(&backend, &supported) {
        RepairResult::Repaired {
            evidence,
            assignment,
            score_estimate,
        } => {
            let mut problem = CounterProblem::new(2);
            assert_eq!(
                evidence,
                vec![RepairEvidence::HeuristicRepair {
                    name: "counter-neighborhood".to_owned(),
                }]
            );
            let RepairAssignment::FiniteDomain(finite_domain_assignment) = assignment else {
                panic!("heuristic repair should return finite-domain assignments");
            };
            problem.apply_assignment(&finite_domain_assignment);
            assert!(
                score_estimate.is_some(),
                "heuristic repair should report its backend-local estimate"
            );
            assert_eq!(problem.current_score().score.values(), &[0, 0]);
        }
        other @ (RepairResult::Infeasible { .. }
        | RepairResult::Unsupported { .. }
        | RepairResult::Timeout) => {
            panic!("expected repair result, got {other:?}");
        }
    }

    match run_repair(&backend, &unsupported) {
        RepairResult::Unsupported { reason } => {
            assert_eq!(reason, "subproblem has no entities");
        }
        other @ (RepairResult::Repaired { .. }
        | RepairResult::Infeasible { .. }
        | RepairResult::Timeout) => {
            panic!("expected unsupported result, got {other:?}");
        }
    }
}

#[test]
fn violation_keys_remain_domain_stable() {
    let violation_key = ViolationKey::from("counter-too-far");

    assert_eq!(violation_key.as_str(), "counter-too-far");
}
