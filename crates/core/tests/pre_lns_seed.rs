// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Transactional pre-LNS seed-improvement contracts.

#![expect(
    clippy::expect_used,
    reason = "contract fixtures fail at exact boundaries"
)]

use constraint_solver_core::{
    CpAssignment, EntityId, EvaluatedObjectiveState, LnsDecisionEvidenceContext, LnsLifecycleEvent,
    LnsLifecycleObserver, LnsOperatorId, LnsOptions, LnsProblem as _, LnsRunError, NumericUnit,
    OBJECTIVE_OBSERVATION_SCHEMA_VERSION, ObjectiveComponentDefinition, ObjectiveComponentId,
    ObjectiveComponentIdentity, ObjectiveObservation, ObjectiveObservationCaptureError,
    ObjectiveObservationContract, ObjectiveObservationSnapshot, ObjectiveParticipation,
    ObjectiveSemanticRef, ObjectiveSemanticVersion, ObjectiveStateEvaluator,
    OperatorCandidateDraft, OperatorLifecycleKind, OperatorLifecycleRegistries,
    OperatorWorkContext, PreLnsHeuristic, PreLnsHeuristicError, PreLnsNoSelectionReason,
    PreLnsObjectivePrimaryError, PreLnsOperatorScheduleConfig, PreLnsOperatorScheduleEntry,
    PreLnsRegistry, PreLnsSelectionRecord, ProposalRefinerRegistry, RepairAssignment, SourceLabel,
    ValidatedObjectiveObservationContract, run_lns,
    run_lns_with_decision_and_objective_evidence_and_operators,
    run_lns_with_decision_evidence_and_operators,
};

#[expect(dead_code, reason = "shared support provides broader fixture behavior")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;

use lns_memory_support::FOCUS;
use lns_multi_repair_support::{BatchBackend, MultiRepairProblem, NamedSelector};

struct ValuesHeuristic {
    id: LnsOperatorId,
    values: Vec<i64>,
}

struct ObjectiveEvaluator {
    calls: usize,
    fail_at: Vec<usize>,
}

impl ObjectiveStateEvaluator<MultiRepairProblem> for ObjectiveEvaluator {
    fn evaluate(
        &mut self,
        problem: &MultiRepairProblem,
        contract: &ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError> {
        self.calls += 1;
        if self.fail_at.contains(&self.calls) {
            return Err(ObjectiveObservationCaptureError::evaluation_failed(
                "scripted pre-LNS capture failure",
            ));
        }
        let score = problem.current_score();
        Ok(EvaluatedObjectiveState {
            score: score.clone(),
            snapshot: ObjectiveObservationSnapshot {
                schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
                contract_digest: contract.digest().clone(),
                observations: score
                    .score
                    .schema()
                    .identity()
                    .levels
                    .iter()
                    .zip(score.score.values())
                    .map(|(component_id, value)| ObjectiveObservation {
                        component_id: ObjectiveComponentId::from(component_id.as_str()),
                        normalized_value: *value,
                        subjects: Vec::new(),
                    })
                    .collect(),
            },
        })
    }
}

fn objective_context(run_id: &str) -> LnsDecisionEvidenceContext {
    let schema = MultiRepairProblem::new(0)
        .current_score()
        .score
        .schema()
        .identity()
        .clone();
    let contract = ObjectiveObservationContract {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        score_schema: schema.clone(),
        components: schema
            .levels
            .iter()
            .map(|id| ObjectiveComponentDefinition {
                identity: ObjectiveComponentIdentity {
                    id: ObjectiveComponentId::from(id.as_str()),
                    semantic_version: ObjectiveSemanticVersion(1),
                    semantic_ref: ObjectiveSemanticRef::new(format!("fixture:{}:v1", id.as_str())),
                    numeric_unit: NumericUnit::from("points"),
                },
                participation: ObjectiveParticipation::ScoreLevel(id.clone()),
            })
            .collect(),
        ownership: Vec::new(),
    };
    LnsDecisionEvidenceContext::new(run_id, "config:pre-lns-objective")
        .expect("valid context")
        .with_objective_observation_contract(contract)
        .expect("valid objective contract")
}

impl PreLnsHeuristic<MultiRepairProblem> for ValuesHeuristic {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_drafts_per_visit(&self) -> u64 {
        u64::try_from(self.values.len()).expect("fixture length fits u64")
    }

