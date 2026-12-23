// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::panic,
    reason = "Contract tests use explicit panic branches for unexpected setup failures."
)]

//! Model IR contract tests.

use constraint_solver_core::{
    CandidateCostSource, CandidateRef, CandidateTupleCost, ConstraintDecl, EntityId, ModelBuilder,
    ModelDiagnostic, ModelDiagnosticKind, ModelEntityRef, ModelIr, ObjectiveDecl, VariableDecl,
};

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

fn roundtrip_model() -> ModelIr {
    let mut builder = ModelBuilder::new("roundtrip-model");
    builder
        .add_bool_variable("enabled")
        .add_bounded_integer("x", -2, 2)
        .add_enumerated_integer("lane", vec![3, 1, 1])
        .add_choice_item("label", ["left", "right"])
        .add_choice_item("route", ["north", "south"])
        .add_exact_one("label")
        .add_exact_one("route")
        .add_forbidden_pair(candidate("label", "left"), candidate("route", "north"))
        .add_hard_group(
            "enabled-state",
            vec![ConstraintDecl::equals_constant("enabled", 1)],
        )
        .add_minimize_abs("x", 0, 2, "distance:x", "x distance estimate")
        .add_candidate_cost(
            candidate("label", "left"),
            "label:negative-soft",
            1,
            -3,
            "negative soft backend estimate",
        )
        .add_candidate_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([candidate("label", "right"), candidate("route", "south")])
                .feature("label-route:pair-soft")
                .weight(1)
                .value(-2)
                .description("tuple backend estimate")
                .sources([CandidateCostSource::new("fixture:model-ir")])
                .build(),
        )
        .add_source("source:x", "x", "x variable")
        .add_output("public:x", "x");
    let Ok(model) = builder.finish() else {
        panic!("expected valid roundtrip model");
    };
    model
}

#[test]
fn model_ir_serde_roundtrip_preserves_declarations_maps_and_objectives() {
    let model = roundtrip_model();
    let Ok(encoded) = serde_json::to_string(&model) else {
        panic!("expected model to serialize");
    };
    let Ok(decoded) = serde_json::from_str::<ModelIr>(&encoded) else {
        panic!("expected model to deserialize");
    };

    assert_eq!(decoded, model);
    let Ok(()) = decoded.validate() else {
        panic!("expected decoded model to validate");
    };
    assert_eq!(
        decoded
            .variables
            .iter()
            .find_map(|variable| match variable {
                VariableDecl::EnumeratedInteger { id, values } if id == &EntityId::from("lane") => {
                    Some(values.clone())
                }
                VariableDecl::Bool { .. }
                | VariableDecl::BoundedInteger { .. }
                | VariableDecl::EnumeratedInteger { .. } => None,
            }),
        Some(vec![1, 3])
    );
    assert_eq!(decoded.source_map.entries[0].source.as_str(), "source:x");
    assert_eq!(
        decoded.output_map.entries[0].normalized_id,
        ModelEntityRef::from("x")
    );
}

#[test]
fn model_ir_defaults_missing_unary_candidate_cost_sources() {
    let encoded = r#"{
        "name": "legacy-model",
        "variables": [],
        "choice_items": [
            {
                "id": "label",
                "candidates": [
                    { "id": "left" }
                ]
            }
        ],
        "constraints": [
            { "ExactOne": { "item": "label" } }
        ],
        "objective_terms": [
            {
                "CandidateCost": {
                    "candidate": { "item": "label", "candidate": "left" },
                    "feature": "label:legacy-cost",
                    "weight": 1,
                    "value": 2,
                    "description": "legacy unary candidate estimate"
                }
            }
        ],
        "source_map": { "entries": [] },
        "output_map": { "entries": [] },
        "numeric_evidence": []
    }"#;
    let decoded: ModelIr = serde_json::from_str(encoded).expect("legacy model should deserialize");

    let ObjectiveDecl::CandidateCost { sources, .. } = &decoded.objective_terms[0] else {
        panic!("legacy objective should decode as candidate cost");
    };
    assert_eq!(sources.as_slice(), []);
    let Ok(()) = decoded.validate() else {
        panic!("legacy model with defaulted fields should validate");
    };
}

