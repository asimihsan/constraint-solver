// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Online final-identity, no-op evidence, and dead-alias contracts.

#![expect(
    clippy::expect_used,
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

#[derive(Clone, Copy)]
enum Script {
    Identity,
    Mixed,
    Converge,
    Empty,
    RootAware,
    NoopRoots,
}

struct ScriptRefiner {
    id: LnsOperatorId,
    maximum: u64,
    script: Script,
}

impl ProposalRefiner<MultiRepairProblem> for ScriptRefiner {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_outputs_per_input(&self) -> u64 {
        self.maximum
    }

    fn refine(
        &mut self,
        _problem: &MultiRepairProblem,
        occurrence: &PreRefinementCandidateOccurrence,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
        let values = match self.script {
            Script::Identity => &[(5, "noop")][..],
            Script::Mixed => &[(5, "noop"), (4, "changed")][..],
            Script::Converge => &[(4, "converge:0"), (4, "converge:1")][..],
            Script::Empty => &[],
            Script::RootAware if occurrence.source_pool_rank == 0 => &[(5, "root:zero")],
            Script::RootAware => &[(4, "root:one")],
            Script::NoopRoots if occurrence.source_pool_rank == 0 => &[(5, "noop:zero")],
            Script::NoopRoots => &[(6, "noop:one")],
        };
        context.reserve_draft_attempts(u64::try_from(values.len()).map_err(|_error| {
            ProposalRefinerError::Failed {
                code: "fixture-count-overflow".into(),
            }
        })?)?;
        Ok(values
            .iter()
            .map(|(value, subject)| draft(*value, subject))
            .collect())
    }
}

#[derive(Default)]
struct NoopObserver;

impl LnsLifecycleObserver for NoopObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

#[test]
fn all_noop_online_run_preserves_backend_candidate_identity() {
    let stream = run(
        "run:identity",
        vec![entry("refine:identity", 1)],
        vec![refiner("refine:identity", 1, Script::Identity)],
    );
    let lineage = lineage(&stream);
    assert_eq!(lineage.retained.len(), 1);
    assert_eq!(lineage.retained[0].candidate_id.as_str(), "candidate:base");
    assert_eq!(
        lineage.retained[0].path.steps,
        Vec::<constraint_solver_core::RefinementPathStep>::new()
    );
    assert_eq!(
        lineage.nodes,
        Vec::<constraint_solver_core::RefinementOutputNode>::new()
    );
    assert_eq!(
        lineage.aliases,
        Vec::<constraint_solver_core::ConvergentRefinementAlias>::new()
    );
    assert_eq!(proposal_ids(&stream), vec!["candidate:base"]);
    let visit = refinement_visits(&stream)[0];
    assert!(matches!(visit.outcome, OperatorVisitOutcome::UnchangedNoOp));
    assert_eq!(subjects(&visit.domain_evidence), vec!["noop"]);
    assert_eq!(lineage.unchanged_outputs.len(), 1);
    assert_eq!(lineage.unchanged_outputs[0].child_ordinal, 0);
    assert_eq!(
        subjects(&lineage.unchanged_outputs[0].domain_evidence),
        vec!["noop"]
    );
}

#[test]
fn mixed_online_run_preserves_noop_id_and_mints_only_changed_id() {
    let stream = run(
        "run:mixed",
        vec![entry("refine:mixed", 2)],
        vec![refiner("refine:mixed", 2, Script::Mixed)],
    );
    let lineage = lineage(&stream);
    assert_eq!(
        lineage
            .retained
            .iter()
            .map(|item| item.candidate_id.as_str())
            .collect::<Vec<_>>(),
        vec!["candidate:base", "refinement:final:1"]
    );
    assert_eq!(
        lineage.retained[0].path.steps,
        Vec::<constraint_solver_core::RefinementPathStep>::new()
    );
    assert_eq!(lineage.retained[1].path.steps.len(), 1);
    assert_eq!(
        proposal_ids(&stream),
        vec!["candidate:base", "refinement:final:1"]
    );
    let visit = refinement_visits(&stream)[0];
    assert_eq!(
        visit
            .domain_evidence
            .iter()
            .map(|reference| reference.subject_id.as_str())
            .collect::<Vec<_>>(),
        vec!["noop", "changed"]
    );
    assert_eq!(lineage.unchanged_outputs.len(), 1);
    assert_eq!(lineage.unchanged_outputs[0].child_ordinal, 0);
    assert_eq!(lineage.nodes[0].path.steps[0].child_ordinal, 1);
}

