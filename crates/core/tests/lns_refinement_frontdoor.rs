// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Native refinement front-door and empty-schedule compatibility contracts.

#![expect(
    clippy::expect_used,
    clippy::wildcard_enum_match_arm,
    reason = "contract fixtures fail loudly at the exact invalid construction boundary"
)]

use constraint_solver_core::{
    CpAssignment, EntityId, LnsDecisionEvent, LnsDecisionEvidenceContext, LnsDecisionStreamError,
    LnsLifecycleEvent, LnsLifecycleObserver, LnsOperatorId, LnsOptions, LnsRunError,
    LnsSearchConfig, OperatorCandidateDraft, OperatorLifecycleKind, OperatorLifecycleRegistries,
    OperatorWorkContext, PreLnsOperatorScheduleConfig, PreLnsOperatorScheduleEntry, PreLnsRegistry,
    PreRefinementCandidateOccurrence, ProposalRefinementScheduleConfig,
    ProposalRefinementScheduleEntry, ProposalRefiner, ProposalRefinerError,
    ProposalRefinerRegistry, RepairAssignment, SourceLabel, run_lns,
    run_lns_with_decision_evidence, run_lns_with_decision_evidence_and_operators,
};

#[expect(dead_code, reason = "shared support provides broader LNS fixtures")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;

use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};

struct FixedRefiner {
    id: LnsOperatorId,
}

impl ProposalRefiner<MultiRepairProblem> for FixedRefiner {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_outputs_per_input(&self) -> u64 {
        1
    }

    fn refine(
        &mut self,
        _problem: &MultiRepairProblem,
        _occurrence: &PreRefinementCandidateOccurrence,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
        context.reserve_draft_attempts(1)?;
        let mut assignment = CpAssignment::default();
        assignment.insert(EntityId::from(lns_memory_support::FOCUS), 0);
        Ok(vec![OperatorCandidateDraft {
            assignment: RepairAssignment::FiniteDomain(assignment),
            source_label: SourceLabel::from("refiner:fixed"),
            domain_evidence: Vec::new(),
        }])
    }
}

#[derive(Default)]
struct NoopObserver;

impl LnsLifecycleObserver for NoopObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

fn registries(
    refinement: ProposalRefinerRegistry<MultiRepairProblem>,
) -> OperatorLifecycleRegistries<MultiRepairProblem> {
    OperatorLifecycleRegistries::new(
        PreLnsRegistry::new(Vec::new()).expect("empty pre-LNS registry"),
        refinement,
    )
}

#[test]
fn enabled_roles_require_caller_owned_decision_context_before_mutation() {
    let entry = PreLnsOperatorScheduleEntry::enabled(LnsOperatorId::from("seed:a"), 1, 1);
    let options = LnsOptions {
        pre_lns_operators: PreLnsOperatorScheduleConfig {
            entries: vec![entry],
            max_retained_snapshot_bytes: 0x0010_0000,
        },
        ..LnsOptions::synthetic(7, 0)
    };
    let backend = BatchBackend::new(Vec::new());
    let mut ordinary_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut ordinary_selector = NamedSelector::new(Vec::new());
    assert_eq!(
        run_lns(
            &mut ordinary_problem,
            &mut ordinary_selector,
            &backend,
            options.clone(),
        ),
        Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: OperatorLifecycleKind::PreLns,
        })
    );
    assert_eq!(ordinary_problem.focus, 10);

    let mut evidenced_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut evidenced_selector = NamedSelector::new(Vec::new());
    let mut observer = NoopObserver;
    let result = run_lns_with_decision_evidence(
        &mut evidenced_problem,
        &mut evidenced_selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:search", "config:search").expect("fixture setup"),
        &mut observer,
    );
    assert_eq!(evidenced_problem.focus, 10);
    assert_eq!(
        result,
        Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: OperatorLifecycleKind::PreLns,
        })
    );
}

#[test]
fn enabled_refinement_requires_registry_before_capacity_or_mutation() {
    let options = LnsOptions {
        proposal_refiners: ProposalRefinementScheduleConfig {
            entries: vec![ProposalRefinementScheduleEntry::enabled(
                LnsOperatorId::from("refine:a"),
                1,
                1,
            )],
        },
        ..LnsOptions::synthetic(7, 0)
    };
    let backend = BatchBackend::new(Vec::new());
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(Vec::new());
    let mut observer = NoopObserver;
    assert_eq!(
        run_lns_with_decision_evidence(
            &mut problem,
            &mut selector,
            &backend,
            options,
            LnsDecisionEvidenceContext::new("run:budget", "config:budget").expect("fixture setup"),
            &mut observer,
        ),
        Err(LnsRunError::OperatorRegistryRequired {
            lifecycle: OperatorLifecycleKind::Refinement,
        })
    );
    assert_eq!(problem.focus, 10);
}

