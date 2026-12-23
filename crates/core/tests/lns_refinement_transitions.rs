// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Live-frontier transition mutation contracts for proposal refinement.
#![expect(
    clippy::as_conversions,
    clippy::expect_used,
    clippy::missing_assert_message,
    clippy::semicolon_if_nothing_returned,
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

use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};

#[derive(Clone, Copy)]
enum Behavior {
    Shift(i64),
    Converge,
    ZeroOutputRank(u64),
    PolicyDropRank(u64),
}

struct Refiner {
    id: LnsOperatorId,
    behavior: Behavior,
}

struct EvidenceBackend {
    inner: BatchBackend,
    evidence: RepairEvidence,
}

impl RepairBatchBackend for EvidenceBackend {
    fn batch_backend_name(&self) -> &'static str {
        self.inner.batch_backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.inner.batch_capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        self.inner
            .repair_batch(subproblem)
            .with_evidence([self.evidence.clone()])
    }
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
        if matches!(self.behavior, Behavior::ZeroOutputRank(rank) if rank == occurrence.source_pool_rank)
        {
            return Ok(Vec::new());
        }
        if matches!(self.behavior, Behavior::PolicyDropRank(rank) if rank == occurrence.source_pool_rank)
        {
            return Err(ProposalRefinerError::Failed {
                code: "policy-drop".into(),
            });
        }
        context.reserve_draft_attempts(1)?;
        let value = match self.behavior {
            Behavior::Shift(offset) => {
                i64::try_from(occurrence.source_pool_rank).expect("fixture rank") + offset
            }
            Behavior::Converge => 50,
            Behavior::ZeroOutputRank(_) | Behavior::PolicyDropRank(_) => {
                i64::try_from(occurrence.source_pool_rank).expect("fixture rank") + 30
            }
        };
        let mut assignment = CpAssignment::default();
        assignment.insert(EntityId::from(lns_memory_support::FOCUS), value);
        Ok(vec![OperatorCandidateDraft {
            assignment: RepairAssignment::FiniteDomain(assignment),
            source_label: "transition-fixture".into(),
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
fn transition_frontiers_visits_and_dispositions_are_closed() {
    let stream = run(
        "run:transition-mutations",
        &[Behavior::Shift(10), Behavior::Shift(20)],
    );
    stream.validate().expect("canonical transitions");
    assert_eq!(lineage(&stream).layer_transitions.len(), 2);

    mutate_reject(&stream, |event| {
        event.layer_transitions[0].schema_version += 1
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].input_frontier.remove(1);
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].input_frontier.swap(1, 2);
    });
    mutate_reject(&stream, |event| {
        let extra = event.layer_transitions[0].input_frontier[3].clone();
        event.layer_transitions[0].input_frontier.push(extra);
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].output_frontier.remove(1);
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].output_frontier.swap(1, 2);
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[1].input_frontier[0].source_assignment_fingerprint =
            "assignment:transition-mismatch".into();
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].visits.remove(1);
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].visits.swap(1, 2);
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].visits[0].disposition = RefinementVisitDisposition::PassThrough;
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].visits[0].disposition = RefinementVisitDisposition::Drop;
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[0].visits[0].disposition = RefinementVisitDisposition::Rollback;
    });
    mutate_reject(&stream, |event| {
        event.layer_transitions[1].output_frontier.pop();
    });
}

