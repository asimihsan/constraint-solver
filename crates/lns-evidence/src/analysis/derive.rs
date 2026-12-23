// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::helpers::{
    observe_action, observe_decided_counts, observe_operator, observe_operator_pass,
    observe_operator_selected,
};
use super::{
    ActionCoverage, AnalysisCounts, OperatorAnalysis, PhaseAnalysis, PortfolioAnalysis,
    PortfolioCoverage, RunAnalysis, WorkSnapshots,
};
use crate::{
    DecisionOutcome, EvaluationEvidence, IterationOrdinal, ProposalEvidenceValidation,
    RunEvidenceV2, TransactionOutcome,
};

#[expect(
    clippy::type_complexity,
    clippy::too_many_lines,
    reason = "The fold keeps complete typed transaction cases together."
)]
pub(super) fn derive_analysis<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV, I>(
    evidence: &RunEvidenceV2<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV>,
    integrity: I,
) -> RunAnalysis<A, C, S, E, I>
where
    A: Clone + Eq,
    C: Clone + Eq,
    S: Clone + Eq,
    Q: Copy + Ord + Eq,
    E: Clone + Eq,
    W: Eq,
    V: Eq,
    F: Eq + ProposalEvidenceValidation,
    EV: Eq + EvaluationEvidence<Q>,
{
    let mut analysis = RunAnalysis {
        integrity,
        counts: AnalysisCounts::default(),
        actions: Vec::new(),
        action_coverage: ActionCoverage::ObservedScan,
        portfolio: PortfolioAnalysis {
            coverage: PortfolioCoverage::NoAttribution,
            declared: None,
            operators: Vec::new(),
            unattributed_transactions: 0,
        },
        phases: PhaseAnalysis::default(),
        work: WorkSnapshots::unavailable(),
        terminal_cause: evidence.terminal().cause.clone(),
        charged_iterations: Vec::new(),
    };

    for transaction in evidence.transactions() {
        analysis.counts.transactions = analysis.counts.transactions.saturating_add(1);
        for unavailable in &transaction.unavailable {
            let cause = unavailable.cause;
            observe_action(&mut analysis.actions, &unavailable.action, |row| {
                row.unavailable = row.unavailable.saturating_add(1);
                match cause {
                    crate::UnavailableCause::Inapplicable => {
                        row.unavailable_inapplicable =
                            row.unavailable_inapplicable.saturating_add(1);
                    }
                    crate::UnavailableCause::BackendUnavailable => {
                        row.unavailable_backend = row.unavailable_backend.saturating_add(1);
                    }
                }
            });
        }
        let attributed_operator = if let Some(selected) = &transaction.selected_operator {
            if analysis.portfolio.declared.is_none() {
                analysis.portfolio.declared = Some(selected.portfolio.clone());
                analysis.portfolio.coverage = PortfolioCoverage::DeclaredPortfolio;
                analysis.portfolio.operators = selected
                    .portfolio
                    .iter()
                    .cloned()
                    .map(|operator| OperatorAnalysis {
                        operator,
                        selected: 0,
                        candidate_producing: 0,
                        evaluated: 0,
                        accepted: 0,
                        rejected: 0,
                        passed: 0,
                    })
                    .collect();
            }
            Some(selected.operator.as_str())
        } else {
            None
        };
        if attributed_operator.is_none() {
            analysis.portfolio.unattributed_transactions = analysis
                .portfolio
                .unattributed_transactions
                .saturating_add(1);
        }

        match &transaction.outcome {
            TransactionOutcome::Decided {
                iteration,
                action,
                outcome,
                ..
            } => {
                analysis.counts.charged_iterations =
                    analysis.counts.charged_iterations.saturating_add(1);
                analysis.charged_iterations.push(*iteration);
                observe_action(&mut analysis.actions, action, |row| {
                    row.selected = row.selected.saturating_add(1);
                    row.candidate_producing = row.candidate_producing.saturating_add(1);
                    row.evaluated = row.evaluated.saturating_add(1);
                    match outcome {
                        DecisionOutcome::NewBest
                        | DecisionOutcome::ImprovedCurrent
                        | DecisionOutcome::AcceptedNonImproving => {
                            row.accepted = row.accepted.saturating_add(1);
                        }
                        DecisionOutcome::Rejected => row.rejected = row.rejected.saturating_add(1),
                    }
                });
                observe_decided_counts(&mut analysis.counts, *outcome);
                observe_operator(
                    &mut analysis.portfolio,
                    attributed_operator,
                    true,
                    true,
                    true,
                    *outcome,
                );
            }
            TransactionOutcome::Passed {
                iteration,
                attempted,
                final_validation_failure,
                ..
            } => {
                analysis.counts.charged_iterations =
                    analysis.counts.charged_iterations.saturating_add(1);
                analysis.counts.passed = analysis.counts.passed.saturating_add(1);
                analysis.charged_iterations.push(*iteration);
                if let Some(attempt) = attempted {
                    analysis.counts.attempted_candidates =
                        analysis.counts.attempted_candidates.saturating_add(1);
                    if final_validation_failure.is_some() {
                        analysis.counts.evaluated_candidates =
                            analysis.counts.evaluated_candidates.saturating_add(1);
                    }
                    observe_action(&mut analysis.actions, &attempt.action, |row| {
                        row.selected = row.selected.saturating_add(1);
                        row.candidate_producing = row.candidate_producing.saturating_add(1);
                        row.passed = row.passed.saturating_add(1);
                        if final_validation_failure.is_some() {
                            row.evaluated = row.evaluated.saturating_add(1);
                        }
                    });
                    observe_operator_pass(
                        &mut analysis.portfolio,
                        attributed_operator,
                        true,
                        final_validation_failure.is_some(),
                    );
                } else {
                    observe_operator_pass(
                        &mut analysis.portfolio,
                        attributed_operator,
                        false,
                        false,
                    );
                }
            }
            TransactionOutcome::Exhausted { cause } => {
                analysis.counts.exhausted = analysis.counts.exhausted.saturating_add(1);
                if let crate::ExhaustionCause::InvalidCandidateSubmission { action, .. } = cause {
                    analysis.counts.attempted_candidates =
                        analysis.counts.attempted_candidates.saturating_add(1);
                    observe_action(&mut analysis.actions, action, |row| {
                        row.selected = row.selected.saturating_add(1);
                        row.candidate_producing = row.candidate_producing.saturating_add(1);
                    });
                    observe_operator_selected(&mut analysis.portfolio, attributed_operator, true);
                } else {
                    observe_operator_selected(&mut analysis.portfolio, attributed_operator, false);
                }
            }
        }
        if let Some(iteration) = charged_iteration(&transaction.outcome) {
            debug_assert!(
                analysis.charged_iterations.contains(&iteration),
                "every charged transaction contributes its iteration ordinal"
            );
        }
    }
    analysis
}

fn charged_iteration<A, C, S, Q, E, V, F, EV>(
    outcome: &TransactionOutcome<A, C, S, Q, E, V, F, EV>,
) -> Option<IterationOrdinal> {
    match outcome {
        TransactionOutcome::Decided { iteration, .. }
        | TransactionOutcome::Passed { iteration, .. } => Some(*iteration),
        TransactionOutcome::Exhausted { .. } => None,
    }
}
