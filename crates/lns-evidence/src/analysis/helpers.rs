// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{ActionAnalysis, ActionEvidence, AnalysisCounts, PortfolioAnalysis};
use crate::DecisionOutcome;

pub(super) enum OperatorOutcome {
    Decision(DecisionOutcome),
    Pass,
    Selected,
}

pub(super) fn observe_decided_counts(counts: &mut AnalysisCounts, outcome: DecisionOutcome) {
    match outcome {
        DecisionOutcome::NewBest => {
            counts.new_best = counts.new_best.saturating_add(1);
            counts.accepted = counts.accepted.saturating_add(1);
        }
        DecisionOutcome::ImprovedCurrent => {
            counts.improved_current = counts.improved_current.saturating_add(1);
            counts.accepted = counts.accepted.saturating_add(1);
        }
        DecisionOutcome::AcceptedNonImproving => {
            counts.accepted_non_improving = counts.accepted_non_improving.saturating_add(1);
            counts.accepted = counts.accepted.saturating_add(1);
        }
        DecisionOutcome::Rejected => counts.rejected = counts.rejected.saturating_add(1),
    }
    counts.attempted_candidates = counts.attempted_candidates.saturating_add(1);
    counts.evaluated_candidates = counts.evaluated_candidates.saturating_add(1);
}

pub(super) fn observe_action<A: Clone + Eq>(
    rows: &mut Vec<ActionAnalysis<A>>,
    action: &ActionEvidence<A>,
    update: impl FnOnce(&mut ActionAnalysis<A>),
) {
    if let Some(row) = rows.iter_mut().find(|row| row.action.value == action.value) {
        update(row);
    } else {
        let mut row = ActionAnalysis {
            action: action.clone(),
            selected: 0,
            unavailable: 0,
            unavailable_inapplicable: 0,
            unavailable_backend: 0,
            candidate_producing: 0,
            evaluated: 0,
            accepted: 0,
            rejected: 0,
            passed: 0,
        };
        update(&mut row);
        rows.push(row);
    }
}

pub(super) fn observe_operator(
    portfolio: &mut PortfolioAnalysis,
    operator_name: Option<&str>,
    selected: bool,
    candidate: bool,
    evaluated: bool,
    outcome: impl Into<OperatorOutcome>,
) {
    let Some(operator) = operator_name else {
        return;
    };
    let Some(row) = portfolio
        .operators
        .iter_mut()
        .find(|row| row.operator == operator)
    else {
        return;
    };
    if selected {
        row.selected = row.selected.saturating_add(1);
    }
    if candidate {
        row.candidate_producing = row.candidate_producing.saturating_add(1);
    }
    if evaluated {
        row.evaluated = row.evaluated.saturating_add(1);
    }
    match outcome.into() {
        OperatorOutcome::Decision(
            DecisionOutcome::NewBest
            | DecisionOutcome::ImprovedCurrent
            | DecisionOutcome::AcceptedNonImproving,
        ) => {
            row.accepted = row.accepted.saturating_add(1);
        }
        OperatorOutcome::Decision(DecisionOutcome::Rejected) => {
            row.rejected = row.rejected.saturating_add(1);
        }
        OperatorOutcome::Pass => row.passed = row.passed.saturating_add(1),
        OperatorOutcome::Selected => {}
    }
}

pub(super) fn observe_operator_pass(
    portfolio: &mut PortfolioAnalysis,
    operator: Option<&str>,
    candidate: bool,
    evaluated: bool,
) {
    observe_operator(
        portfolio,
        operator,
        true,
        candidate,
        evaluated,
        OperatorOutcome::Pass,
    );
}

pub(super) fn observe_operator_selected(
    portfolio: &mut PortfolioAnalysis,
    operator: Option<&str>,
    candidate: bool,
) {
    observe_operator(
        portfolio,
        operator,
        true,
        candidate,
        false,
        OperatorOutcome::Selected,
    );
}

impl From<DecisionOutcome> for OperatorOutcome {
    fn from(value: DecisionOutcome) -> Self {
        Self::Decision(value)
    }
}
