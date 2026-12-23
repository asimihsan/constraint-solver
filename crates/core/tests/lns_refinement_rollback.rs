// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Transactional refinement rollback-boundary evidence contracts.
#![expect(
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::unwrap_in_result,
    clippy::wildcard_enum_match_arm,
    reason = "production-path contract fixtures fail loudly"
)]

use constraint_solver_core::*;

#[expect(dead_code, reason = "shared support provides broader LNS fixtures")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/refinement_stream.rs"]
mod refinement_stream_support;

use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};

struct Refiner {
    id: LnsOperatorId,
    fail_rank: Option<u64>,
}

impl ProposalRefiner<MultiRepairProblem> for Refiner {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_outputs_per_input(&self) -> u64 {
        1
    }

    fn refine(
        &mut self,
        _problem: &MultiRepairProblem,
        occurrence: &PreRefinementCandidateOccurrence,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
        if self.fail_rank == Some(occurrence.source_pool_rank) {
            return Err(ProposalRefinerError::Failed {
                code: "fixture-failure".into(),
            });
        }
        context.reserve_draft_attempts(1)?;
        let mut assignment = CpAssignment::default();
        assignment.insert(
            EntityId::from(lns_memory_support::FOCUS),
            i64::try_from(occurrence.source_pool_rank).expect("fixture rank") + 5,
        );
        Ok(vec![OperatorCandidateDraft {
            assignment: RepairAssignment::FiniteDomain(assignment),
            source_label: "rollback-fixture".into(),
            domain_evidence: Vec::new(),
        }])
    }
}

#[derive(Default)]
struct Observer;