    fn propose(
        &mut self,
        _problem: &MultiRepairProblem,
        _scope: &constraint_solver_core::PreLnsAssignmentScope,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, PreLnsHeuristicError> {
        context.reserve_draft_attempts(self.max_drafts_per_visit())?;
        Ok(self
            .values
            .iter()
            .map(|value| {
                let mut assignment = CpAssignment::default();
                assignment.insert(EntityId::from(FOCUS), *value);
                OperatorCandidateDraft {
                    assignment: RepairAssignment::FiniteDomain(assignment),
                    source_label: SourceLabel::from("pre-lns:test"),
                    domain_evidence: Vec::new(),
                }
            })
            .collect())
    }
}

#[derive(Default)]
struct Observer;

impl LnsLifecycleObserver for Observer {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

fn options(ids: &[&str], maximum: u64) -> LnsOptions {
    LnsOptions {
        pre_lns_operators: PreLnsOperatorScheduleConfig {
            entries: ids
                .iter()
                .map(|id| PreLnsOperatorScheduleEntry::enabled((*id).into(), maximum, maximum))
                .collect(),
            max_retained_snapshot_bytes: 0x0010_0000,
        },
        ..LnsOptions::synthetic(31, 0)
    }
}

#[test]
fn selects_lexicographically_best_trial_and_initializes_lns_from_it() {
    let mut registries = OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(vec![Box::new(ValuesHeuristic {
            id: "seed:a".into(),
            values: vec![8, 4, 6],
        })])
        .unwrap(),
        ProposalRefinerRegistry::new(Vec::new()).unwrap(),
    );
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(Vec::new());
    let mut observer = Observer;
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &BatchBackend::new(Vec::new()),
        options(&["seed:a"], 3),
        LnsDecisionEvidenceContext::new("run:pre-lns", "config:pre-lns").unwrap(),
        &mut registries,
        &mut observer,
    )
    .expect("pre-LNS run succeeds");

    let stream = report
        .decision_stream
        .as_ref()
        .expect("canonical decision stream");
    let mut replay = constraint_solver_core::LifecycleReplay::new();
    for event in &stream.events {
        replay.apply(event);
        if let constraint_solver_core::LnsDecisionEvent::PreLnsSelectionTransition(selection) =
            event
        {
            let result = selection
                .resulting_visit
                .as_ref()
                .expect("selected seed establishes a visit");
            assert_eq!(replay.decision_source(), Some(result));
        }
    }

    assert_eq!(problem.focus, 4);
    assert_eq!(report.seed_score.score.values(), &[4, 0]);
    assert_eq!(report.best_score, report.seed_score);
    assert_eq!(report.pre_lns_selections.len(), 1);
    assert!(matches!(
        &report.pre_lns_selections[0],
        PreLnsSelectionRecord::Selected { origin, .. }
            if origin.run_id == "run:pre-lns" && origin.candidate_rank == 1
    ));
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::PreLnsSelection { record_ordinal: 0 }
    );
    assert_eq!(problem.applied_values, vec![8, 4, 6, 4]);
    assert_eq!(problem.undo_values, vec![8, 4, 6]);
    assert_eq!(
        report.iterations,
        Vec::<constraint_solver_core::LnsIterationReport>::new()
    );
    assert!(matches!(
        report
            .pre_lns_resources
            .as_ref()
            .map(|resources| &resources.observed.retained_snapshot_bytes),
        Some(constraint_solver_core::MeasurementAvailability::Measured(
            16
        ))
    ));
}

