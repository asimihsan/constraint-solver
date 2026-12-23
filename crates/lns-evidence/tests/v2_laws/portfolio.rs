// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;
use constraint_solver_lns_evidence::SelectedOperatorEvidence;

fn selected(portfolio: &[&str], ordinal: u32, draws: u128) -> SelectedOperatorEvidence {
    let mut rng = DeterministicRng::from_evidence(&evidence().start().rng)
        .expect("fixture start RNG is reconstructible")
        .fork("portfolio-selection");
    while rng.evidence().draws < draws {
        let _: bool = rng.next_bool();
    }
    SelectedOperatorEvidence {
        ordinal,
        operator: portfolio[usize::try_from(ordinal).expect("test ordinal fits usize")].to_owned(),
        portfolio: portfolio.iter().map(|name| (*name).to_owned()).collect(),
        selection_rng: (portfolio.len() > 1).then(|| rng.evidence()),
    }
}

fn with_selected(selected: SelectedOperatorEvidence) -> Result<Evidence, ValidationError> {
    let fixture = evidence();
    let mut transactions = fixture.transactions().to_vec();
    transactions[0].selected_operator = Some(selected);
    Evidence::try_new(
        fixture.start().clone(),
        transactions,
        fixture.terminal().clone(),
    )
}

#[test]
fn selected_operator_roundtrips_with_readable_portfolio_and_child_rng() {
    let record = with_selected(selected(&["route", "repair"], 1, 1))
        .expect("declared selection is structurally valid");
    let wire = serde_json::to_vec(&record).expect("serializes");
    let mut deserializer = serde_json::Deserializer::from_slice(&wire);
    let decoded = Evidence::deserialize_with_work(&mut deserializer, &StructuralPolicy)
        .expect("wire decodes")
        .expect("work validates");
    assert_eq!(decoded, record);
}

#[test]
fn selected_operator_rejects_ordinal_name_stream_and_draw_mutants() {
    let mut wrong_ordinal = selected(&["route", "repair"], 1, 1);
    wrong_ordinal.ordinal = 2;
    assert_eq!(
        with_selected(wrong_ordinal),
        Err(ValidationError::SelectedOperatorOrdinal {
            ordinal: 2,
            operator_count: 2,
        })
    );

    let mut wrong_name = selected(&["route", "repair"], 1, 1);
    wrong_name.operator = "route".to_owned();
    assert_eq!(
        with_selected(wrong_name),
        Err(ValidationError::SelectedOperatorName {
            expected: "repair".to_owned(),
            observed: "route".to_owned(),
        })
    );

    let mut wrong_stream = selected(&["route", "repair"], 1, 1);
    wrong_stream.selection_rng = Some(rng_at(1));
    assert_eq!(
        with_selected(wrong_stream),
        Err(ValidationError::SelectedOperatorRngStream)
    );

    let mut wrong_label = selected(&["route", "repair"], 1, 1);
    let mut mislabeled = DeterministicRng::from_evidence(&evidence().start().rng)
        .expect("fixture start RNG")
        .fork("operator-selection");
    let _: bool = mislabeled.next_bool();
    wrong_label.selection_rng = Some(mislabeled.evidence());
    assert_eq!(
        with_selected(wrong_label),
        Err(ValidationError::SelectedOperatorRngStream)
    );

    let mut wrong_draw = selected(&["route", "repair"], 1, 0);
    wrong_draw.selection_rng = Some(
        DeterministicRng::from_evidence(&evidence().start().rng)
            .expect("fixture start RNG")
            .fork("portfolio-selection")
            .evidence(),
    );
    assert_eq!(
        with_selected(wrong_draw),
        Err(ValidationError::SelectedOperatorRngDraw {
            previous: 0,
            observed: 0,
        })
    );
}

