// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection tuple-cost contract tests.

use constraint_solver_core::{
    CandidateCost, CandidateCostSource, CandidateRef, CandidateSelectionBackend as _,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateSelectionReport, CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CandidateTupleCost, CpSolveBudget, EntityId, SmallCandidateSelectionBackend,
    ValidatedCandidateModel, candidate_selection::backend_index::CandidateSelectionIndex,
};

fn solve_candidate(
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
) -> CandidateSelectionReport {
    SmallCandidateSelectionBackend
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(
                    ValidatedCandidateModel::new(problem).unwrap_or_else(|_| std::process::abort()),
                )
                .budget(budget)
                .build(),
        )
        .into_report()
}

fn candidate(id: &str) -> CandidateSelectionCandidate {
    CandidateSelectionCandidate::new(id)
}

fn item(id: &str, candidates: Vec<CandidateSelectionCandidate>) -> CandidateSelectionItem {
    CandidateSelectionItem::new(id, candidates)
}

fn reference(item: &str, candidate: &str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

fn source(label: &str) -> CandidateCostSource {
    CandidateCostSource::new(label)
}

#[test]
fn candidate_selection_tuple_cost_can_express_non_unary_preference() {
    let problem = CandidateSelectionProblem::new("tuple-cost-preference")
        .with_item(item(
            "placement",
            vec![candidate("left"), candidate("right")],
        ))
        .with_item(item(
            "route",
            vec![candidate("direct"), candidate("detour")],
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    reference("placement", "right"),
                    reference("route", "detour"),
                ])
                .feature("layout:coherent-compound")
                .weight(1)
                .value(-7)
                .description("prefer the coherent placement/route tuple")
                .sources([source("fixture:tuple-surrogate")])
                .build(),
        );

    let report = solve_candidate(&problem, CpSolveBudget::assignment_limit(16));
    let assignment = report.assignment().expect("expected tuple-cost solution");
    let score = report.score().expect("expected tuple-cost score");

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(assignment.get("placement"), Some(&EntityId::from("right")));
    assert_eq!(assignment.get("route"), Some(&EntityId::from("detour")));
    assert_eq!(score.values(), [0, -7]);
    assert_eq!(score.terms()[0].key.as_str(), "layout:coherent-compound");
    assert_eq!(
        problem.tuple_costs[0].sources,
        vec![source("fixture:tuple-surrogate")]
    );
}

#[test]
fn candidate_selection_arity_three_tuple_cost_can_express_sparse_factor() {
    let problem = CandidateSelectionProblem::new("arity-three-tuple-cost")
        .with_item(item("a", vec![candidate("off"), candidate("on")]))
        .with_item(item("b", vec![candidate("off"), candidate("on")]))
        .with_item(item("c", vec![candidate("off"), candidate("on")]))
        .with_cost(CandidateCost::new(
            reference("a", "on"),
            "unary:a:on",
            1,
            1,
            "small unary cost",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    reference("a", "on"),
                    reference("b", "on"),
                    reference("c", "on"),
                ])
                .feature("tuple:a-b-c:on")
                .weight(1)
                .value(-9)
                .description("prefer all three decisions together")
                .sources([source("fixture:arity-three")])
                .build(),
        );

    let report = solve_candidate(&problem, CpSolveBudget::assignment_limit(16));
    let assignment = report.assignment().expect("expected tuple-cost solution");
    let score = report.score().expect("expected tuple-cost score");

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(assignment.get("a"), Some(&EntityId::from("on")));
    assert_eq!(assignment.get("b"), Some(&EntityId::from("on")));
    assert_eq!(assignment.get("c"), Some(&EntityId::from("on")));
    assert_eq!(score.values(), [0, -8]);
}

#[test]
fn candidate_selection_tuple_costs_roundtrip_and_keep_deterministic_term_order() {
    let problem = CandidateSelectionProblem::new("tuple-cost-roundtrip")
        .with_item(item("a", vec![candidate("x"), candidate("y")]))
        .with_item(item("b", vec![candidate("x"), candidate("y")]))
        .with_cost(CandidateCost::new(
            reference("a", "x"),
            "unary:a:x",
            1,
            2,
            "unary first",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "x"), reference("b", "y")])
                .feature("tuple:a:x-b:y")
                .weight(1)
                .value(3)
                .description("tuple second")
                .sources([source("fixture:roundtrip")])
                .build(),
        );
    let encoded = serde_json::to_string(&problem).expect("problem should serialize");
    let decoded: CandidateSelectionProblem =
        serde_json::from_str(&encoded).expect("problem should deserialize");
    let index = CandidateSelectionIndex::new(&decoded).expect("decoded problem should validate");
    let selected = vec![
        index
            .candidate_key(&reference("a", "x"))
            .expect("expected a:x"),
        index
            .candidate_key(&reference("b", "y"))
            .expect("expected b:y"),
    ];

    let Ok(score) = index.score_candidate_keys(&selected) else {
        panic!("decoded candidate score should validate");
    };
    let term_keys = score
        .terms()
        .iter()
        .map(|term| term.key.clone())
        .collect::<Vec<_>>();

    assert_eq!(decoded, problem);
    assert_eq!(term_keys[0].as_str(), "unary:a:x");
    assert_eq!(term_keys[1].as_str(), "tuple:a:x-b:y");
    assert_eq!(index.stats().tuple_cost_count, 1);
}