#[test]
fn model_diagnostics_serde_roundtrip_is_stable() {
    let mut builder = ModelBuilder::new("diagnostics");
    builder
        .add_choice_item("item", Vec::<&str>::new())
        .add_objective(ObjectiveDecl::unsupported("custom", "not portable"));

    let Err(error) = builder.finish() else {
        panic!("expected diagnostics");
    };
    let Ok(encoded) = serde_json::to_string(error.diagnostics()) else {
        panic!("expected diagnostics to serialize");
    };
    let Ok(decoded) = serde_json::from_str::<Vec<ModelDiagnostic>>(&encoded) else {
        panic!("expected diagnostics to deserialize");
    };

    assert_eq!(decoded, error.diagnostics());
    assert!(
        decoded
            .iter()
            .any(|diagnostic| { diagnostic.kind == ModelDiagnosticKind::UnsupportedObjective })
    );
}

#[test]
fn model_ir_rejects_duplicate_output_public_ids() {
    let mut builder = ModelBuilder::new("duplicate-output");
    builder
        .add_bool_variable("x")
        .add_bool_variable("y")
        .add_output("public:x", "x")
        .add_output("public:x", "y");

    let Err(error) = builder.finish() else {
        panic!("expected duplicate output diagnostic");
    };

    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::DuplicateId
            && diagnostic
                .message
                .contains("duplicate output public id public:x")
            && diagnostic.entity_ids.contains(&EntityId::from("public:x"))
    }));
}

#[test]
fn model_ir_rejects_objective_overflow() {
    let mut builder = ModelBuilder::new("overflow");
    builder
        .add_bounded_integer("x", i64::MIN, i64::MAX)
        .add_minimize_abs("x", i64::MAX, 1, "distance:overflow", "overflow");

    let Err(error) = builder.finish() else {
        panic!("expected overflow diagnostic");
    };

    assert!(
        error
            .diagnostics()
            .iter()
            .any(|diagnostic| { diagnostic.kind == ModelDiagnosticKind::ObjectiveOverflow })
    );
}

#[test]
fn model_ir_rejects_aggregate_objective_overflow() {
    let mut builder = ModelBuilder::new("aggregate-overflow");
    builder
        .add_bounded_integer("x", 1, 1)
        .add_bounded_integer("y", 1, 1)
        .add_minimize_abs("x", 0, i64::MAX, "distance:x", "max fitting term")
        .add_minimize_abs("y", 0, 1, "distance:y", "aggregate overflow term");

    let Err(error) = builder.finish() else {
        panic!("expected aggregate overflow diagnostic");
    };

    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::ObjectiveOverflow
            && diagnostic
                .message
                .contains("aggregate objective distance:y")
    }));
}

#[test]
fn model_ir_rejects_candidate_cost_subset_overflow_without_negative_cancellation() {
    let mut builder = ModelBuilder::new("candidate-subset-overflow");
    builder
        .add_choice_item("a", ["bonus", "expensive"])
        .add_choice_item("b", ["one"])
        .add_exact_one("a")
        .add_exact_one("b")
        .add_forbidden_pair(candidate("a", "bonus"), candidate("b", "one"))
        .add_candidate_cost(
            candidate("a", "bonus"),
            "a:bonus",
            1,
            -i64::MAX,
            "unselected negative cost cannot mask selected overflow",
        )
        .add_candidate_cost(
            candidate("a", "expensive"),
            "a:expensive",
            1,
            i64::MAX,
            "selected expensive candidate",
        )
        .add_candidate_cost(
            candidate("b", "one"),
            "b:one",
            1,
            1,
            "required selected cost",
        );

    let Err(error) = builder.finish() else {
        panic!("expected candidate subset overflow diagnostic");
    };

    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::ObjectiveOverflow
            && diagnostic.message.contains("aggregate objective b:one")
    }));
}

