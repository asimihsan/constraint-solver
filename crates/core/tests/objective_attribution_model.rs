// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact operator-owned objective delta tests.

#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and use dense structural assertions"
)]

use constraint_solver_core::{
    DestroyOperatorKind, EvaluationStatus, LnsOperatorAction, LnsOperatorId, MultiLevelScore,
    NumericUnit, OBJECTIVE_OBSERVATION_SCHEMA_VERSION, ObjectiveAttributionError,
    ObjectiveComponentDefinition, ObjectiveComponentIdentity, ObjectiveObservation,
    ObjectiveObservationContract, ObjectiveObservationSnapshot, ObjectiveOwnerKey,
    ObjectiveOwnershipDeclaration, ObjectiveParticipation, ObjectiveSemanticVersion,
    RepairOperatorId, ScoreSchema, ScoreSchemaIdentity, ValidatedObjectiveObservationSnapshot,
    compute_owned_objective_deltas,
};

fn contract() -> constraint_solver_core::ValidatedObjectiveObservationContract {
    let action = ObjectiveOwnerKey::CanonicalAction(LnsOperatorId::from("action"));
    let repair = ObjectiveOwnerKey::RepairOperator(RepairOperatorId::from("repair"));
    ObjectiveObservationContract {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        score_schema: ScoreSchemaIdentity {
            name: "score".into(),
            version: 1,
            levels: vec!["quality".into()],
        },
        components: ["diagnostic", "owned", "unowned"]
            .into_iter()
            .map(|id| ObjectiveComponentDefinition {
                identity: ObjectiveComponentIdentity {
                    id: id.into(),
                    semantic_version: ObjectiveSemanticVersion(1),
                    semantic_ref: format!("semantics:{id}").as_str().into(),
                    numeric_unit: NumericUnit::from("points"),
                },
                participation: if id == "diagnostic" {
                    ObjectiveParticipation::DiagnosticOnly
                } else {
                    ObjectiveParticipation::ScoreLevel("quality".into())
                },
            })
            .collect(),
        ownership: vec![
            ObjectiveOwnershipDeclaration {
                owner: action,
                component_id: "owned".into(),
            },
            ObjectiveOwnershipDeclaration {
                owner: repair,
                component_id: "owned".into(),
            },
        ],
    }
    .validate()
    .expect("contract")
}

fn snapshot(
    contract: &constraint_solver_core::ValidatedObjectiveObservationContract,
    values: [i64; 3],
) -> ValidatedObjectiveObservationSnapshot {
    let snapshot = ObjectiveObservationSnapshot {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: contract.digest().clone(),
        observations: ["diagnostic", "owned", "unowned"]
            .into_iter()
            .zip(values)
            .map(|(id, normalized_value)| ObjectiveObservation {
                component_id: id.into(),
                normalized_value,
                subjects: vec![],
            })
            .collect(),
    };
    let schema = ScoreSchema::new("score", 1, ["quality"]).expect("schema");
    let total = i128::from(values[1]) + i128::from(values[2]);
    let score = MultiLevelScore::from_values(
        schema,
        [i64::try_from(total).expect("fixture score must fit")],
    )
    .expect("score")
    .evaluated(EvaluationStatus::ModelFeasible);
    contract
        .validate_snapshot(&snapshot, &score)
        .expect("validated snapshot")
}

fn action() -> LnsOperatorAction {
    let mut action = LnsOperatorAction::new("action", DestroyOperatorKind::domain("destroy"));
    action.repair_operator_id = RepairOperatorId::from("repair");
    action
}

#[test]
fn computes_one_delta_with_all_matching_owners_and_omits_unowned_movement() {
    let contract = contract();
    let owners = vec![
        ObjectiveOwnerKey::CanonicalAction(LnsOperatorId::from("action")),
        ObjectiveOwnerKey::RepairOperator(RepairOperatorId::from("repair")),
    ];
    let deltas = compute_owned_objective_deltas(
        &contract,
        &snapshot(&contract, [1, 10, 20]),
        &snapshot(&contract, [2, 7, 99]),
        &action(),
    )
    .expect("deltas");
    assert_eq!(deltas.len(), 1);
    assert_eq!(deltas[0].delta, -3);
    assert_eq!(deltas[0].matched_owners, owners);
}

#[test]
fn reports_checked_subtraction_overflow() {
    let contract = contract();
    let error = compute_owned_objective_deltas(
        &contract,
        &snapshot(&contract, [0, i64::MIN, 0]),
        &snapshot(&contract, [0, i64::MAX, 0]),
        &action(),
    )
    .expect_err("overflow");
    assert!(matches!(
        error,
        ObjectiveAttributionError::DeltaOverflow { .. }
    ));
}

#[test]
fn exact_action_projection_cannot_credit_another_action() {
    let contract = contract();
    let other = LnsOperatorAction::new("other", DestroyOperatorKind::domain("other-destroy"));
    let deltas = compute_owned_objective_deltas(
        &contract,
        &snapshot(&contract, [1, 10, 20]),
        &snapshot(&contract, [2, 7, 99]),
        &other,
    )
    .expect("deltas");
    assert_eq!(
        deltas,
        Vec::<constraint_solver_core::OwnedObjectiveDelta>::new()
    );
}
