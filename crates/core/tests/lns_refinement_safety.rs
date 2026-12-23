// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Stale-source and insertion-stable refinement work identity contracts.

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

use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};

struct FixedRefiner {
    id: LnsOperatorId,
    values: Vec<i64>,
}

impl ProposalRefiner<MultiRepairProblem> for FixedRefiner {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_outputs_per_input(&self) -> u64 {
        u64::try_from(self.values.len()).expect("fixture length")
    }

    fn refine(
        &mut self,
        _problem: &MultiRepairProblem,
        _occurrence: &PreRefinementCandidateOccurrence,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
        context.reserve_draft_attempts(self.max_outputs_per_input())?;
        Ok(self
            .values
            .iter()
            .enumerate()
            .map(|(ordinal, value)| draft(*value, ordinal))
            .collect())
    }
}

#[derive(Default)]
struct NoopObserver;

impl LnsLifecycleObserver for NoopObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

#[test]
fn changed_refinement_descendant_inherits_stale_source_fingerprint() {
    let (problem, report) = run(
        "run:stale-child",
        vec![entry("refine:mixed", true, 2)],
        vec![5, 4],
        CandidateSpec::new("candidate:stale", 5, 5).with_fingerprint("focus:stale"),
    );
    let proposals = report
        .decision_stream
        .as_ref()
        .expect("stream")
        .proposal_decisions()
        .collect::<Vec<_>>();

    assert_eq!(proposals.len(), 2);
    assert!(
        proposals
            .iter()
            .all(|proposal| proposal.disposition == LnsProposalDisposition::Stale)
    );
    assert!(
        problem.applied_values.is_empty(),
        "neither unchanged nor changed descendants from a stale parent may reach domain apply"
    );
}

#[test]
fn inserting_disabled_schedule_entry_preserves_target_refiner_work_identity() {
    let (_, baseline) = run(
        "run:stable-rng",
        vec![entry("refine:target", true, 1)],
        vec![5],
        CandidateSpec::new("candidate:base", 5, 5),
    );
    let (_, shifted) = run(
        "run:stable-rng",
        vec![
            entry("refine:padding", false, 1),
            entry("refine:target", true, 1),
        ],
        vec![5],
        CandidateSpec::new("candidate:base", 5, 5),
    );
    let baseline_work = refinement_work(&baseline);
    let shifted_work = refinement_work(&shifted);

    assert_eq!(baseline_work.rng.stream_id, shifted_work.rng.stream_id);
    assert_eq!(
        baseline_work.draft_attempts.reset_identity,
        shifted_work.draft_attempts.reset_identity
    );
}

fn run(
    run_id: &str,
    entries: Vec<ProposalRefinementScheduleEntry>,
    values: Vec<i64>,
    candidate: CandidateSpec,
) -> (MultiRepairProblem, LnsReport) {
    let mut config = LnsSearchConfig::synthetic(37, 1);
    config.proposal_refiners.entries = entries;
    let target_id = config
        .proposal_refiners
        .entries
        .iter()
        .find(|entry| entry.enabled)
        .expect("enabled target")
        .operator_id
        .clone();
    let validated = config.validate().expect("config");
    let context = LnsDecisionEvidenceContext::new(run_id, validated.sha256_hex()).expect("context");
    let registry = ProposalRefinerRegistry::new(vec![Box::new(FixedRefiner {
        id: target_id,
        values,
    })])
    .expect("registry");
    let mut registries = lns_multi_repair_support::empty_pre_lns_registries(registry);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool"]);
    let backend = BatchBackend::new(vec![("pool", vec![candidate])]);
    let report = run_lns_with_decision_evidence_and_operators(
        &mut problem,
        &mut selector,
        &backend,
        validated.into_lns_options().expect("validated options"),
        context,
        &mut registries,
        &mut NoopObserver,
    )
    .expect("run");
    (problem, report)
}

fn entry(id: &str, enabled: bool, maximum: u64) -> ProposalRefinementScheduleEntry {
    let mut entry = ProposalRefinementScheduleEntry::enabled(id.into(), maximum, maximum);
    entry.enabled = enabled;
    entry
}

fn draft(value: i64, ordinal: usize) -> OperatorCandidateDraft {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(lns_memory_support::FOCUS), value);
    OperatorCandidateDraft {
        assignment: RepairAssignment::FiniteDomain(assignment),
        source_label: "refiner:safety".into(),
        domain_evidence: vec![DomainEvidenceRef {
            schema_version: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
            evidence_kind: "fixture.safety".into(),
            evidence_schema_version: 1,
            subject_id: format!("child:{ordinal}"),
            payload_digest: DomainEvidenceDigest {
                algorithm: DomainEvidenceDigestAlgorithm::Sha256,
                encoding: DomainEvidenceDigestEncoding::LowerHex,
                value: format!("{ordinal:064x}"),
            },
            payload_bytes: 1,
            subject_count: 1,
        }],
    }
}

fn refinement_work(report: &LnsReport) -> &OperatorWorkEvidence {
    report
        .decision_stream
        .as_ref()
        .expect("stream")
        .events
        .iter()
        .find_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(visit) => visit.refinement_work.as_ref(),
            _ => None,
        })
        .expect("refinement work")
}
