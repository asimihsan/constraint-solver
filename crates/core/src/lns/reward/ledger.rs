// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic ALNS reward-ledger aggregation.

use serde::{Deserialize, Serialize};

use crate::{RepairCandidateId, observability::CheckerStatus};

use super::super::{
    LnsIterationReport, LnsRepairStatus, Neighborhood, NeighborhoodFeedback,
    NeighborhoodOutcomeKind, NeighborhoodSamplingRecord,
};
use super::model::{
    OperatorCreditAssignment, OperatorRewardConfig, OperatorRewardEvent, OperatorRewardJoinKeys,
    OperatorRewardObservation, OperatorRewardSummary, RewardAccountingScope, RewardClass,
    RewardEffort, RewardEventIdentity, RewardEventRetention, RewardObjectiveDelta, reward_event_id,
};

/// Deterministic reward ledger for adaptive LNS operator selection.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorRewardLedger {
    /// Reward configuration used by this ledger.
    config: OperatorRewardConfig,
    /// Retained detailed event rows.
    #[serde(default)]
    retained_events: Vec<OperatorRewardEvent>,
    /// Aggregated summaries keyed by operator credit assignment.
    #[serde(default)]
    summaries: Vec<OperatorRewardSummary>,
}

impl OperatorRewardLedger {
    /// Creates an empty ledger with default reward configuration.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_config(OperatorRewardConfig::robust_default())
    }

    /// Creates an empty ledger with explicit reward configuration.
    #[must_use]
    pub const fn with_config(config: OperatorRewardConfig) -> Self {
        Self {
            config,
            retained_events: Vec::new(),
            summaries: Vec::new(),
        }
    }

    /// Records reward events from an iteration report. Backend score estimates
    /// remain inside the report and are intentionally ignored for rewards.
    pub fn record_iteration(
        &mut self,
        observation: OperatorRewardObservation,
        report: &LnsIterationReport,
        outcome: NeighborhoodOutcomeKind,
        budget_iterations: u64,
    ) -> Vec<OperatorRewardEvent> {
        self.record_iteration_projected(observation, report, outcome, budget_iterations, None)
    }

    pub(super) fn record_iteration_projected(
        &mut self,
        observation: OperatorRewardObservation,
        report: &LnsIterationReport,
        outcome: NeighborhoodOutcomeKind,
        budget_iterations: u64,
        proposal: Option<RewardProposalProjection>,
    ) -> Vec<OperatorRewardEvent> {
        let consumed_iterations = report.iteration.saturating_add(1);
        let feedback = RewardFeedbackView {
            iteration: report.iteration,
            _budget_iterations: budget_iterations,
            _remaining_iterations: budget_iterations.saturating_sub(consumed_iterations),
            neighborhood: &report.neighborhood,
            outcome: &outcome,
            repair_status: &report.repair_status,
            score_delta: report.score_delta.as_ref(),
            score_delta_error: report.score_delta_error.as_ref(),
            candidate_count: report.candidate_evaluations.len(),
        };
        self.record_feedback_view(
            observation,
            feedback,
            representative_repair_candidate_id(report).as_ref(),
            proposal.as_ref(),
        )
    }

    /// Records reward events from selector feedback.
    pub fn record_feedback(
        &mut self,
        observation: OperatorRewardObservation,
        feedback: &NeighborhoodFeedback,
    ) -> Vec<OperatorRewardEvent> {
        self.record_feedback_with_representative_candidate(
            observation,
            feedback,
            repair_candidate_id(feedback),
        )
    }

    /// Records reward events from selector feedback with an explicit
    /// representative repair-pool candidate join.
    pub fn record_feedback_with_representative_candidate(
        &mut self,
        observation: OperatorRewardObservation,
        feedback: &NeighborhoodFeedback,
        repair_candidate_id: Option<RepairCandidateId>,
    ) -> Vec<OperatorRewardEvent> {
        self.record_feedback_view(
            observation,
            RewardFeedbackView::from_feedback(feedback),
            repair_candidate_id.as_ref(),
            None,
        )
    }

    fn record_feedback_view(
        &mut self,
        observation: OperatorRewardObservation,
        feedback: RewardFeedbackView<'_>,
        repair_candidate_id: Option<&RepairCandidateId>,
        proposal: Option<&RewardProposalProjection>,
    ) -> Vec<OperatorRewardEvent> {
        let events = feedback
            .neighborhood
            .sampling_decision
            .as_ref()
            .map_or_else(
                || {
                    vec![self.event_from_feedback(
                        &observation,
                        feedback,
                        0,
                        repair_candidate_id,
                        proposal,
                    )]
                },
                |decision| {
                    decision
                        .records
                        .iter()
                        .enumerate()
                        .map(|(ordinal, record)| {
                            self.event_from_sampling_record(
                                &observation,
                                feedback,
                                ordinal,
                                record,
                                repair_candidate_id,
                                proposal,
                            )
                        })
                        .collect::<Vec<_>>()
                },
            );
        for event in &events {
            self.record_event(event);
        }
        self.retain_events(&events);
        events
    }

    /// Returns this ledger's reward configuration.
    #[must_use]
    pub const fn config(&self) -> &OperatorRewardConfig {
        &self.config
    }

    /// Returns detailed events retained by this in-memory ledger.
    #[must_use]
    pub fn retained_events(&self) -> &[OperatorRewardEvent] {
        &self.retained_events
    }

    /// Returns all summaries in deterministic key order.
    pub fn summaries(&self) -> impl Iterator<Item = &OperatorRewardSummary> {
        self.summaries.iter()
    }

    /// Returns summaries matching a selector ID.
    pub fn summaries_for_selector<'ledger>(
        &'ledger self,
        selector_id: &'ledger str,
    ) -> impl Iterator<Item = &'ledger OperatorRewardSummary> + 'ledger {
        self.summaries.iter().filter(move |summary| {
            summary
                .credit
                .selector_id
                .as_ref()
                .is_some_and(|id| id.as_str() == selector_id)
        })
    }

    fn event_from_feedback(
        &self,
        observation: &OperatorRewardObservation,
        feedback: RewardFeedbackView<'_>,
        ordinal: usize,
        repair_candidate_id: Option<&RepairCandidateId>,
        proposal: Option<&RewardProposalProjection>,
    ) -> OperatorRewardEvent {
        self.build_event(BuildEventInput {
            observation,
            feedback,
            ordinal,
            scope: RewardAccountingScope::RepairedAndEvaluated,
            credit: OperatorCreditAssignment::from_neighborhood(
                feedback.neighborhood,
                feedback.candidate_count,
            ),
            record: None,
            repair_candidate_id,
            proposal,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "sampling reward rows retain explicit source and exact proposal projection"
    )]
    fn event_from_sampling_record(
        &self,
        observation: &OperatorRewardObservation,
        feedback: RewardFeedbackView<'_>,
        ordinal: usize,
        record: &NeighborhoodSamplingRecord,
        repair_candidate_id: Option<&RepairCandidateId>,
        proposal: Option<&RewardProposalProjection>,
    ) -> OperatorRewardEvent {
        let scope = if record.selected {
            RewardAccountingScope::RepairedAndEvaluated
        } else {
            RewardAccountingScope::SampledNotRepaired
        };
        let credit = if record.selected {
            OperatorCreditAssignment::from_selected_sampling_record(
                feedback.neighborhood.selector_id.clone(),
                feedback.neighborhood,
                record,
                feedback.candidate_count,
            )
        } else {
            OperatorCreditAssignment::from_sampling_record(
                feedback.neighborhood.selector_id.clone(),
                record,
            )
        };
        self.build_event(BuildEventInput {
            observation,
            feedback,
            ordinal,
            scope,
            credit,
            record: Some(record),
            repair_candidate_id,
            proposal: record.selected.then_some(proposal).flatten(),
        })
    }

    fn build_event(&self, input: BuildEventInput<'_>) -> OperatorRewardEvent {
        let selected = input.scope == RewardAccountingScope::RepairedAndEvaluated;
        let reward_class = if selected {
            RewardClass::from_outcome(input.feedback.outcome)
        } else {
            RewardClass::SampledNotRepaired
        };
        let checker_status = if selected {
            input.observation.checker_status
        } else {
            CheckerStatus::NotRun
        };
        let reward_points = self
            .config
            .reward_table
            .points_for(reward_class, checker_status);
        let effort = if selected {
            input.observation.effort
        } else {
            RewardEffort::default()
        };
        let resolved_repair_candidate_id = selected
            .then_some(input.repair_candidate_id)
            .flatten()
            .cloned();
        let sample_id = input
            .record
            .map(|sampling_record| sampling_record.ranking.features.sample_id.clone());
        let event_id = reward_event_id(RewardEventIdentity {
            run: &input.observation.run,
            iteration: input.feedback.iteration,
            ordinal: input.ordinal,
            scope: input.scope,
            sample_id: sample_id.as_ref(),
            repair_candidate_id: resolved_repair_candidate_id.as_ref(),
            controller_observation_id: input.observation.controller_observation_id.as_ref(),
        });
        let segment_index = self
            .config
            .segment_policy
            .segment_index(input.feedback.iteration);
        OperatorRewardEvent {
            schema_version: super::OPERATOR_REWARD_EVENT_SCHEMA_VERSION,
            event_id,
            run: input.observation.run.clone(),
            iteration: input.feedback.iteration,
            segment_index,
            accounting_scope: input.scope,
            credit: input.credit,
            reward_class,
            reward_points,
            reward_rate: reward_points.rate_per_effort(&effort),
            objective_delta: objective_delta(selected, input.feedback),
            objective_delta_error: selected
                .then(|| input.feedback.score_delta_error.cloned())
                .flatten(),
            selected_proposal: input.proposal.map(|value| value.identity.clone()),
            owned_objective_deltas: input
                .proposal
                .and_then(|value| value.owned_objective_deltas.clone()),
            effort,
            repair_status: selected.then(|| input.feedback.repair_status.clone()),
            checker_status,
            accepted: selected && reward_class.accepted(),
            candidate_count: if selected {
                input.feedback.candidate_count
            } else {
                0
            },
            join_keys: OperatorRewardJoinKeys {
                model_hash: input.observation.run.model_id.clone(),
                seed: input.observation.run.seed,
                iteration: input.feedback.iteration,
                neighborhood_sample_id: sample_id,
                repair_candidate_id: resolved_repair_candidate_id,
                checker_status,
                controller_observation_id: input.observation.controller_observation_id.clone(),
            },
            reward_table: self.config.reward_table,
        }
    }

    fn record_event(&mut self, event: &OperatorRewardEvent) {
        let index = match self
            .summaries
            .binary_search_by(|summary| summary.credit.cmp(&event.credit))
        {
            Ok(index) => index,
            Err(index) => {
                self.summaries.insert(
                    index,
                    OperatorRewardSummary::new(event.credit.clone(), event.segment_index),
                );
                index
            }
        };
        self.summaries[index].record(event, self.config.reaction);
    }

    fn retain_events(&mut self, events: &[OperatorRewardEvent]) {
        match self.config.event_retention {
            RewardEventRetention::SummaryOnly => {}
            RewardEventRetention::RetainAll => {
                self.retained_events.extend(events.iter().cloned());
            }
            RewardEventRetention::Bounded { max_events } => {
                self.retained_events.extend(events.iter().cloned());
                let overflow = self.retained_events.len().saturating_sub(max_events.get());
                if overflow > 0 {
                    self.retained_events.drain(..overflow);
                }
            }
        }
    }
}