#[test]
fn later_frontier_rejects_alias_losers_and_dropped_inputs() {
    let alias_stream = run(
        "run:transition-alias",
        &[Behavior::Converge, Behavior::Shift(60)],
    );
    alias_stream.validate().expect("canonical alias transition");
    assert_eq!(lineage(&alias_stream).layer_transitions[0].aliases.len(), 3);
    mutate_reject(&alias_stream, |event| {
        event.layer_transitions[0].aliases.remove(0);
    });
    mutate_reject(&alias_stream, |event| {
        event.layer_transitions[0].aliases[0].retained_path =
            event.layer_transitions[0].aliases[1].discarded_path.clone();
    });
    mutate_reject(&alias_stream, |event| {
        let first = &event.layer_transitions[0];
        let alias = &first.aliases[0];
        let root_index = usize::try_from(alias.discarded_path.backend_pool_rank)
            .expect("fixture rank fits an index");
        let root = &first.input_frontier[root_index];
        let loser = PreRefinementCandidateOccurrence {
            source_candidate_id: root.source_candidate_id.clone(),
            source_pool_rank: alias.discarded_path.backend_pool_rank,
            source_assignment_fingerprint: alias.assignment_fingerprint.clone(),
            refinement_path: alias.discarded_path.steps.clone(),
        };
        event.layer_transitions[1].input_frontier.push(loser);
    });

    let consumed_stream = run(
        "run:transition-consumed",
        &[
            Behavior::Shift(10),
            Behavior::Shift(20),
            Behavior::Shift(30),
        ],
    );
    consumed_stream
        .validate()
        .expect("canonical consumed parent");
    mutate_reject(&consumed_stream, |event| {
        let consumed = event.layer_transitions[1].input_frontier[0].clone();
        event.layer_transitions[2]
            .input_frontier
            .insert(0, consumed);
    });

    let policy_drop_stream = run(
        "run:transition-policy-drop",
        &[
            Behavior::Shift(10),
            Behavior::PolicyDropRank(1),
            Behavior::Shift(40),
        ],
    );
    policy_drop_stream
        .validate()
        .expect("canonical policy drop transition");
    mutate_reject(&policy_drop_stream, |event| {
        let dropped = event.layer_transitions[1].input_frontier[1].clone();
        event.layer_transitions[2].input_frontier.insert(1, dropped);
    });

    let zero_output_stream = run(
        "run:transition-zero-output",
        &[
            Behavior::Shift(10),
            Behavior::ZeroOutputRank(1),
            Behavior::Shift(40),
        ],
    );
    zero_output_stream
        .validate()
        .expect("canonical zero-output transition");
    mutate_reject(&zero_output_stream, |event| {
        let dropped = event.layer_transitions[1].input_frontier[1].clone();
        event.layer_transitions[2].input_frontier.insert(1, dropped);
    });
    mutate_reject(&zero_output_stream, |event| {
        event.layer_transitions[1].visits[1].disposition = RefinementVisitDisposition::PassThrough;
    });
}

#[test]
fn refinement_drop_retains_batch_evidence_once() {
    let mut config = LnsSearchConfig::synthetic(41, 1);
    config.proposal_refiners.entries = vec![ProposalRefinementScheduleEntry::enabled(
        "transition:drop-all".into(),
        1,
        1,
    )];
    let validated = config.validate().expect("config");
    let context =
        LnsDecisionEvidenceContext::new("run:transition-drop-all", validated.sha256_hex())
            .expect("context");
    let registry = ProposalRefinerRegistry::new(vec![Box::new(Refiner {
        id: "transition:drop-all".into(),
        behavior: Behavior::ZeroOutputRank(0),
    })
        as Box<dyn ProposalRefiner<MultiRepairProblem>>])
    .expect("registry");
    let mut registries = lns_multi_repair_support::empty_pre_lns_registries(registry);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool"]);
    let evidence = RepairEvidence::domain_label("batch-evidence:refinement-drop");
    let backend = EvidenceBackend {
        inner: BatchBackend::new(vec![(
            "pool",
            vec![CandidateSpec::new("candidate:only", 5, 5)],
        )]),
        evidence: evidence.clone(),
    };

    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &backend,
        validated.into_lns_options().expect("validated options"),
        context,
        &mut registries,
        &mut Observer,
    )
    .expect("refinement-drop run");

    assert_eq!(
        report.iterations[0]
            .backend_evidence
            .iter()
            .filter(|actual| *actual == &evidence)
            .count(),
        1
    );
    assert!(matches!(
        report.iterations[0].repair_status,
        LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::Unsupported { .. },
            ..
        }
    ));
}

fn mutate_reject(
    stream: &LnsDecisionStream,
    mutation: impl FnOnce(&mut ProposalRefinementLineageEvent),
) {
    let mut mutated = stream.clone();
    mutation(lineage_mut(&mut mutated));
    assert!(mutated.validate().is_err());
}

fn run(run_id: &str, behaviors: &[Behavior]) -> LnsDecisionStream {
    let mut config = LnsSearchConfig::synthetic(37, 1);
    config.proposal_refiners.entries = behaviors
        .iter()
        .enumerate()
        .map(|(slot, behavior)| {
            let mut entry =
                ProposalRefinementScheduleEntry::enabled(format!("transition:{slot}").into(), 1, 1);
            if matches!(behavior, Behavior::PolicyDropRank(_)) {
                entry.outcomes.failed = ProposalRefinementOutcomeAction::DropInput;
            }
            entry
        })
        .collect();
    let validated = config.validate().expect("config");
    let context = LnsDecisionEvidenceContext::new(run_id, validated.sha256_hex()).expect("context");
    let refiners = behaviors
        .iter()
        .copied()
        .enumerate()
        .map(|(slot, behavior)| {
            Box::new(Refiner {
                id: format!("transition:{slot}").into(),
                behavior,
            }) as Box<dyn ProposalRefiner<MultiRepairProblem>>
        })
        .collect();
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
    run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &backend,
        validated.into_lns_options().expect("validated options"),
        context,
        &mut registries,
        &mut Observer,
    )
    .expect("run")
    .decision_stream
    .expect("stream")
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