impl LnsLifecycleObserver for Observer {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

#[test]
fn root_zero_and_root_one_rollbacks_publish_exact_prefix_and_suffix() {
    for (rank, processed, expected_next) in [(0, 1, Some(1)), (1, 2, Some(2))] {
        let stream = run(
            &format!("run:rollback:{rank}"),
            vec![entry(
                "rollback",
                ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough,
            )],
            vec![boxed("rollback", Some(rank))],
        );
        stream.validate().expect("genuine rollback stream");
        let boundary = &lineage(&stream).rollback_boundaries[0];
        let transition = &lineage(&stream).layer_transitions[0];
        assert_eq!(transition.rollback.as_ref(), Some(boundary));
        assert_eq!(transition.input_frontier, boundary.layer_inputs);
        assert_eq!(transition.output_frontier, transition.input_frontier);
        assert_eq!(boundary.processed_input_prefix, processed);
        assert_eq!(
            boundary
                .first_uninvoked
                .as_ref()
                .map(|occurrence| occurrence.source_pool_rank),
            expected_next
        );
        assert_eq!(
            refinement_visits(&stream)
                .iter()
                .map(|visit| occurrence(visit).source_pool_rank)
                .collect::<Vec<_>>(),
            (0..processed).collect::<Vec<_>>()
        );

        let mut mutated = stream.clone();
        lineage_mut(&mut mutated).rollback_boundaries[0].processed_input_prefix += 1;
        assert!(mutated.validate().is_err());

        let mut stale = stream.clone();
        lineage_mut(&mut stale).rollback_boundaries[0].schema_version += 1;
        assert!(stale.validate().is_err());

        let mut nested_mismatch = stream.clone();
        lineage_mut(&mut nested_mismatch).layer_transitions[0]
            .rollback
            .as_mut()
            .expect("nested rollback")
            .processed_input_prefix += 1;
        assert!(nested_mismatch.validate().is_err());

        let mut frontier_mismatch = stream.clone();
        lineage_mut(&mut frontier_mismatch).layer_transitions[0]
            .input_frontier
            .pop();
        assert!(frontier_mismatch.validate().is_err());

        let mut disposition_mismatch = stream.clone();
        lineage_mut(&mut disposition_mismatch).layer_transitions[0]
            .visits
            .last_mut()
            .expect("trigger visit")
            .disposition = RefinementVisitDisposition::Drop;
        assert!(disposition_mismatch.validate().is_err());

        let mut false_suffix = stream.clone();
        if let Some(uninvoked) = lineage_mut(&mut false_suffix).rollback_boundaries[0]
            .first_uninvoked
            .as_mut()
        {
            uninvoked.source_assignment_fingerprint = "assignment:false-suffix".into();
            assert!(false_suffix.validate().is_err());
        }

        let mut incompatible = stream.clone();
        let trigger_id = lineage(&incompatible).rollback_boundaries[0]
            .triggering_operator_visit
            .clone();
        let trigger = incompatible
            .events
            .iter_mut()
            .find_map(|event| match event {
                LnsDecisionEvent::OperatorVisit(visit) if visit.id == trigger_id => Some(visit),
                _ => None,
            })
            .expect("trigger visit");
        trigger.outcome = OperatorVisitOutcome::UnchangedNoOp;
        assert!(incompatible.validate().is_err());

        let mut gap = stream;
        if processed == 2 {
            let removed = refinement_visits(&gap)[0].id.clone();
            gap.events.retain(|event| {
                !matches!(event, LnsDecisionEvent::OperatorVisit(visit) if visit.id == removed)
            });
            refinement_stream_support::renumber(&mut gap);
            assert!(gap.validate().is_err());
        }
    }
}

#[test]
fn rollback_markers_are_unique_and_canonically_ordered() {
    let stream = run(
        "run:two-rollbacks",
        vec![
            entry(
                "rollback:a",
                ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough,
            ),
            entry(
                "rollback:b",
                ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough,
            ),
        ],
        vec![boxed("rollback:a", Some(0)), boxed("rollback:b", Some(0))],
    );
    stream.validate().expect("two canonical rollback markers");
    assert_eq!(lineage(&stream).rollback_boundaries.len(), 2);

    let mut duplicate = stream.clone();
    lineage_mut(&mut duplicate).rollback_boundaries[1].schedule_slot = 0;
    assert!(duplicate.validate().is_err());

    let mut reordered = stream;
    lineage_mut(&mut reordered).rollback_boundaries.swap(0, 1);
    assert!(reordered.validate().is_err());
}

#[test]
fn pass_through_failure_does_not_authorize_a_missing_later_visit() {
    let mut stream = run(
        "run:pass-through-gap",
        vec![entry(
            "pass",
            ProposalRefinementOutcomeAction::PassThroughInput,
        )],
        vec![boxed("pass", Some(0))],
    );
    assert_eq!(
        lineage(&stream).rollback_boundaries,
        Vec::<constraint_solver_core::RefinementRollbackBoundary>::new()
    );
    let removed = refinement_visits(&stream)[1].id.clone();
    stream.events.retain(
        |event| !matches!(event, LnsDecisionEvent::OperatorVisit(visit) if visit.id == removed),
    );
    lineage_mut(&mut stream)
        .unchanged_outputs
        .retain(|output| output.producing_operator_visit != removed);
    refinement_stream_support::renumber(&mut stream);
    assert!(stream.validate().is_err());
}

#[test]
fn later_layer_marker_is_audited_without_relaxing_first_layer_coverage() {
    let mut stream = run(
        "run:later-layer",
        vec![
            entry("first", ProposalRefinementOutcomeAction::PassThroughInput),
            entry(
                "rollback",
                ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough,
            ),
        ],
        vec![boxed("first", None), boxed("rollback", Some(1))],
    );
    stream.validate().expect("later rollback marker");
    assert_eq!(lineage(&stream).rollback_boundaries[0].schedule_slot, 1);

    let inputs = lineage(&stream).rollback_boundaries[0].layer_inputs.clone();
    assert!(inputs.len() >= 4);
    let mut skipped_next = stream.clone();
    lineage_mut(&mut skipped_next).rollback_boundaries[0].first_uninvoked = Some(inputs[3].clone());
    assert!(skipped_next.validate().is_err());

    for mutation in ["candidate-id", "path", "fingerprint"] {
        let mut changed = stream.clone();
        let next = lineage_mut(&mut changed).rollback_boundaries[0]
            .first_uninvoked
            .as_mut()
            .expect("uninvoked suffix");
        match mutation {
            "candidate-id" => next.source_candidate_id = "candidate:mutated".into(),
            "path" => next.refinement_path.push(RefinementPathStep {
                schedule_slot: 99,
                visit_ordinal: 0,
                child_ordinal: 0,
            }),
            "fingerprint" => next.source_assignment_fingerprint = "assignment:mutated".into(),
            _ => unreachable!("closed fixture mutation"),
        }
        assert!(changed.validate().is_err());
    }

    let mut reordered_inputs = stream.clone();
    lineage_mut(&mut reordered_inputs).rollback_boundaries[0]
        .layer_inputs
        .swap(1, 2);
    assert!(reordered_inputs.validate().is_err());

    let mut duplicate_input = stream.clone();
    let repeated = lineage(&duplicate_input).rollback_boundaries[0].layer_inputs[1].clone();
    lineage_mut(&mut duplicate_input).rollback_boundaries[0].layer_inputs[2] = repeated;
    assert!(duplicate_input.validate().is_err());

    let mut missing_input = stream.clone();
    lineage_mut(&mut missing_input).rollback_boundaries[0]
        .layer_inputs
        .remove(2);
    assert!(missing_input.validate().is_err());

    let mut extra_input = stream.clone();
    let mut extra = lineage(&extra_input).rollback_boundaries[0]
        .layer_inputs
        .last()
        .expect("last input")
        .clone();
    extra.source_pool_rank += 1;
    lineage_mut(&mut extra_input).rollback_boundaries[0]
        .layer_inputs
        .push(extra);
    assert!(extra_input.validate().is_err());

    let mut prefix_mismatch = stream.clone();
    let wrong_parent = inputs[1].clone();
    let first_visit = prefix_mismatch
        .events
        .iter_mut()
        .find_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(visit)
                if matches!(
                    visit.parent,
                    OperatorVisitParent::ProposalRefinement {
                        schedule_slot: 1,
                        ..
                    }
                ) =>
            {
                Some(visit)
            }
            _ => None,
        })
        .expect("later-layer visit");
    if let OperatorVisitParent::ProposalRefinement { candidate, .. } = &mut first_visit.parent {
        *candidate = wrong_parent;
    }
    assert!(prefix_mismatch.validate().is_err());

    lineage_mut(&mut stream).rollback_boundaries[0].schedule_slot = 0;
    assert!(stream.validate().is_err());
}