#[test]
fn sequential_visits_commit_at_most_once_and_advance_the_seed() {
    let mut registries = OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(vec![
            Box::new(ValuesHeuristic {
                id: "seed:a".into(),
                values: vec![8, 7],
            }),
            Box::new(ValuesHeuristic {
                id: "seed:b".into(),
                values: vec![6, 9],
            }),
        ])
        .unwrap(),
        ProposalRefinerRegistry::new(Vec::new()).unwrap(),
    );
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(Vec::new());
    let mut observer = Observer;
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &BatchBackend::new(Vec::new()),
        options(&["seed:a", "seed:b"], 2),
        LnsDecisionEvidenceContext::new("run:sequential", "config:sequential").unwrap(),
        &mut registries,
        &mut observer,
    )
    .unwrap();
    assert_eq!(problem.focus, 6);
    assert_eq!(report.pre_lns_selections.len(), 2);
    assert!(
        report
            .pre_lns_selections
            .iter()
            .all(|record| matches!(record, PreLnsSelectionRecord::Selected { .. }))
    );
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::PreLnsSelection { record_ordinal: 1 }
    );
}

#[test]
fn no_improvement_is_normal_and_registryless_paths_fail_before_mutation() {
    let configured = options(&["seed:a"], 1);
    let mut plain_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut plain_selector = NamedSelector::new(Vec::new());
    assert_eq!(
        run_lns(
            &mut plain_problem,
            &mut plain_selector,
            &BatchBackend::new(Vec::new()),
            configured.clone(),
        ),
        Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: OperatorLifecycleKind::PreLns,
        })
    );
    assert_eq!(plain_problem.applied_values, Vec::<i64>::new());

    let mut registries = OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(vec![Box::new(ValuesHeuristic {
            id: "seed:a".into(),
            values: vec![12],
        })])
        .unwrap(),
        ProposalRefinerRegistry::new(Vec::new()).unwrap(),
    );
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(Vec::new());
    let mut observer = Observer;
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &BatchBackend::new(Vec::new()),
        configured,
        LnsDecisionEvidenceContext::new("run:no-improvement", "config:no-improvement").unwrap(),
        &mut registries,
        &mut observer,
    )
    .unwrap();
    assert_eq!(problem.focus, 10);
    assert!(matches!(
        report.pre_lns_selections.as_slice(),
        [PreLnsSelectionRecord::NoSelection {
            reason: PreLnsNoSelectionReason::NoStrictImprovement,
            ..
        }]
    ));
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::RunStart
    );
}

#[test]
fn objective_authority_captures_trials_restores_and_selected_seed_once() {
    let mut registries = OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(vec![Box::new(ValuesHeuristic {
            id: "seed:a".into(),
            values: vec![8, 4],
        })])
        .unwrap(),
        ProposalRefinerRegistry::new(Vec::new()).unwrap(),
    );
    let mut evaluator = ObjectiveEvaluator {
        calls: 0,
        fail_at: Vec::new(),
    };
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(Vec::new());
    let report = run_lns_with_decision_and_objective_evidence_and_operators(
        &mut problem,
        &mut selector,
        &BatchBackend::new(Vec::new()),
        options(&["seed:a"], 2),
        objective_context("run:pre-lns-objective"),
        &mut evaluator,
        &mut registries,
        &mut Observer,
    )
    .expect("objective-aware pre-LNS succeeds");

    assert_eq!(problem.focus, 4);
    assert_eq!(report.seed_score.score.values(), &[4, 0]);
    assert_eq!(evaluator.calls, 6);
    assert_eq!(problem.applied_values, vec![8, 4, 4]);
    assert_eq!(problem.undo_values, vec![8, 4]);
}

#[test]
fn trial_capture_failure_preserves_primary_and_verifies_compensation() {
    let mut registries = OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(vec![Box::new(ValuesHeuristic {
            id: "seed:a".into(),
            values: vec![8],
        })])
        .unwrap(),
        ProposalRefinerRegistry::new(Vec::new()).unwrap(),
    );
    let mut evaluator = ObjectiveEvaluator {
        calls: 0,
        fail_at: vec![2],
    };
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let error = run_lns_with_decision_and_objective_evidence_and_operators(
        &mut problem,
        &mut NamedSelector::new(Vec::new()),
        &BatchBackend::new(Vec::new()),
        options(&["seed:a"], 1),
        objective_context("run:pre-lns-objective-failure"),
        &mut evaluator,
        &mut registries,
        &mut Observer,
    )
    .expect_err("trial capture must fail");

    assert_eq!(problem.focus, 10);
    assert_eq!(problem.applied_values, vec![8]);
    assert_eq!(problem.undo_values, vec![8]);
    assert_eq!(evaluator.calls, 3);
    assert!(matches!(
        error,
        LnsRunError::PreLnsExecution(
            constraint_solver_core::PreLnsExecutionError::ObjectiveTransaction(transaction)
        ) if matches!(transaction.primary, PreLnsObjectivePrimaryError::TrialCapture { .. })
            && transaction.restore_verification.is_none()
    ));
}

