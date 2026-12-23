// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical native/browser objective-attribution parity fixture.

#![expect(
    clippy::expect_used,
    unreachable_pub,
    reason = "the parity fixture fails loudly and is imported by sibling native/WASM test crates"
)]

use constraint_solver_core::*;
use serde::Serialize;

#[derive(Serialize)]
struct CanonicalFixture {
    contract: ObjectiveObservationContract,
    bindings: Vec<ObjectiveObservationBinding>,
    multi_owner_deltas: Vec<OwnedObjectiveDelta>,
    no_owner_deltas: Vec<OwnedObjectiveDelta>,
    proposal: ProposalProjection,
    restore: RestoreProjection,
    reward: RewardProjection,
    ablation: Vec<LnsAblationOwnedObjectiveDeltaRow>,
    errors: ErrorProjection,
}

#[derive(Serialize)]
struct ProposalProjection {
    identity: LnsProposalDecisionIdentity,
    bindings: Vec<ObjectiveObservationBinding>,
    owned_deltas: Vec<OwnedObjectiveDelta>,
}

#[derive(Serialize)]
struct RestoreProjection {
    transition: SearchableRestoreTransition,
    restored_binding: ObjectiveObservationBinding,
}

#[derive(Serialize)]
struct RewardProjection {
    schema_version: u32,
    reward_class: RewardClass,
    reward_points: RewardPoints,
    selected_proposal: LnsProposalDecisionIdentity,
    owned_deltas: Vec<OwnedObjectiveDelta>,
}

#[derive(Serialize)]
struct ErrorProjection {
    stale_catalog: String,
    changed_subjects: String,
    overflow: String,
    role_rebind: String,
}

/// Returns the exact fixture bytes consumed on native and browser-WASM targets.
pub fn canonical_bytes() -> Vec<u8> {
    serde_json::to_vec(&fixture()).expect("canonical fixture serializes")
}

pub fn ownership_cases_are_present() -> bool {
    let fixture = fixture();
    fixture.no_owner_deltas.is_empty()
        && fixture
            .multi_owner_deltas
            .iter()
            .any(|delta| delta.matched_owners.len() > 1)
}

fn fixture() -> CanonicalFixture {
    let contract = contract();
    let validated = contract.clone().validate().expect("contract");
    let current_score = score(10, 3);
    let candidate_score = score(6, 4);
    let best_score = score(4, 2);
    let current = validated
        .validate_snapshot(&snapshot(&validated, 10, 3, 7, "node:a"), &current_score)
        .expect("current snapshot");
    let candidate = validated
        .validate_snapshot(&snapshot(&validated, 6, 4, 9, "node:a"), &candidate_score)
        .expect("candidate snapshot");
    let best = validated
        .validate_snapshot(&snapshot(&validated, 4, 2, 5, "node:a"), &best_score)
        .expect("best snapshot");
    let selected_action = action("operator:route");
    let multi_owner_deltas =
        compute_owned_objective_deltas(&validated, &current, &candidate, &selected_action)
            .expect("owned delta");
    let no_owner_deltas =
        compute_owned_objective_deltas(&validated, &current, &candidate, &unowned_action())
            .expect("unowned delta");
    let identity = proposal_identity();
    let bindings = vec![
        binding(ObjectiveObservationRole::Current, &current),
        binding(ObjectiveObservationRole::Candidate, &candidate),
        binding(ObjectiveObservationRole::BestSoFar, &best),
    ];
    let restore = RestoreProjection {
        transition: restore_transition(),
        restored_binding: binding(ObjectiveObservationRole::Current, &candidate),
    };
    let reward = RewardProjection {
        schema_version: OPERATOR_REWARD_EVENT_SCHEMA_VERSION,
        reward_class: RewardClass::NewGlobalBest,
        reward_points: RewardPoints::new(8, 3),
        selected_proposal: identity.clone(),
        owned_deltas: multi_owner_deltas.clone(),
    };
    let ablation = multi_owner_deltas
        .iter()
        .map(|delta| LnsAblationOwnedObjectiveDeltaRow {
            run_id: "run:objective-parity".into(),
            proposal: identity.clone(),
            component_id: delta.component_id.clone(),
            delta: delta.delta,
            matched_owners: delta.matched_owners.clone(),
        })
        .collect();
    CanonicalFixture {
        contract,
        bindings: bindings.clone(),
        multi_owner_deltas: multi_owner_deltas.clone(),
        no_owner_deltas,
        proposal: ProposalProjection {
            identity,
            bindings,
            owned_deltas: multi_owner_deltas,
        },
        restore,
        reward,
        ablation,
        errors: errors(&validated, &current, &candidate_score),
    }
}