#[test]
fn lineage_rejects_out_of_range_root_and_unchanged_output_mutations() {
    let mut pass_through = run(
        "run:identity-mutation",
        vec![entry("refine:identity", 1)],
        vec![refiner("refine:identity", 1, Script::Identity)],
    );
    lineage_mut(&mut pass_through).retained[0]
        .path
        .backend_pool_rank = 1;
    assert!(pass_through.validate().is_err());

    let mut unchanged = run(
        "run:unchanged-mutation",
        vec![entry("refine:identity", 1)],
        vec![refiner("refine:identity", 1, Script::Identity)],
    );
    lineage_mut(&mut unchanged).unchanged_outputs[0].child_ordinal = 1;
    assert!(unchanged.validate().is_err());

    let mut duplicate_child = run(
        "run:duplicate-child",
        vec![entry("refine:mixed", 2)],
        vec![refiner("refine:mixed", 2, Script::Mixed)],
    );
    lineage_mut(&mut duplicate_child).unchanged_outputs[0].child_ordinal = 1;
    assert!(duplicate_child.validate().is_err());

    let mut wrong_parent = run(
        "run:wrong-unchanged-parent",
        vec![entry("refine:identity", 1)],
        vec![refiner("refine:identity", 1, Script::Identity)],
    );
    lineage_mut(&mut wrong_parent).unchanged_outputs[0].parent_assignment_fingerprint =
        "assignment:wrong".into();
    assert!(wrong_parent.validate().is_err());

    let dropped = run(
        "run:dropped-root-coverage",
        vec![entry("refine:empty", 1)],
        vec![refiner("refine:empty", 1, Script::Empty)],
    );
    dropped.validate().expect("dropped root remains covered");
    assert_eq!(
        lineage(&dropped).retained,
        Vec::<constraint_solver_core::RetainedRefinementLineage>::new()
    );

    let mut changed = run(
        "run:changed-rank-mutation",
        vec![entry("refine:mixed", 2)],
        vec![refiner("refine:mixed", 2, Script::Mixed)],
    );
    let lineage = lineage_mut(&mut changed);
    lineage.nodes[0].path.backend_pool_rank = 1;
    lineage.retained[1].path.backend_pool_rank = 1;
    let mut visits = refinement_visits_mut(&mut changed);
    let candidate = match &mut visits[0].parent {
        OperatorVisitParent::ProposalRefinement { candidate, .. } => Some(candidate),
        _ => None,
    }
    .expect("refinement parent");
    candidate.source_pool_rank = 1;
    assert!(changed.validate().is_err());
}

#[test]
fn lineage_rejects_duplicate_or_missing_first_layer_root_occurrences() {
    let make_stream = |run_id| {
        run_with_specs(
            run_id,
            vec![entry("refine:identity", 1)],
            vec![refiner("refine:identity", 1, Script::RootAware)],
            vec![
                CandidateSpec::new("candidate:zero", 5, 5),
                CandidateSpec::new("candidate:one", 6, 6),
            ],
        )
    };
    let mut duplicate = make_stream("run:duplicate-root");
    let mut duplicate_visits = refinement_visits_mut(&mut duplicate);
    let candidate = match &mut duplicate_visits[1].parent {
        OperatorVisitParent::ProposalRefinement { candidate, .. } => Some(candidate),
        _ => None,
    }
    .expect("refinement parent");
    candidate.source_pool_rank = 0;
    drop(duplicate_visits);
    assert!(duplicate.validate().is_err());

    let mut missing = make_stream("run:missing-first-root");
    let mut missing_visits = refinement_visits_mut(&mut missing);
    let schedule_slot = match &mut missing_visits[1].parent {
        OperatorVisitParent::ProposalRefinement { schedule_slot, .. } => Some(schedule_slot),
        _ => None,
    }
    .expect("refinement parent");
    *schedule_slot = 1;
    drop(missing_visits);
    let lineage = lineage_mut(&mut missing);
    lineage.nodes[0].path.steps[0].schedule_slot = 1;
    lineage.retained[1].path.steps[0].schedule_slot = 1;
    assert!(missing.validate().is_err());
}

#[test]
fn lineage_requires_dense_first_layer_visits_without_rollback() {
    let mut stream = run_with_specs(
        "run:dense-first-layer",
        vec![entry("refine:identity", 1)],
        vec![refiner("refine:identity", 1, Script::NoopRoots)],
        vec![
            CandidateSpec::new("candidate:zero", 5, 5),
            CandidateSpec::new("candidate:one", 6, 6),
        ],
    );
    let removed_id = refinement_visits(&stream)[1].id.clone();
    stream.events.retain(
        |event| !matches!(event, LnsDecisionEvent::OperatorVisit(visit) if visit.id == removed_id),
    );
    lineage_mut(&mut stream)
        .unchanged_outputs
        .retain(|output| output.producing_operator_visit != removed_id);
    refinement_stream_support::renumber(&mut stream);
    assert!(stream.validate().is_err());
}

