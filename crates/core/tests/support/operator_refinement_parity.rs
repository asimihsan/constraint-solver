// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical production-path proposal-refinement fixture shared by native and browser WASM.

#![expect(
    clippy::expect_used,
    unreachable_pub,
    reason = "shared cross-target fixture fails loudly and exposes sibling-test helpers"
)]

use std::fmt::Write as _;

use constraint_solver_core::*;
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::lns_multi_repair_support::{
    BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector,
};

#[derive(Serialize)]
struct CanonicalFixture {
    ordinary: LnsDecisionStream,
    exploration: LnsDecisionStream,
    objective: LnsDecisionStream,
    ordinary_final_focus: i64,
    exploration_final_focus: i64,
    objective_final_focus: i64,
}

struct BranchingRefiner {
    id: LnsOperatorId,
}

impl ProposalRefiner<MultiRepairProblem> for BranchingRefiner {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_outputs_per_input(&self) -> u64 {
        2
    }

    fn refine(
        &mut self,
        _problem: &MultiRepairProblem,
        _occurrence: &PreRefinementCandidateOccurrence,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
        context.reserve_draft_attempts(2)?;
        let _draw = context.rng().next_u64();
        Ok(vec![draft(6, "branch:0"), draft(5, "branch:1")])
    }
}

struct ConvergingRefiner {
    id: LnsOperatorId,
}

impl ProposalRefiner<MultiRepairProblem> for ConvergingRefiner {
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
        context.reserve_draft_attempts(1)?;
        let child = occurrence
            .refinement_path
            .last()
            .map_or(0, |step| step.child_ordinal);
        Ok(vec![draft(4, &format!("converge:{child}"))])
    }
}

#[derive(Default)]
struct NoopObserver;

impl LnsLifecycleObserver for NoopObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

struct ObjectiveEvaluator;