fn contract() -> ObjectiveObservationContract {
    let hard: ObjectiveComponentId = "hard-overlap".into();
    ObjectiveObservationContract {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        score_schema: schema().identity().clone(),
        components: vec![
            component("diagnostic-bends", ObjectiveParticipation::DiagnosticOnly),
            component(
                "hard-overlap",
                ObjectiveParticipation::ScoreLevel("hard".into()),
            ),
            component(
                "soft-length",
                ObjectiveParticipation::ScoreLevel("soft".into()),
            ),
        ],
        ownership: vec![
            ObjectiveOwnershipDeclaration {
                owner: ObjectiveOwnerKey::CanonicalAction("operator:route".into()),
                component_id: hard.clone(),
            },
            ObjectiveOwnershipDeclaration {
                owner: ObjectiveOwnerKey::DestroyFamily(DestroyOperatorKind::domain(
                    "destroy:route",
                )),
                component_id: hard,
            },
            ObjectiveOwnershipDeclaration {
                owner: ObjectiveOwnerKey::RepairOperator("repair:route".into()),
                component_id: "soft-length".into(),
            },
        ],
    }
}

fn component(id: &str, participation: ObjectiveParticipation) -> ObjectiveComponentDefinition {
    ObjectiveComponentDefinition {
        identity: ObjectiveComponentIdentity {
            id: id.into(),
            semantic_version: ObjectiveSemanticVersion(2),
            semantic_ref: ObjectiveSemanticRef::new(format!("semantics:{id}:v2")),
            numeric_unit: NumericUnit::from("normalized-points"),
        },
        participation,
    }
}

fn schema() -> ScoreSchema {
    ScoreSchema::new("objective-parity", 1, ["hard", "soft"]).expect("schema")
}

fn score(hard: i64, soft: i64) -> EvaluatedScore {
    MultiLevelScore::from_values(schema(), [hard, soft])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible)
}

fn snapshot(
    contract: &ValidatedObjectiveObservationContract,
    hard: i64,
    soft: i64,
    diagnostic: i64,
    subject: &str,
) -> ObjectiveObservationSnapshot {
    ObjectiveObservationSnapshot {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: contract.digest().clone(),
        observations: vec![
            observation("diagnostic-bends", diagnostic, subject),
            observation("hard-overlap", hard, subject),
            observation("soft-length", soft, subject),
        ],
    }
}

fn observation(id: &str, value: i64, subject: &str) -> ObjectiveObservation {
    ObjectiveObservation {
        component_id: id.into(),
        normalized_value: value,
        subjects: vec![ObjectiveSubjectRef {
            kind_id: "diagram-node".into(),
            subject_id: subject.into(),
        }],
    }
}

fn action(operator_id: &str) -> LnsOperatorAction {
    let mut action =
        LnsOperatorAction::new(operator_id, DestroyOperatorKind::domain("destroy:route"));
    action.repair_operator_id = "repair:route".into();
    action
}

fn unowned_action() -> LnsOperatorAction {
    let mut action = LnsOperatorAction::new(
        "operator:unowned",
        DestroyOperatorKind::domain("destroy:unowned"),
    );
    action.repair_operator_id = "repair:unowned".into();
    action
}

fn binding(
    role: ObjectiveObservationRole,
    snapshot: &ValidatedObjectiveObservationSnapshot,
) -> ObjectiveObservationBinding {
    ObjectiveObservationBinding {
        role,
        snapshot: snapshot.snapshot().clone(),
    }
}