#[test]
fn refiner_frontdoor_emits_valid_lineage_and_rejects_structural_mutations() {
    let mut configured = LnsSearchConfig::synthetic(17, 1);
    configured.proposal_refiners.entries = vec![ProposalRefinementScheduleEntry::enabled(
        LnsOperatorId::from("refine:fixed"),
        1,
        1,
    )];
    let validated = configured.validate().expect("refinement config validates");
    let context = LnsDecisionEvidenceContext::new("run:refined", validated.sha256_hex())
        .expect("fixture setup");
    let registry = ProposalRefinerRegistry::new(vec![Box::new(FixedRefiner {
        id: LnsOperatorId::from("refine:fixed"),
    })])
    .expect("registry");
    let mut registries = registries(registry);
    let backend = fixture_backend();
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool"]);
    let mut observer = NoopObserver;
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &backend,
        validated.into_lns_options().expect("validated options"),
        context,
        &mut registries,
        &mut observer,
    )
    .expect("refined evidence run");
    let stream = report.decision_stream.expect("stream");
    stream.validate().expect("lineage validates");

    let mut stale = stream.clone();
    lineage_mut(&mut stale).schema_version -= 1;
    assert_eq!(
        stale.validate(),
        Err(LnsDecisionStreamError::InvalidRefinementLineage)
    );

    let mut missing = stream;
    lineage_mut(&mut missing).nodes.clear();
    assert_eq!(
        missing.validate(),
        Err(LnsDecisionStreamError::InvalidRefinementLineage)
    );
}

#[test]
fn empty_schedule_registry_frontdoor_is_exact_behavioral_identity() {
    let empty = LnsSearchConfig::synthetic(23, 2)
        .validate()
        .expect("fixture setup");
    let context =
        LnsDecisionEvidenceContext::new("run:empty", empty.sha256_hex()).expect("fixture setup");
    let options = empty.clone().into_lns_options().expect("validated options");
    let backend = BatchBackend::new(vec![
        ("pool", vec![CandidateSpec::new("candidate:0", 5, 0)]),
        ("pool-2", vec![CandidateSpec::new("candidate:1", 4, 0)]),
    ]);
    let mut plain_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut plain_selector = NamedSelector::new(vec!["pool", "pool-2"]);
    let mut plain_observer = NoopObserver;
    let plain = run_lns_with_decision_evidence(
        &mut plain_problem,
        &mut plain_selector,
        &backend,
        options,
        context.clone(),
        &mut plain_observer,
    )
    .expect("plain run");

    let empty_registry = ProposalRefinerRegistry::new(Vec::new()).expect("fixture setup");
    let mut registries = registries(empty_registry);
    let mut registry_problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut registry_selector = NamedSelector::new(vec!["pool", "pool-2"]);
    let mut registry_observer = NoopObserver;
    let through_registry = run_lns_with_decision_evidence_and_operators(
        &mut registry_problem,
        &mut registry_selector,
        &backend,
        empty.into_lns_options().expect("validated options"),
        context,
        &mut registries,
        &mut registry_observer,
    )
    .expect("empty registry run");
    assert_eq!(plain, through_registry);
    assert_eq!(plain_problem.focus, registry_problem.focus);
    assert_eq!(
        plain_problem.applied_values,
        registry_problem.applied_values
    );
    assert_eq!(plain_problem.undo_values, registry_problem.undo_values);
    assert_eq!(
        plain_problem.domain_observation_calls(),
        registry_problem.domain_observation_calls()
    );
}

#[test]
fn draft_meter_resets_for_each_iteration_batch() {
    let mut configured = LnsSearchConfig::synthetic(29, 2);
    configured.proposal_refiners.entries = vec![ProposalRefinementScheduleEntry::enabled(
        LnsOperatorId::from("refine:fixed"),
        1,
        1,
    )];
    let validated = configured.validate().expect("fixture setup");
    let context = LnsDecisionEvidenceContext::new("run:two-batches", validated.sha256_hex())
        .expect("fixture setup");
    let registry = ProposalRefinerRegistry::new(vec![Box::new(FixedRefiner {
        id: LnsOperatorId::from("refine:fixed"),
    })])
    .expect("fixture setup");
    let mut registries = registries(registry);
    let backend = BatchBackend::new(vec![
        ("pool", vec![CandidateSpec::new("candidate:0", 5, 0)]),
        ("pool-2", vec![CandidateSpec::new("candidate:1", 4, 0)]),
    ]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool", "pool-2"]);
    let mut observer = NoopObserver;
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &backend,
        validated.into_lns_options().expect("validated options"),
        context,
        &mut registries,
        &mut observer,
    )
    .expect("two refinement batches");
    let work = report
        .decision_stream
        .expect("stream")
        .events
        .into_iter()
        .filter_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(visit) => visit.refinement_work,
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(work.len(), 2);
    assert_ne!(
        work[0].draft_attempts.reset_identity,
        work[1].draft_attempts.reset_identity
    );
    assert!(work.iter().all(|item| {
        item.draft_attempts.maximum == 1
            && item.draft_attempts.reserved == 1
            && item.draft_attempts.returned == 1
    }));
}

fn fixture_backend() -> BatchBackend {
    BatchBackend::new(vec![(
        "pool",
        vec![CandidateSpec::new("candidate:base", 5, 0)],
    )])
}

fn lineage_mut(
    stream: &mut constraint_solver_core::LnsDecisionStream,
) -> &mut constraint_solver_core::ProposalRefinementLineageEvent {
    stream
        .events
        .iter_mut()
        .find_map(|event| match event {
            LnsDecisionEvent::ProposalRefinementLineage(lineage) => Some(lineage),
            _ => None,
        })
        .expect("lineage event")
}