fn run(
    run_id: &str,
    entries: Vec<ProposalRefinementScheduleEntry>,
    refiners: Vec<Box<dyn ProposalRefiner<MultiRepairProblem>>>,
) -> LnsDecisionStream {
    let mut config = LnsSearchConfig::synthetic(37, 1);
    config.proposal_refiners.entries = entries;
    let validated = config.validate().expect("config");
    let context = LnsDecisionEvidenceContext::new(run_id, validated.sha256_hex()).expect("context");
    let registry = ProposalRefinerRegistry::new(refiners).expect("registry");
    let mut registries = lns_multi_repair_support::empty_pre_lns_registries(registry);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool"]);
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![
            CandidateSpec::new("candidate:zero", 5, 5),
            CandidateSpec::new("candidate:one", 6, 6),
            CandidateSpec::new("candidate:two", 7, 7),
            CandidateSpec::new("candidate:three", 8, 8),
        ],
    )]);
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &backend,
        validated.into_lns_options().expect("validated options"),
        context,
        &mut registries,
        &mut Observer,
    )
    .expect("run");
    report.decision_stream.expect("stream")
}

fn entry(id: &str, failed: ProposalRefinementOutcomeAction) -> ProposalRefinementScheduleEntry {
    ProposalRefinementScheduleEntry {
        outcomes: ProposalRefinementOutcomePolicy {
            failed,
            ..ProposalRefinementOutcomePolicy::default()
        },
        ..ProposalRefinementScheduleEntry::enabled(id.into(), 1, 1)
    }
}

fn boxed(id: &str, fail_rank: Option<u64>) -> Box<dyn ProposalRefiner<MultiRepairProblem>> {
    Box::new(Refiner {
        id: id.into(),
        fail_rank,
    })
}

fn lineage(stream: &LnsDecisionStream) -> &ProposalRefinementLineageEvent {
    stream
        .events
        .iter()
        .find_map(|event| match event {
            LnsDecisionEvent::ProposalRefinementLineage(lineage) => Some(lineage.as_ref()),
            _ => None,
        })
        .expect("lineage")
}

fn lineage_mut(stream: &mut LnsDecisionStream) -> &mut ProposalRefinementLineageEvent {
    stream
        .events
        .iter_mut()
        .find_map(|event| match event {
            LnsDecisionEvent::ProposalRefinementLineage(lineage) => Some(lineage.as_mut()),
            _ => None,
        })
        .expect("lineage")
}

fn refinement_visits(stream: &LnsDecisionStream) -> Vec<&OperatorVisitEvent> {
    stream
        .events
        .iter()
        .filter_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(visit) if visit.refinement_work.is_some() => {
                Some(visit.as_ref())
            }
            _ => None,
        })
        .collect()
}

fn occurrence(visit: &OperatorVisitEvent) -> &PreRefinementCandidateOccurrence {
    match &visit.parent {
        OperatorVisitParent::ProposalRefinement { candidate, .. } => candidate,
        _ => panic!("refinement parent"),
    }
}