fn proposal_identity() -> LnsProposalDecisionIdentity {
    LnsProposalDecisionIdentity::from_origin(
        "run:objective-parity",
        &LnsProposalOriginToken {
            outer_iteration: 2,
            execution: LnsDecisionExecutionContext::Ordinary,
            phase_instance_ordinal: None,
            trajectory_ordinal: None,
            step_decision_ordinal: 0,
            proposal_ordinal: 1,
            candidate_id: "candidate:route".into(),
            assignment_fingerprint: "assignment:route".into(),
            repair_pool_rank: 1,
            neighborhood_candidate_id: "neighborhood:route".into(),
            producing_operator_visit: None,
            domain_evidence: Vec::new(),
        },
    )
}

fn restore_transition() -> SearchableRestoreTransition {
    SearchableRestoreTransition {
        record_ordinal: DecisionRecordOrdinal(9),
        attempt_ordinal: 1,
        kind: SearchableRestoreKind::Archive,
        authority: SearchStateAuthority::LiveCurrent,
        before_visit: visit(3),
        source_visit: Some(visit(1)),
        compensates_attempt_ordinal: None,
        outcome: SearchableRestoreOutcome::Restored,
        result_visit: Some(visit(4)),
    }
}

fn visit(ordinal: u64) -> SearchStateVisitIdentity {
    SearchStateVisitIdentity {
        run_id: "run:objective-parity".into(),
        ordinal: SearchStateVisitId(ordinal),
    }
}

fn errors(
    contract: &ValidatedObjectiveObservationContract,
    current: &ValidatedObjectiveObservationSnapshot,
    candidate_score: &EvaluatedScore,
) -> ErrorProjection {
    let mut stale = contract.contract().clone();
    stale.schema_version += 1;
    let stale_catalog = format!("{:?}", stale.validate().expect_err("stale schema"));
    let changed = contract
        .validate_snapshot(
            &snapshot(contract, 6, 4, 9, "node:changed"),
            candidate_score,
        )
        .expect("changed subjects remain a valid complete ledger");
    let changed_subjects = format!(
        "{:?}",
        compute_owned_objective_deltas(contract, current, &changed, &action("operator:route"))
            .expect_err("subjects changed")
    );
    ErrorProjection {
        stale_catalog,
        changed_subjects,
        overflow: overflow_error(),
        role_rebind: "InvalidObjectiveEvidence(Current,Candidate,BestSoFar required)".into(),
    }
}

fn overflow_error() -> String {
    let mut contract = contract();
    contract.components.truncate(2);
    contract.components[0] = component(
        "diagnostic-bends",
        ObjectiveParticipation::ScoreLevel("hard".into()),
    );
    contract.components[1] = component(
        "hard-overlap",
        ObjectiveParticipation::ScoreLevel("soft".into()),
    );
    contract
        .ownership
        .retain(|owner| owner.component_id == "hard-overlap".into());
    let validated = contract.validate().expect("overflow contract");
    let before_score = score(0, i64::MIN);
    let after_score = score(0, i64::MAX);
    let before = validated
        .validate_snapshot(
            &two_component_snapshot(&validated, 0, i64::MIN),
            &before_score,
        )
        .expect("before");
    let after = validated
        .validate_snapshot(
            &two_component_snapshot(&validated, 0, i64::MAX),
            &after_score,
        )
        .expect("after");
    format!(
        "{:?}",
        compute_owned_objective_deltas(&validated, &before, &after, &action("operator:route"))
            .expect_err("delta overflow")
    )
}

fn two_component_snapshot(
    contract: &ValidatedObjectiveObservationContract,
    hard: i64,
    soft: i64,
) -> ObjectiveObservationSnapshot {
    ObjectiveObservationSnapshot {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: contract.digest().clone(),
        observations: vec![
            observation("diagnostic-bends", hard, "node:a"),
            observation("hard-overlap", soft, "node:a"),
        ],
    }
}
