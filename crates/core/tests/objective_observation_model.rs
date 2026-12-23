// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Objective-observation contract and complete-ledger tests.

#![expect(
    clippy::expect_used,
    reason = "test fixture construction should fail loudly"
)]

use constraint_solver_core::{
    EvaluationStatus, LnsOperatorId, MultiLevelScore, NumericUnit,
    OBJECTIVE_OBSERVATION_SCHEMA_VERSION, ObjectiveComponentDefinition, ObjectiveComponentId,
    ObjectiveComponentIdentity, ObjectiveObservation, ObjectiveObservationContract,
    ObjectiveObservationSnapshot, ObjectiveObservationValidationError, ObjectiveOwnerKey,
    ObjectiveOwnershipDeclaration, ObjectiveParticipation, ObjectiveSemanticRef,
    ObjectiveSemanticVersion, ObjectiveSubjectId, ObjectiveSubjectKindId, ObjectiveSubjectRef,
    ScoreLevelId, ScoreSchema, ScoreSchemaIdentity,
};

fn definition(id: &str, participation: ObjectiveParticipation) -> ObjectiveComponentDefinition {
    ObjectiveComponentDefinition {
        identity: ObjectiveComponentIdentity {
            id: id.into(),
            semantic_version: ObjectiveSemanticVersion(1),
            semantic_ref: ObjectiveSemanticRef::new(format!("semantics:{id}")),
            numeric_unit: NumericUnit::from("points"),
        },
        participation,
    }
}

fn fixture_contract() -> ObjectiveObservationContract {
    ObjectiveObservationContract {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        score_schema: ScoreSchemaIdentity {
            name: "three-level".into(),
            version: 1,
            levels: vec!["hard".into(), "quality".into(), "tie".into()],
        },
        components: vec![
            definition("a", ObjectiveParticipation::ScoreLevel("hard".into())),
            definition("b", ObjectiveParticipation::ScoreLevel("quality".into())),
            definition("c", ObjectiveParticipation::ScoreLevel("tie".into())),
            definition("diagnostic", ObjectiveParticipation::DiagnosticOnly),
        ],
        ownership: vec![ObjectiveOwnershipDeclaration {
            owner: ObjectiveOwnerKey::CanonicalAction(LnsOperatorId::from("action:a")),
            component_id: ObjectiveComponentId::from("b"),
        }],
    }
}

fn observation(id: &str, value: i64) -> ObjectiveObservation {
    ObjectiveObservation {
        component_id: id.into(),
        normalized_value: value,
        subjects: vec![ObjectiveSubjectRef {
            kind_id: ObjectiveSubjectKindId::from("entity"),
            subject_id: ObjectiveSubjectId::new(format!("entity:{id}")),
        }],
    }
}

fn score(name: &str, values: [i64; 3]) -> constraint_solver_core::EvaluatedScore {
    let schema = ScoreSchema::new(name, 1, ["hard", "quality", "tie"]).expect("schema");
    MultiLevelScore::from_values(schema, values)
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible)
}

#[test]
fn validates_complete_three_level_ledger_and_ignores_diagnostic_total() {
    let validated = fixture_contract().validate().expect("contract");
    let snapshot = ObjectiveObservationSnapshot {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: validated.digest().clone(),
        observations: vec![
            observation("a", 1),
            observation("b", 2),
            observation("c", 3),
            observation("diagnostic", 99),
        ],
    };
    let schema = ScoreSchema::new("three-level", 1, ["hard", "quality", "tie"]).expect("schema");
    let score = MultiLevelScore::from_values(schema, [1, 2, 3])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible);

    validated
        .validate_snapshot(&snapshot, &score)
        .expect("ledger");
}

#[test]
fn rejects_stale_snapshot_schema_before_digest_and_ledger_checks() {
    let validated = fixture_contract().validate().expect("contract");
    let snapshot = ObjectiveObservationSnapshot {
        schema_version: 0,
        contract_digest: validated.digest().clone(),
        observations: vec![],
    };
    assert_eq!(
        validated.validate_snapshot(&snapshot, &score("three-level", [0, 0, 0])),
        Err(
            ObjectiveObservationValidationError::UnsupportedSchemaVersion {
                expected: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
                actual: 0,
            }
        )
    );
}

#[test]
fn score_schema_precedes_incomplete_ledger() {
    let validated = fixture_contract().validate().expect("contract");
    let snapshot = ObjectiveObservationSnapshot {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: validated.digest().clone(),
        observations: vec![],
    };
    assert_eq!(
        validated.validate_snapshot(&snapshot, &score("wrong", [0, 0, 0])),
        Err(ObjectiveObservationValidationError::ScoreSchemaMismatch)
    );
}

#[test]
fn unknown_identity_precedes_incomplete_ledger() {
    let validated = fixture_contract().validate().expect("contract");
    let snapshot = ObjectiveObservationSnapshot {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: validated.digest().clone(),
        observations: vec![observation("unknown", 0)],
    };
    assert!(matches!(
        validated.validate_snapshot(&snapshot, &score("three-level", [0, 0, 0])),
        Err(ObjectiveObservationValidationError::UnknownSnapshotComponent { .. })
    ));
}

#[test]
fn duplicate_identity_is_rejected_before_score_comparison() {
    let validated = fixture_contract().validate().expect("contract");
    let snapshot = ObjectiveObservationSnapshot {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: validated.digest().clone(),
        observations: vec![
            observation("a", 0),
            observation("a", 0),
            observation("c", 0),
            observation("diagnostic", 0),
        ],
    };
    assert!(matches!(
        validated.validate_snapshot(&snapshot, &score("three-level", [99, 99, 99])),
        Err(ObjectiveObservationValidationError::DuplicateSnapshotComponent { .. })
    ));
}

#[test]
fn participation_changes_digest_without_renaming_component() {
    let first = fixture_contract().validate().expect("first");
    let mut changed = fixture_contract();
    changed.components[1].participation = ObjectiveParticipation::DiagnosticOnly;
    changed.components.push(definition(
        "e",
        ObjectiveParticipation::ScoreLevel(ScoreLevelId::from("quality")),
    ));
    changed
        .components
        .sort_by(|left, right| left.identity.id.cmp(&right.identity.id));
    let second = changed.validate().expect("changed");

    assert_eq!(
        first.contract().components[1].identity.id,
        second.contract().components[1].identity.id
    );
    assert_ne!(first.digest(), second.digest());
}

#[test]
fn rejects_noncanonical_subjects_before_score_comparison() {
    let validated = fixture_contract().validate().expect("contract");
    let mut item = observation("a", 1);
    item.subjects = vec![
        ObjectiveSubjectRef {
            kind_id: "z".into(),
            subject_id: "1".into(),
        },
        ObjectiveSubjectRef {
            kind_id: "a".into(),
            subject_id: "1".into(),
        },
    ];
    let snapshot = ObjectiveObservationSnapshot {
        schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
        contract_digest: validated.digest().clone(),
        observations: vec![
            item,
            observation("b", 2),
            observation("c", 3),
            observation("diagnostic", 0),
        ],
    };
    let schema = ScoreSchema::new("three-level", 1, ["hard", "quality", "tie"]).expect("schema");
    let score = MultiLevelScore::from_values(schema, [999, 999, 999])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible);
    assert_eq!(
        validated.validate_snapshot(&snapshot, &score),
        Err(ObjectiveObservationValidationError::NonCanonicalSubjectOrder)
    );
}