#[test]
fn candidate_selection_defaults_missing_optional_cost_fields() {
    let encoded = r#"{
        "name": "legacy-candidate-selection",
        "items": [
            {
                "id": "a",
                "candidates": [
                    { "id": "one" }
                ]
            }
        ],
        "conflicts": [],
        "costs": [
            {
                "candidate": { "item": "a", "candidate": "one" },
                "feature": "legacy-cost",
                "weight": 1,
                "value": 2,
                "description": "legacy unary cost"
            }
        ]
    }"#;
    let decoded: CandidateSelectionProblem =
        serde_json::from_str(encoded).expect("legacy problem should deserialize");

    assert_eq!(decoded.costs.len(), 1);
    assert_eq!(
        decoded.costs[0].sources,
        Vec::<constraint_solver_core::CandidateCostSource>::new()
    );
    assert_eq!(
        decoded.tuple_costs,
        Vec::<constraint_solver_core::CandidateTupleCost>::new()
    );
    let Ok(()) = decoded.validate() else {
        panic!("legacy problem with defaulted fields should validate");
    };
}

#[test]
fn candidate_selection_rejects_unary_tuple_costs() {
    let unary_tuple_cost = CandidateSelectionProblem::new("unary-tuple-cost")
        .with_item(item("a", vec![candidate("one")]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "one")])
                .feature("unary-tuple-cost")
                .weight(1)
                .value(1)
                .description("invalid unary tuple cost")
                .sources([source("fixture:invalid")])
                .build(),
        );

    assert_unsupported(unary_tuple_cost, "fewer than two");
}

#[test]
fn candidate_selection_rejects_missing_tuple_cost_refs() {
    let missing_tuple_cost = CandidateSelectionProblem::new("missing-tuple-cost")
        .with_item(item("a", vec![candidate("one")]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "one"), reference("missing", "one")])
                .feature("missing-tuple-cost")
                .weight(1)
                .value(1)
                .description("missing tuple cost")
                .sources([source("fixture:invalid")])
                .build(),
        );

    assert_unsupported(missing_tuple_cost, "missing");
}

#[test]
fn candidate_selection_supports_negative_tuple_cost_weight() {
    let negative_tuple_cost = CandidateSelectionProblem::new("negative-tuple-cost")
        .with_item(item("a", vec![candidate("one")]))
        .with_item(item("b", vec![candidate("one")]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "one"), reference("b", "one")])
                .feature("negative-tuple-cost")
                .weight(-1)
                .value(1)
                .description("negative tuple cost")
                .sources([source("fixture:negative-weight")])
                .build(),
        );

    let report = solve_candidate(&negative_tuple_cost, CpSolveBudget::assignment_limit(1));
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.score().expect("negative tuple score").values(),
        [0, -1]
    );
}

#[test]
fn candidate_selection_rejects_missing_tuple_cost_source() {
    let missing_tuple_source = CandidateSelectionProblem::new("missing-tuple-source")
        .with_item(item("a", vec![candidate("one")]))
        .with_item(item("b", vec![candidate("one")]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "one"), reference("b", "one")])
                .feature("missing-tuple-source")
                .weight(1)
                .value(1)
                .description("missing tuple source")
                .sources([])
                .build(),
        );

    assert_unsupported(missing_tuple_source, "provenance");
}

#[test]
fn candidate_selection_rejects_duplicate_tuple_costs() {
    let duplicate_tuple_cost = CandidateSelectionProblem::new("duplicate-tuple-cost")
        .with_item(item("a", vec![candidate("one")]))
        .with_item(item("b", vec![candidate("one")]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "one"), reference("b", "one")])
                .feature("duplicate-tuple-cost")
                .weight(1)
                .value(1)
                .description("first duplicate")
                .sources([source("fixture:invalid")])
                .build(),
        )
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("b", "one"), reference("a", "one")])
                .feature("duplicate-tuple-cost")
                .weight(1)
                .value(2)
                .description("second duplicate")
                .sources([source("fixture:invalid")])
                .build(),
        );

    assert_unsupported(duplicate_tuple_cost, "duplicate tuple cost");
}

#[test]
fn candidate_selection_rejects_same_item_tuple_costs() {
    let same_item_tuple_cost = CandidateSelectionProblem::new("same-item-tuple-cost")
        .with_item(item("a", vec![candidate("one"), candidate("two")]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "one"), reference("a", "two")])
                .feature("same-item-tuple-cost")
                .weight(1)
                .value(1)
                .description("same item tuple cost")
                .sources([source("fixture:invalid")])
                .build(),
        );

    assert_unsupported(same_item_tuple_cost, "same item");
}

#[test]
fn candidate_selection_rejects_overflowing_tuple_costs() {
    let overflowing_tuple_cost = CandidateSelectionProblem::new("overflowing-tuple-cost")
        .with_item(item("a", vec![candidate("one")]))
        .with_item(item("b", vec![candidate("one")]))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([reference("a", "one"), reference("b", "one")])
                .feature("overflowing-tuple-cost")
                .weight(2)
                .value(i64::MAX)
                .description("overflowing tuple cost")
                .sources([source("fixture:invalid")])
                .build(),
        );

    assert_unsupported(overflowing_tuple_cost, "overflows");
}

fn assert_unsupported(problem: CandidateSelectionProblem, expected_reason: &str) {
    let Err(error) = ValidatedCandidateModel::new(&problem) else {
        std::process::abort();
    };
    assert!(
        error.to_string().contains(expected_reason),
        "validation cause should contain {expected_reason}: {error}"
    );
}