#[test]
fn convergence_winner_consumed_later_becomes_generic_discard_not_alias() {
    let stream = run(
        "run:dead-alias",
        vec![entry("refine:converge", 2), entry("refine:empty", 1)],
        vec![
            refiner("refine:converge", 2, Script::Converge),
            refiner("refine:empty", 1, Script::Empty),
        ],
    );
    let lineage = lineage(&stream);
    assert_eq!(
        lineage.retained,
        Vec::<constraint_solver_core::RetainedRefinementLineage>::new()
    );
    assert_eq!(
        lineage.aliases,
        Vec::<constraint_solver_core::ConvergentRefinementAlias>::new()
    );
    assert_eq!(lineage.nodes.len(), 2);
    assert_eq!(lineage.discarded_paths.len(), 2);
    assert_eq!(proposal_ids(&stream), Vec::<&str>::new());
}

fn run(
    run_id: &str,
    entries: Vec<ProposalRefinementScheduleEntry>,
    refiners: Vec<Box<dyn ProposalRefiner<MultiRepairProblem>>>,
) -> LnsDecisionStream {
    run_with_specs(
        run_id,
        entries,
        refiners,
        vec![CandidateSpec::new("candidate:base", 5, 5)],
    )
}

fn run_with_specs(
    run_id: &str,
    entries: Vec<ProposalRefinementScheduleEntry>,
    refiners: Vec<Box<dyn ProposalRefiner<MultiRepairProblem>>>,
    candidates: Vec<CandidateSpec>,
) -> LnsDecisionStream {
    let mut config = LnsSearchConfig::synthetic(37, 1);
    config.proposal_refiners.entries = entries;
    run_with_config(run_id, config, refiners, candidates)
}

fn run_with_config(
    run_id: &str,
    config: LnsSearchConfig,
    refiners: Vec<Box<dyn ProposalRefiner<MultiRepairProblem>>>,
    candidates: Vec<CandidateSpec>,
) -> LnsDecisionStream {
    let validated = config.validate().expect("config");
    let context = LnsDecisionEvidenceContext::new(run_id, validated.sha256_hex()).expect("context");
    let registry = ProposalRefinerRegistry::new(refiners).expect("registry");
    let mut registries = lns_multi_repair_support::empty_pre_lns_registries(registry);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool"]);
    let backend = BatchBackend::new(vec![("pool", candidates)]);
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
    .expect("run");
    report.decision_stream.expect("stream")
}

fn refiner(id: &str, maximum: u64, script: Script) -> Box<dyn ProposalRefiner<MultiRepairProblem>> {
    Box::new(ScriptRefiner {
        id: id.into(),
        maximum,
        script,
    })
}

fn entry(id: &str, maximum: u64) -> ProposalRefinementScheduleEntry {
    ProposalRefinementScheduleEntry::enabled(id.into(), maximum, maximum)
}

fn draft(value: i64, subject: &str) -> OperatorCandidateDraft {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(lns_memory_support::FOCUS), value);
    OperatorCandidateDraft {
        assignment: RepairAssignment::FiniteDomain(assignment),
        source_label: "refiner:identity".into(),
        domain_evidence: vec![DomainEvidenceRef {
            schema_version: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
            evidence_kind: "fixture.identity".into(),
            evidence_schema_version: 1,
            subject_id: subject.into(),
            payload_digest: DomainEvidenceDigest {
                algorithm: DomainEvidenceDigestAlgorithm::Sha256,
                encoding: DomainEvidenceDigestEncoding::LowerHex,
                value: "0".repeat(64),
            },
            payload_bytes: 1,
            subject_count: 1,
        }],
    }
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

fn subjects(evidence: &[DomainEvidenceRef]) -> Vec<&str> {
    evidence
        .iter()
        .map(|reference| reference.subject_id.as_str())
        .collect()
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

fn refinement_visits_mut(stream: &mut LnsDecisionStream) -> Vec<&mut OperatorVisitEvent> {
    stream
        .events
        .iter_mut()
        .filter_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(visit) if visit.refinement_work.is_some() => {
                Some(visit.as_mut())
            }
            _ => None,
        })
        .collect()
}

fn proposal_ids(stream: &LnsDecisionStream) -> Vec<&str> {
    stream
        .events
        .iter()
        .filter_map(|event| match event {
            LnsDecisionEvent::ProposalDecision(proposal) => {
                Some(proposal.identity.candidate_id.as_str())
            }
            _ => None,
        })
        .collect()
}