struct BuildEventInput<'input> {
    observation: &'input OperatorRewardObservation,
    feedback: RewardFeedbackView<'input>,
    ordinal: usize,
    scope: RewardAccountingScope,
    credit: OperatorCreditAssignment,
    record: Option<&'input NeighborhoodSamplingRecord>,
    repair_candidate_id: Option<&'input RepairCandidateId>,
    proposal: Option<&'input RewardProposalProjection>,
}

#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "projection construction is isolated from reward calculation"
)]
pub(super) struct RewardProposalProjection {
    pub(super) identity: crate::LnsProposalDecisionIdentity,
    pub(super) owned_objective_deltas: Option<Vec<crate::OwnedObjectiveDelta>>,
}

#[derive(Clone, Copy)]
struct RewardFeedbackView<'view> {
    iteration: u64,
    _budget_iterations: u64,
    _remaining_iterations: u64,
    neighborhood: &'view Neighborhood,
    outcome: &'view NeighborhoodOutcomeKind,
    repair_status: &'view LnsRepairStatus,
    score_delta: Option<&'view crate::ScoreDelta>,
    score_delta_error: Option<&'view crate::ScoreArithmeticError>,
    candidate_count: usize,
}

impl<'view> RewardFeedbackView<'view> {
    const fn from_feedback(feedback: &'view NeighborhoodFeedback) -> Self {
        Self {
            iteration: feedback.iteration,
            _budget_iterations: feedback.budget_iterations,
            _remaining_iterations: feedback.remaining_iterations,
            neighborhood: &feedback.neighborhood,
            outcome: &feedback.outcome,
            repair_status: &feedback.repair_status,
            score_delta: feedback.score_delta.as_ref(),
            score_delta_error: feedback.score_delta_error.as_ref(),
            candidate_count: feedback.candidate_count,
        }
    }
}

fn objective_delta(
    selected: bool,
    feedback: RewardFeedbackView<'_>,
) -> Option<RewardObjectiveDelta> {
    selected.then(|| feedback.score_delta.cloned()).flatten()
}

fn repair_candidate_id(feedback: &NeighborhoodFeedback) -> Option<RepairCandidateId> {
    feedback
        .representative_candidate_id
        .clone()
        .or_else(|| feedback.selected_candidate_id.clone())
}

fn representative_repair_candidate_id(report: &LnsIterationReport) -> Option<RepairCandidateId> {
    report
        .representative_candidate_id
        .clone()
        .or_else(|| report.selected_candidate_id.clone())
}