#[test]
fn model_ir_rejects_candidate_cost_subset_underflow_without_positive_cancellation() {
    let mut builder = ModelBuilder::new("candidate-subset-underflow");
    builder
        .add_choice_item("a", ["penalty", "bonus"])
        .add_choice_item("b", ["one"])
        .add_exact_one("a")
        .add_exact_one("b")
        .add_candidate_cost(
            candidate("a", "penalty"),
            "a:penalty",
            1,
            -i64::MAX,
            "selected penalty candidate",
        )
        .add_candidate_cost(
            candidate("a", "bonus"),
            "a:bonus",
            1,
            i64::MAX,
            "unselected positive cost cannot mask selected underflow",
        )
        .add_candidate_cost(
            candidate("b", "one"),
            "b:one",
            1,
            -2,
            "required selected negative cost",
        );

    let Err(error) = builder.finish() else {
        panic!("expected candidate subset underflow diagnostic");
    };

    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::ObjectiveOverflow
            && diagnostic
                .message
                .contains("aggregate objective b:one underflows")
    }));
}

#[test]
fn model_ir_rejects_invalid_candidate_tuple_costs() {
    let mut builder = ModelBuilder::new("invalid-tuple-costs");
    builder
        .add_choice_item("a", ["one", "two"])
        .add_choice_item("b", ["one"])
        .add_exact_one("a")
        .add_exact_one("b")
        .add_candidate_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([candidate("a", "one"), candidate("b", "one")])
                .feature("pair:duplicate")
                .weight(1)
                .value(1)
                .description("first duplicate pair")
                .sources([CandidateCostSource::new("fixture:pair")])
                .build(),
        )
        .add_candidate_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([candidate("b", "one"), candidate("a", "one")])
                .feature("pair:duplicate")
                .weight(1)
                .value(2)
                .description("second duplicate pair")
                .sources([CandidateCostSource::new("fixture:pair")])
                .build(),
        )
        .add_candidate_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([candidate("a", "one"), candidate("a", "two")])
                .feature("pair:same-item")
                .weight(1)
                .value(1)
                .description("same item pair")
                .sources([CandidateCostSource::new("fixture:pair")])
                .build(),
        )
        .add_candidate_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([candidate("a", "two"), candidate("b", "one")])
                .feature("pair:missing-source")
                .weight(1)
                .value(1)
                .description("missing source pair")
                .sources([])
                .build(),
        );

    let Err(error) = builder.finish() else {
        panic!("expected tuple-cost diagnostics");
    };

    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::DuplicateObjectiveTerm
            && diagnostic.message.contains("pair:duplicate")
    }));
    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::UnsupportedObjective
            && diagnostic.message.contains("same item")
    }));
    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::MissingObjectiveProvenance
            && diagnostic.message.contains("missing-source")
    }));
}

#[test]
fn model_ir_rejects_candidate_tuple_cost_overflow() {
    let mut builder = ModelBuilder::new("tuple-cost-overflow");
    builder
        .add_choice_item("a", ["one"])
        .add_choice_item("b", ["one"])
        .add_exact_one("a")
        .add_exact_one("b")
        .add_candidate_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([candidate("a", "one"), candidate("b", "one")])
                .feature("pair:overflow")
                .weight(2)
                .value(i64::MAX)
                .description("overflowing pair contribution")
                .sources([CandidateCostSource::new("fixture:pair")])
                .build(),
        );

    let Err(error) = builder.finish() else {
        panic!("expected tuple-cost overflow diagnostic");
    };

    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::ObjectiveOverflow
            && diagnostic.message.contains("pair:overflow")
    }));
}