impl ObjectiveStateEvaluator<MultiRepairProblem> for ObjectiveEvaluator {
    fn evaluate(
        &mut self,
        problem: &MultiRepairProblem,
        contract: &ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError> {
        let hard = problem.focus.abs();
        Ok(EvaluatedObjectiveState {
            score: score(hard),
            snapshot: ObjectiveObservationSnapshot {
                schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
                contract_digest: contract.digest().clone(),
                observations: vec![
                    ObjectiveObservation {
                        component_id: "hard".into(),
                        normalized_value: hard,
                        subjects: Vec::new(),
                    },
                    ObjectiveObservation {
                        component_id: "soft".into(),
                        normalized_value: 0,
                        subjects: Vec::new(),
                    },
                ],
            },
        })
    }
}

/// Returns exact production fixture bytes on the current target.
pub fn canonical_bytes() -> Vec<u8> {
    serde_json::to_vec(&fixture()).expect("canonical fixture serializes")
}

/// Returns one valid rich ordinary stream for mutation testing.
pub fn ordinary_stream() -> LnsDecisionStream {
    run_score_only("run:refinement-ordinary", false).0
}

/// The passive model reads full-width indices even on the wasm32 producer.
pub fn assert_portable_origins() {
    let stream = ordinary_stream();
    let origin = stream
        .archive_actions()
        .find_map(|event| event.action.entry_originating_proposal.as_ref())
        .expect("a refinement result reached the archive");
    let neighborhood = stream
        .operator_visits()
        .find(|visit| matches!(visit.id.parent, OperatorVisitParentId::Neighborhood { .. }))
        .expect("the archive result started at a real neighborhood visit");

    for index in [u64::from(u32::MAX), u64::from(u32::MAX) + 1, u64::MAX] {
        let mut archive = serde_json::to_value(origin).expect("archive origin JSON");
        let parent = &mut archive["producing_operator_visit"]["parent"];
        assert_eq!(parent["kind"], "proposal-refinement", "real archive parent");
        assert_eq!(
            parent["candidate"]["refinement_path"]
                .as_array()
                .map(Vec::len),
            Some(1),
            "the real archive proposal includes an earlier refinement step"
        );
        parent["schedule_slot"] = index.into();
        parent["candidate"]["refinement_path"][0]["schedule_slot"] = index.into();
        let decoded_origin: constraint_solver_model::LnsProposalOriginToken =
            serde_json::from_value(archive.clone()).expect("portable nested archive origin");
        assert_eq!(
            serde_json::to_value(decoded_origin).expect("portable archive origin JSON"),
            archive,
            "both refinement slots must survive a round trip at {index}"
        );

        let mut visit = serde_json::to_value(&neighborhood.id).expect("neighborhood visit JSON");
        visit["parent"]["occurrence"]["record_index"] = index.into();
        let identity: constraint_solver_model::OperatorVisitId =
            serde_json::from_value(visit.clone()).expect("portable neighborhood identity");
        assert_eq!(
            serde_json::to_value(identity).expect("portable neighborhood identity JSON"),
            visit,
            "the portfolio record index must survive a round trip at {index}"
        );
    }

    let mut config =
        serde_json::to_value(LnsSearchConfig::synthetic(1, 1)).expect("current configuration JSON");
    let value = LNS_CONFIG_COMMON_USIZE_MAX + 1;
    config["evidence"]["max_final_violations"] = value.into();
    let decoded: LnsSearchConfig =
        serde_json::from_value(config).expect("portable evidence policy decodes");
    assert_eq!(
        decoded.evidence.max_final_violations, value,
        "the decoded policy preserves the requested limit"
    );
    assert_eq!(
        decoded.validate(),
        Err(LnsSearchConfigError::PlatformCountOutOfRange {
            field: "evidence.max-final-violations",
            actual: value,
            maximum: LNS_CONFIG_COMMON_USIZE_MAX,
        }),
        "runtime admission enforces the same limit on both targets"
    );
}

/// Confirms all three production orchestration paths executed refinement.
pub fn production_paths_are_present() -> bool {
    let fixture = fixture();
    has_context(&fixture.ordinary, LnsDecisionExecutionContext::Ordinary)
        && has_context(
            &fixture.exploration,
            LnsDecisionExecutionContext::Exploration(LnsExplorationPhaseKind::Startup),
        )
        && matches!(
            fixture.objective.objective_observation,
            ObjectiveObservationCapture::Enabled { .. }
        )
        && [&fixture.ordinary, &fixture.exploration, &fixture.objective]
            .iter()
            .all(|stream| rich_lineage(stream))
}

fn fixture() -> CanonicalFixture {
    let (ordinary, ordinary_final_focus) = run_score_only("run:refinement-ordinary", false);
    let (exploration, exploration_final_focus) = run_score_only("run:refinement-exploration", true);
    let (objective, objective_final_focus) = run_objective();
    CanonicalFixture {
        ordinary,
        exploration,
        objective,
        ordinary_final_focus,
        exploration_final_focus,
        objective_final_focus,
    }
}

fn run_score_only(run_id: &str, exploration: bool) -> (LnsDecisionStream, i64) {
    let validated = validated_config(exploration);
    let context = LnsDecisionEvidenceContext::new(run_id, validated.sha256_hex()).expect("context");
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool"]);
    let backend = backend();
    let registry = registry();
    let mut registries = crate::lns_multi_repair_support::empty_pre_lns_registries(registry);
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
    .expect("production refinement run");
    let stream = report.decision_stream.expect("decision stream");
    stream.validate().expect("valid stream");
    (stream, problem.focus)
}

fn run_objective() -> (LnsDecisionStream, i64) {
    let validated = validated_config(false);
    let context =
        LnsDecisionEvidenceContext::new("run:refinement-objective", validated.sha256_hex())
            .expect("context")
            .with_objective_observation_contract(objective_contract())
            .expect("objective contract");
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool"]);
    let backend = backend();
    let registry = registry();
    let mut registries = crate::lns_multi_repair_support::empty_pre_lns_registries(registry);
    let mut evaluator = ObjectiveEvaluator;
    let mut observer = NoopObserver;
    let report = run_lns_with_decision_and_objective_evidence_and_operators(
        &mut problem,
        &mut selector,
        &backend,
        validated.into_lns_options().expect("validated options"),
        context,
        &mut evaluator,
        &mut registries,
        &mut observer,
    )
    .expect("objective refinement run");
    let stream = report.decision_stream.expect("decision stream");
    stream.validate().expect("valid objective stream");
    (stream, problem.focus)
}

fn validated_config(exploration: bool) -> ValidatedLnsSearchConfig {
    let mut config = LnsSearchConfig::synthetic(97, 1);
    if exploration {
        config.neighborhood.phase_exploration = LnsExplorationConfig::disabled()
            .with_startup_iterations(1)
            .with_max_sequence_depth(1)
            .with_operator_repeat_attempts(1);
    }
    config.proposal_refiners.entries = vec![
        ProposalRefinementScheduleEntry::enabled("refine:branch".into(), 2, 2),
        ProposalRefinementScheduleEntry::enabled("refine:converge".into(), 1, 1),
    ];
    config.validate().expect("canonical config")
}

fn registry() -> ProposalRefinerRegistry<MultiRepairProblem> {
    ProposalRefinerRegistry::new(vec![
        Box::new(BranchingRefiner {
            id: "refine:branch".into(),
        }),
        Box::new(ConvergingRefiner {
            id: "refine:converge".into(),
        }),
    ])
    .expect("registry")
}

fn backend() -> BatchBackend {
    BatchBackend::new(vec![(
        "pool",
        vec![CandidateSpec::new("candidate:base", 8, 8)],
    )])
}

fn draft(value: i64, subject: &str) -> OperatorCandidateDraft {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from(crate::lns_memory_support::FOCUS), value);
    OperatorCandidateDraft {
        assignment: RepairAssignment::FiniteDomain(assignment),
        source_label: SourceLabel::from("refiner:parity"),
        domain_evidence: vec![evidence(subject)],
    }
}