#[test]
fn trial_capture_and_restore_failures_remain_separately_typed() {
    let mut registries = OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(vec![Box::new(ValuesHeuristic {
            id: "seed:a".into(),
            values: vec![8],
        })])
        .unwrap(),
        ProposalRefinerRegistry::new(Vec::new()).unwrap(),
    );
    let mut evaluator = ObjectiveEvaluator {
        calls: 0,
        fail_at: vec![2, 3],
    };
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let error = run_lns_with_decision_and_objective_evidence_and_operators(
        &mut problem,
        &mut NamedSelector::new(Vec::new()),
        &BatchBackend::new(Vec::new()),
        options(&["seed:a"], 1),
        objective_context("run:pre-lns-double-failure"),
        &mut evaluator,
        &mut registries,
        &mut Observer,
    )
    .expect_err("trial and restore captures must fail");

    assert_eq!(problem.focus, 10);
    assert!(matches!(
        error,
        LnsRunError::PreLnsExecution(
            constraint_solver_core::PreLnsExecutionError::ObjectiveTransaction(transaction)
        ) if matches!(transaction.primary, PreLnsObjectivePrimaryError::TrialCapture { .. })
            && matches!(
                transaction.restore_verification,
                Some(constraint_solver_core::ObjectiveRestoreCaptureError::Capture { .. })
            )
    ));
}

#[test]
fn disabled_schedule_entries_and_unused_registrations_do_not_change_visit_identity() {
    fn run(extra_disabled: bool) -> constraint_solver_core::OperatorVisitId {
        let mut entries = vec![PreLnsOperatorScheduleEntry::enabled("seed:a".into(), 1, 1)];
        if extra_disabled {
            entries.insert(0, {
                let mut entry = PreLnsOperatorScheduleEntry::enabled("seed:disabled".into(), 1, 1);
                entry.enabled = false;
                entry
            });
        }
        let configured = LnsOptions {
            pre_lns_operators: PreLnsOperatorScheduleConfig {
                entries,
                max_retained_snapshot_bytes: 0x0010_0000,
            },
            ..LnsOptions::synthetic(31, 0)
        };
        let mut implementations: Vec<Box<dyn PreLnsHeuristic<MultiRepairProblem>>> =
            vec![Box::new(ValuesHeuristic {
                id: "seed:a".into(),
                values: vec![8],
            })];
        if extra_disabled {
            implementations.push(Box::new(ValuesHeuristic {
                id: "seed:unused".into(),
                values: vec![7],
            }));
        }
        let mut registries = OperatorLifecycleRegistries::new(
            PreLnsRegistry::new(implementations).unwrap(),
            ProposalRefinerRegistry::new(Vec::new()).unwrap(),
        );
        let report = run_lns_with_decision_evidence_and_operators(
            &mut MultiRepairProblem::new(10).with_fingerprints(),
            &mut NamedSelector::new(Vec::new()),
            &BatchBackend::new(Vec::new()),
            configured,
            LnsDecisionEvidenceContext::new("run:identity", "config:identity").unwrap(),
            &mut registries,
            &mut Observer,
        )
        .unwrap();
        match &report.pre_lns_selections[0] {
            PreLnsSelectionRecord::Selected { origin, .. } => {
                origin.producing_operator_visit.clone()
            }
            PreLnsSelectionRecord::NoSelection { .. } => panic!("fixture must select"),
        }
    }

    assert_eq!(run(false), run(true));
}
