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

//! Model builder contract tests.

use std::collections::BTreeSet;

use constraint_solver_core::{
    CandidateRef, ConstraintDecl, EntityId, ModelBuilder, ModelDiagnosticKind, ModelEntityRef,
    ModelIr, ModelSourceId, ObjectiveDecl,
};

fn candidate(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

fn ordered_model(reverse: bool) -> ModelIr {
    let mut builder = ModelBuilder::new("diagram-choice");
    if reverse {
        builder
            .add_bounded_integer("y", 0, 9)
            .add_bounded_integer("x", 0, 9)
            .add_choice_item("label_b", ["right", "left"])
            .add_choice_item("label_a", ["bottom", "top"])
            .add_not_equal("y", "x")
            .add_all_different(["y", "x"])
            .add_forbidden_pair(candidate("label_b", "right"), candidate("label_a", "top"))
            .add_exact_one("label_b")
            .add_exact_one("label_a");
    } else {
        builder
            .add_choice_item("label_a", ["top", "bottom"])
            .add_choice_item("label_b", ["left", "right"])
            .add_bounded_integer("x", 0, 9)
            .add_bounded_integer("y", 0, 9)
            .add_exact_one("label_a")
            .add_exact_one("label_b")
            .add_forbidden_pair(candidate("label_a", "top"), candidate("label_b", "right"))
            .add_all_different(["x", "y"])
            .add_not_equal("x", "y");
    }
    builder
        .add_hard_group("anchor", vec![ConstraintDecl::equals_constant("x", 4)])
        .add_minimize_abs("x", 3, 2, "distance:x", "x distance")
        .add_candidate_cost(
            candidate("label_a", "bottom"),
            "label:bonus",
            1,
            -2,
            "domain-estimated label bonus",
        )
        .add_source("source:x", "x", "x coordinate")
        .add_source("source:label-a", "label_a", "label a")
        .add_output("public:x", "x")
        .add_output("public:label-a", "label_a");
    let Ok(model) = builder.finish() else {
        panic!("expected valid deterministic model");
    };
    model
}

#[test]
fn builder_output_is_deterministic_for_set_like_declarations() {
    let forward = ordered_model(false);
    let reverse = ordered_model(true);

    assert_eq!(forward, reverse);
    assert_eq!(
        forward
            .variables
            .iter()
            .map(|variable| variable.id().clone())
            .collect::<Vec<_>>(),
        vec![EntityId::from("x"), EntityId::from("y")]
    );
    assert_eq!(
        forward.output_map.entries[0].public_id,
        EntityId::from("public:label-a")
    );
}

#[test]
fn builder_preserves_scoped_choice_candidate_source_targets() {
    let mut builder = ModelBuilder::new("scoped-candidate-sources");
    builder
        .add_choice_item("a", ["left", "right"])
        .add_choice_item("b", ["left", "right"])
        .add_source("source:a:left", candidate("a", "left"), "a left")
        .add_source("source:b:left", candidate("b", "left"), "b left");

    let Ok(model) = builder.finish() else {
        panic!("expected scoped candidate source model to validate");
    };

    assert!(model.source_map.entries.iter().any(|entry| {
        entry.source == ModelSourceId::from("source:a:left")
            && entry.target == ModelEntityRef::ChoiceCandidate(candidate("a", "left"))
    }));
    assert!(model.source_map.entries.iter().any(|entry| {
        entry.source == ModelSourceId::from("source:b:left")
            && entry.target == ModelEntityRef::ChoiceCandidate(candidate("b", "left"))
    }));
}

#[test]
fn builder_returns_structured_diagnostics_before_backends_run() {
    let mut builder = ModelBuilder::new("invalid");
    builder
        .add_source("source:missing", "missing", "missing variable source")
        .add_bool_variable("dup")
        .add_bounded_integer("dup", 0, 1)
        .add_enumerated_integer("empty", Vec::new())
        .add_bounded_integer("bad_bounds", 5, 1)
        .add_choice_item("empty_choice", Vec::<&str>::new())
        .add_choice_item("dupe_candidates", ["a", "a"])
        .add_choice_item("scoped", ["left"])
        .add_equals_constant("missing", 0)
        .add_exact_one("missing_choice")
        .add_forbidden_pair(
            candidate("dupe_candidates", "missing"),
            candidate("missing_choice", "c"),
        )
        .add_hard_group("", Vec::new())
        .add_minimize_abs("missing", 0, -1, "negative", "negative")
        .add_source(
            "source:scoped:left",
            candidate("scoped", "left"),
            "scoped left candidate",
        )
        .add_candidate_cost(
            candidate("scoped", "left"),
            "negative-candidate",
            -1,
            1,
            "negative candidate weight",
        )
        .add_candidate_cost(
            candidate("dupe_candidates", "a"),
            "overflow",
            i64::MAX,
            2,
            "overflow",
        )
        .add_objective(ObjectiveDecl::unsupported("unsupported", "quadratic"))
        .add_output("public:missing", "missing_output");

    let Err(error) = builder.finish() else {
        panic!("expected model validation error");
    };
    let kinds = error
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.kind.clone())
        .collect::<BTreeSet<_>>();

    for expected in [
        ModelDiagnosticKind::DuplicateId,
        ModelDiagnosticKind::DuplicateCandidateId,
        ModelDiagnosticKind::EmptyDomain,
        ModelDiagnosticKind::EmptyChoiceItem,
        ModelDiagnosticKind::ImpossibleBounds,
        ModelDiagnosticKind::DanglingVariableReference,
        ModelDiagnosticKind::DanglingChoiceReference,
        ModelDiagnosticKind::DanglingMapReference,
        ModelDiagnosticKind::EmptyHardGroup,
        ModelDiagnosticKind::NegativeObjectiveWeight,
        ModelDiagnosticKind::ObjectiveOverflow,
        ModelDiagnosticKind::UnsupportedObjective,
    ] {
        assert!(kinds.contains(&expected), "missing diagnostic {expected:?}");
    }
    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.entity_ids.contains(&EntityId::from("missing"))
            && diagnostic
                .source_ids
                .contains(&ModelSourceId::from("source:missing"))
    }));
    assert!(error.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind == ModelDiagnosticKind::NegativeObjectiveWeight
            && diagnostic
                .source_ids
                .contains(&ModelSourceId::from("source:scoped:left"))
    }));
}