#[test]
fn selected_operator_rejects_declaration_and_singleton_rng_mutants() {
    let fixture = evidence();
    let mut transactions = fixture.transactions().to_vec();
    transactions[0].selected_operator = Some(selected(&["route", "repair"], 0, 1));
    transactions[1].selected_operator = Some(selected(&["route", "alternate"], 1, 2));
    assert_eq!(
        Evidence::try_new(
            fixture.start().clone(),
            transactions,
            fixture.terminal().clone(),
        ),
        Err(ValidationError::SelectedPortfolioMismatch)
    );

    let mut singleton_with_rng = selected(&["route"], 0, 0);
    singleton_with_rng.selection_rng = Some(rng_at(0));
    assert_eq!(
        with_selected(singleton_with_rng),
        Err(ValidationError::SelectedOperatorRngPresence)
    );
}

#[test]
fn analysis_keeps_direct_and_portfolio_coverage_distinct() {
    let direct = constraint_solver_lns_evidence::analyze_run(&evidence())
        .expect("direct evidence validates");
    assert_eq!(
        direct.portfolio().coverage,
        constraint_solver_lns_evidence::PortfolioCoverage::NoAttribution
    );
    assert_eq!(direct.portfolio().declared, None);
    assert_eq!(direct.portfolio().unattributed_transactions, 3);

    let portfolio = with_selected(selected(&["route", "repair"], 1, 1))
        .expect("portfolio attribution validates");
    let analyzed = constraint_solver_lns_evidence::analyze_run(&portfolio)
        .expect("portfolio evidence validates");
    assert_eq!(
        analyzed.portfolio().coverage,
        constraint_solver_lns_evidence::PortfolioCoverage::DeclaredPortfolio
    );
    assert_eq!(
        analyzed.portfolio().declared.as_ref(),
        Some(&vec!["route".to_owned(), "repair".to_owned()])
    );
    assert_eq!(analyzed.portfolio().operators.len(), 2);
    assert_eq!(analyzed.portfolio().operators[1].selected, 1);
}

#[test]
fn selected_operator_rejects_empty_and_duplicate_names() {
    let mut empty_portfolio = selected(&["route", "repair"], 0, 1);
    empty_portfolio.portfolio.clear();
    assert_eq!(
        with_selected(empty_portfolio),
        Err(ValidationError::SelectedPortfolioEmpty)
    );

    let mut empty_name_selection = selected(&["route", "repair"], 0, 1);
    empty_name_selection.portfolio[1].clear();
    assert_eq!(
        with_selected(empty_name_selection),
        Err(ValidationError::SelectedOperatorNameEmpty { ordinal: 1 })
    );

    let mut duplicate_selection = selected(&["route", "repair"], 0, 1);
    duplicate_selection.portfolio[1] = "route".to_owned();
    assert_eq!(
        with_selected(duplicate_selection),
        Err(ValidationError::SelectedPortfolioDuplicateName {
            name: "route".to_owned(),
            first_ordinal: 0,
            duplicate_ordinal: 1,
        })
    );
}

#[test]
fn selected_operator_decoder_rejects_empty_and_duplicate_names() {
    let mut empty_wire = serde_json::to_value(evidence()).expect("serializes");
    let mut empty_selected = serde_json::to_value(selected(&["route", "repair"], 0, 1))
        .expect("selected attribution serializes");
    empty_selected["portfolio"] = serde_json::json!([]);
    empty_wire["transactions"][0]["selected_operator"] = empty_selected;
    let error = decode(empty_wire)
        .expect("JSON parses")
        .expect_err("empty declaration");
    assert!(format!("{error:?}").contains("SelectedPortfolioEmpty"));

    for (portfolio, expected) in [
        (["route", ""], "SelectedOperatorNameEmpty"),
        (["route", "route"], "SelectedPortfolioDuplicateName"),
    ] {
        let mut wire = serde_json::to_value(evidence()).expect("serializes");
        let mut selected = serde_json::to_value(selected(&["route", "repair"], 0, 1))
            .expect("selected attribution serializes");
        selected["portfolio"] = serde_json::json!(portfolio);
        wire["transactions"][0]["selected_operator"] = selected;
        let declaration_error = decode(wire)
            .expect("JSON parses")
            .expect_err("invalid declaration");
        let message = format!("{declaration_error:?}");
        assert!(
            message.contains(expected),
            "unexpected validation error: {message}"
        );
    }
}
