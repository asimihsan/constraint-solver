// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive declared pre-LNS outcome-policy contracts.

#![expect(
    clippy::expect_used,
    reason = "contract fixtures fail at exact boundaries"
)]

use constraint_solver_core::*;

#[expect(dead_code, reason = "shared support provides broader fixture behavior")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;

use lns_memory_support::FOCUS;
use lns_multi_repair_support::{BatchBackend, MultiRepairProblem, NamedSelector};

#[derive(Clone, Copy)]
enum Behavior {
    Unsupported,
    Exhausted,
    Failed,
    Value(i64),
}

struct ScriptedHeuristic {
    id: LnsOperatorId,
    behavior: Behavior,
}

impl PreLnsHeuristic<MultiRepairProblem> for ScriptedHeuristic {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_drafts_per_visit(&self) -> u64 {
        1
    }

    fn propose(
        &mut self,
        _problem: &MultiRepairProblem,
        _scope: &PreLnsAssignmentScope,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, PreLnsHeuristicError> {
        match self.behavior {
            Behavior::Unsupported => Err(PreLnsHeuristicError::Unsupported {
                code: "fixture-unsupported".to_owned(),
            }),
            Behavior::Exhausted => {
                context.reserve_draft_attempts(2)?;
                Ok(Vec::new())
            }
            Behavior::Failed => Err(PreLnsHeuristicError::Failed {
                code: "fixture-failed".to_owned(),
            }),
            Behavior::Value(value) => {
                context.reserve_draft_attempts(1)?;
                let mut assignment = CpAssignment::default();
                assignment.insert(EntityId::from(FOCUS), value);
                Ok(vec![OperatorCandidateDraft {
                    assignment: RepairAssignment::FiniteDomain(assignment),
                    source_label: SourceLabel::from("pre-lns:outcome"),
                    domain_evidence: Vec::new(),
                }])
            }
        }
    }
}

#[derive(Default)]
struct RecordingObserver {
    canonical: Vec<LnsDecisionEvent>,
}

impl LnsLifecycleObserver for RecordingObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}

    fn on_canonical_decision_event(&mut self, event: &LnsDecisionEvent) {
        self.canonical.push(event.clone());
    }
}

fn options(ids: &[&str]) -> LnsOptions {
    let mut options = LnsOptions::synthetic(91, 0);
    options.pre_lns_operators = PreLnsOperatorScheduleConfig {
        entries: ids
            .iter()
            .map(|id| PreLnsOperatorScheduleEntry::enabled((*id).into(), 1, 1))
            .collect(),
        max_retained_snapshot_bytes: 0x0010_0000,
    };
    options
}

fn registries(entries: &[(&str, Behavior)]) -> OperatorLifecycleRegistries<MultiRepairProblem> {
    OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(
            entries
                .iter()
                .map(
                    |(id, behavior)| -> Box<dyn PreLnsHeuristic<MultiRepairProblem>> {
                        Box::new(ScriptedHeuristic {
                            id: (*id).into(),
                            behavior: *behavior,
                        })
                    },
                )
                .collect(),
        )
        .expect("valid registry"),
        ProposalRefinerRegistry::new(Vec::new()).expect("empty refinement registry"),
    )
}

#[test]
fn unsupported_and_work_exhausted_continue_with_typed_incomplete_evidence() {
    let ids = ["seed:unsupported", "seed:exhausted", "seed:value"];
    let mut registries = registries(&[
        (ids[0], Behavior::Unsupported),
        (ids[1], Behavior::Exhausted),
        (ids[2], Behavior::Value(4)),
    ]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut NamedSelector::new(Vec::new()),
        &BatchBackend::new(Vec::new()),
        options(&ids),
        LnsDecisionEvidenceContext::new("run:outcomes", "config:outcomes").expect("context"),
        &mut registries,
        &mut RecordingObserver::default(),
    )
    .expect("continuation policies preserve a coherent seed");

    assert_eq!(problem.focus, 4);
    assert!(matches!(
        report.pre_lns_selections.as_slice(),
        [
            PreLnsSelectionRecord::NoSelection {
                reason: PreLnsNoSelectionReason::Incomplete,
                ..
            },
            PreLnsSelectionRecord::NoSelection {
                reason: PreLnsNoSelectionReason::Incomplete,
                ..
            },
            PreLnsSelectionRecord::Selected { .. }
        ]
    ));
    let outcomes = report
        .decision_stream
        .as_ref()
        .expect("stream")
        .operator_visits()
        .map(|visit| &visit.outcome)
        .collect::<Vec<_>>();
    assert!(matches!(
        outcomes[0],
        OperatorVisitOutcome::Unsupported { .. }
    ));
    assert!(matches!(
        outcomes[1],
        OperatorVisitOutcome::DeterministicWorkExhausted { .. }
    ));
    assert!(matches!(
        outcomes[2],
        OperatorVisitOutcome::CandidatesRealized { proposal_count: 1 }
    ));
}

#[test]
fn declared_failure_terminates_after_publishing_typed_incomplete_visit() {
    let mut registries = registries(&[("seed:failed", Behavior::Failed)]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut observer = RecordingObserver::default();
    let error = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut NamedSelector::new(Vec::new()),
        &BatchBackend::new(Vec::new()),
        options(&["seed:failed"]),
        LnsDecisionEvidenceContext::new("run:failed", "config:failed").expect("context"),
        &mut registries,
        &mut observer,
    )
    .expect_err("default failed policy terminates");

    assert!(matches!(
        error,
        LnsRunError::PreLnsExecution(PreLnsExecutionError::Terminated { .. })
    ));
    assert_eq!(problem.focus, 10);
    assert!(observer.canonical.windows(2).any(|records| matches!(
        records,
        [
            LnsDecisionEvent::OperatorVisit(visit),
            LnsDecisionEvent::PreLnsSelectionTransition(selection)
        ] if matches!(visit.outcome, OperatorVisitOutcome::Failed { .. })
            && matches!(selection.selection, PreLnsSelectionRecord::NoSelection {
                reason: PreLnsNoSelectionReason::Incomplete,
                ..
            })
    )));
}