fn evidence(subject: &str) -> DomainEvidenceRef {
    let digest = Sha256::digest(subject.as_bytes());
    DomainEvidenceRef {
        schema_version: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
        evidence_kind: "fixture.refinement".into(),
        evidence_schema_version: 1,
        subject_id: subject.into(),
        payload_digest: DomainEvidenceDigest {
            algorithm: DomainEvidenceDigestAlgorithm::Sha256,
            encoding: DomainEvidenceDigestEncoding::LowerHex,
            value: hex_digest(&digest),
        },
        payload_bytes: u64::try_from(subject.len()).expect("small subject"),
        subject_count: 1,
    }
}

fn objective_contract() -> ObjectiveObservationContract {
    ObjectiveObservationContract {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        score_schema: score(0).score.schema().identity().clone(),
        components: ["hard", "soft"]
            .into_iter()
            .map(|id| ObjectiveComponentDefinition {
                identity: ObjectiveComponentIdentity {
                    id: id.into(),
                    semantic_version: ObjectiveSemanticVersion(1),
                    semantic_ref: ObjectiveSemanticRef::new(format!("fixture:{id}:v1")),
                    numeric_unit: NumericUnit::from("points"),
                },
                participation: ObjectiveParticipation::ScoreLevel(id.into()),
            })
            .collect(),
        ownership: Vec::new(),
    }
}

fn score(hard: i64) -> EvaluatedScore {
    MultiLevelScore::from_values(
        ScoreSchema::new(
            "constraint-solver:test-normalized-score",
            1,
            ["hard", "soft"],
        )
        .expect("schema"),
        [hard, 0],
    )
    .expect("score")
    .evaluated(EvaluationStatus::ModelFeasible)
}

fn has_context(stream: &LnsDecisionStream, expected: LnsDecisionExecutionContext) -> bool {
    stream.events.iter().any(|event| matches!(
        event,
        LnsDecisionEvent::ProposalDecision(proposal) if proposal.identity.step.execution == expected
    ))
}

fn rich_lineage(stream: &LnsDecisionStream) -> bool {
    stream.events.iter().any(|event| matches!(
        event,
        LnsDecisionEvent::ProposalRefinementLineage(lineage)
            if lineage.nodes.len() >= 4 && lineage.retained.len() == 1 && !lineage.aliases.is_empty()
    ))
}

fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().fold(
        String::with_capacity(bytes.len() * 2),
        |mut output, byte| {
            write!(&mut output, "{byte:02x}").expect("writing to String is infallible");
            output
        },
    )
}
