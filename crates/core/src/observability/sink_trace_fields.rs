// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed field accumulator for the tracing observability sink.

use crate::observability::{ObservabilityField, ObservabilityFieldKey};

#[derive(Default)]
pub(super) struct TraceFieldValues {
    pub source_model: String,
    pub fixture: String,
    pub target: String,
    pub status: String,
    pub proof_status: String,
    pub repair_status: String,
    pub acceptance_decision: String,
    pub memory_decision: String,
    pub improvement: String,
    pub stagnation: String,
    pub target_free_entities: String,
    pub destroy_severity: String,
    pub difficulty_size_direction: String,
    pub difficulty_severity_direction: String,
    pub repair_budget_bump: String,
    pub difficulty_reason_count: String,
    pub difficulty_reason: String,
    pub candidate_count: String,
    pub sampled_neighborhood_count: String,
    pub selected_neighborhood_count: String,
    pub rejected_neighborhood_count: String,
    pub selected_neighborhood_sample_id: String,
    pub controller_observation_id: String,
    pub controller_policy_id: String,
    pub operator_id: String,
    pub action_set_fingerprint: String,
    pub eligible_action_count: String,
    pub ineligible_action_count: String,
    pub selected_probability_per_mille: String,
    pub neighborhood_rank_score: String,
    pub requested_repair_candidate_count: String,
    pub case_id: String,
    pub coverage_status: String,
    pub terminal_state: String,
    pub expected_status: String,
    pub observed_status: String,
    pub seed_control: String,
    pub timeout_ms: String,
    pub elapsed_ms: String,
    pub checker_status: String,
    pub rejection_reason: String,
    pub neighborhood: String,
    pub selected: String,
    pub assignment_fingerprint: String,
    pub repair_pool_rank: String,
    pub search_event_kind: String,
    pub move_key: String,
    pub score_observation: Vec<String>,
    pub score_schema: Vec<String>,
    pub score_role: Vec<String>,
    pub score_schema_version: Vec<String>,
    pub score_evaluation_status: Vec<String>,
    pub score_level_id: Vec<String>,
    pub score_level_value: Vec<String>,
    pub final_state_policy: String,
    pub snapshot_status: String,
    pub final_state_outcome: String,
    pub dirty_region_count: String,
    pub archive_status: String,
    pub archive_event: String,
    pub archive_size: String,
    pub archive_capacity: String,
    pub archive_insertion_policy: String,
    pub archive_selection_policy: String,
    pub archive_retention_mode: String,
    pub archive_restart_kind: String,
    pub archive_restore_outcome: String,
    pub state_fingerprint: String,
    pub source_iteration: String,
    pub non_improving_iterations: String,
    pub rng_stream: String,
    pub note: String,
}

impl TraceFieldValues {
    pub(crate) fn from_fields(fields: &[ObservabilityField]) -> Self {
        let mut values = Self::default();
        for field in fields {
            values.set(field.key, field.value.label());
        }
        values
    }

    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive trace field mapping keeps the sink schema auditable"
    )]
    fn set(&mut self, key: ObservabilityFieldKey, value: String) {
        match key {
            ObservabilityFieldKey::SourceModel => self.source_model = value,
            ObservabilityFieldKey::Fixture => self.fixture = value,
            ObservabilityFieldKey::Backend
            | ObservabilityFieldKey::Iteration
            | ObservabilityFieldKey::CandidateId => {}
            ObservabilityFieldKey::SampledNeighborhoodCount => {
                self.sampled_neighborhood_count = value;
            }
            ObservabilityFieldKey::SelectedNeighborhoodCount => {
                self.selected_neighborhood_count = value;
            }
            ObservabilityFieldKey::RejectedNeighborhoodCount => {
                self.rejected_neighborhood_count = value;
            }
            ObservabilityFieldKey::SelectedNeighborhoodSampleId => {
                self.selected_neighborhood_sample_id = value;
            }
            ObservabilityFieldKey::ControllerObservationId => {
                self.controller_observation_id = value;
            }
            ObservabilityFieldKey::ControllerPolicyId => self.controller_policy_id = value,
            ObservabilityFieldKey::OperatorId => self.operator_id = value,
            ObservabilityFieldKey::ActionSetFingerprint => self.action_set_fingerprint = value,
            ObservabilityFieldKey::EligibleActionCount => self.eligible_action_count = value,
            ObservabilityFieldKey::IneligibleActionCount => self.ineligible_action_count = value,
            ObservabilityFieldKey::SelectedProbabilityPerMille => {
                self.selected_probability_per_mille = value;
            }
            ObservabilityFieldKey::NeighborhoodRankScore => {
                self.neighborhood_rank_score = value;
            }
            ObservabilityFieldKey::RequestedRepairCandidateCount => {
                self.requested_repair_candidate_count = value;
            }
            ObservabilityFieldKey::AssignmentFingerprint => self.assignment_fingerprint = value,
            ObservabilityFieldKey::StateFingerprint => self.state_fingerprint = value,
            ObservabilityFieldKey::RepairPoolRank => self.repair_pool_rank = value,
            ObservabilityFieldKey::Target => self.target = value,
            ObservabilityFieldKey::Status => self.status = value,
            ObservabilityFieldKey::ProofStatus => self.proof_status = value,
            ObservabilityFieldKey::CheckerStatus => self.checker_status = value,
            ObservabilityFieldKey::Neighborhood => self.neighborhood = value,
            ObservabilityFieldKey::Selected => self.selected = value,
            ObservabilityFieldKey::RepairStatus => self.repair_status = value,
            ObservabilityFieldKey::AcceptanceDecision => self.acceptance_decision = value,
            ObservabilityFieldKey::MemoryDecision => self.memory_decision = value,
            ObservabilityFieldKey::Improvement => self.improvement = value,
            ObservabilityFieldKey::Stagnation => self.stagnation = value,
            ObservabilityFieldKey::NonImprovingIterations => {
                self.non_improving_iterations = value;
            }
            ObservabilityFieldKey::TargetFreeEntities => self.target_free_entities = value,
            ObservabilityFieldKey::DestroySeverity => self.destroy_severity = value,
            ObservabilityFieldKey::DifficultySizeDirection => {
                self.difficulty_size_direction = value;
            }
            ObservabilityFieldKey::DifficultySeverityDirection => {
                self.difficulty_severity_direction = value;
            }
            ObservabilityFieldKey::RepairBudgetBump => self.repair_budget_bump = value,
            ObservabilityFieldKey::DifficultyReasonCount => {
                self.difficulty_reason_count = value;
            }
            ObservabilityFieldKey::DifficultyReason => self.difficulty_reason = value,
            ObservabilityFieldKey::CandidateCount => self.candidate_count = value,
            ObservabilityFieldKey::CaseId => self.case_id = value,
            ObservabilityFieldKey::CoverageStatus => self.coverage_status = value,
            ObservabilityFieldKey::TerminalState => self.terminal_state = value,
            ObservabilityFieldKey::ExpectedStatus => self.expected_status = value,
            ObservabilityFieldKey::ObservedStatus => self.observed_status = value,
            ObservabilityFieldKey::SeedControl => self.seed_control = value,
            ObservabilityFieldKey::TimeoutMs => self.timeout_ms = value,
            ObservabilityFieldKey::ElapsedMs => self.elapsed_ms = value,
            ObservabilityFieldKey::SearchEventKind => self.search_event_kind = value,
            ObservabilityFieldKey::MoveKey => self.move_key = value,
            ObservabilityFieldKey::ScoreObservation => self.score_observation.push(value),
            ObservabilityFieldKey::ScoreSchema => self.score_schema.push(value),
            ObservabilityFieldKey::ScoreRole => self.score_role.push(value),
            ObservabilityFieldKey::ScoreSchemaVersion => self.score_schema_version.push(value),
            ObservabilityFieldKey::ScoreEvaluationStatus => {
                self.score_evaluation_status.push(value);
            }
            ObservabilityFieldKey::ScoreLevelId => self.score_level_id.push(value),
            ObservabilityFieldKey::ScoreLevelValue => self.score_level_value.push(value),
            ObservabilityFieldKey::FinalStatePolicy => self.final_state_policy = value,
            ObservabilityFieldKey::SnapshotStatus => self.snapshot_status = value,
            ObservabilityFieldKey::FinalStateOutcome => self.final_state_outcome = value,
            ObservabilityFieldKey::DirtyRegionCount => self.dirty_region_count = value,
            ObservabilityFieldKey::RejectionReason => self.rejection_reason = value,
            ObservabilityFieldKey::ArchiveStatus => self.archive_status = value,
            ObservabilityFieldKey::ArchiveEvent => self.archive_event = value,
            ObservabilityFieldKey::ArchiveSize => self.archive_size = value,
            ObservabilityFieldKey::ArchiveCapacity => self.archive_capacity = value,
            ObservabilityFieldKey::ArchiveInsertionPolicy => {
                self.archive_insertion_policy = value;
            }
            ObservabilityFieldKey::ArchiveSelectionPolicy => {
                self.archive_selection_policy = value;
            }
            ObservabilityFieldKey::ArchiveRetentionMode => self.archive_retention_mode = value,
            ObservabilityFieldKey::ArchiveRestartKind => self.archive_restart_kind = value,
            ObservabilityFieldKey::ArchiveRestoreOutcome => self.archive_restore_outcome = value,
            ObservabilityFieldKey::SourceIteration => self.source_iteration = value,
            ObservabilityFieldKey::RngStream => self.rng_stream = value,
            ObservabilityFieldKey::Note => self.note = value,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::observability::{ObservabilityFieldKey, field};

    use super::TraceFieldValues;

    #[test]
    fn repeated_score_fields_remain_ordered_in_tracing_values() {
        let fields = [
            field(ObservabilityFieldKey::ScoreRole, "latest"),
            field(
                ObservabilityFieldKey::ScoreObservation,
                r#"{"role":"latest","score":{"schema":{"levels":["hard"]}}}"#,
            ),
            field(ObservabilityFieldKey::ScoreLevelId, "hard"),
            field(ObservabilityFieldKey::ScoreLevelValue, 2_i64),
            field(ObservabilityFieldKey::ScoreRole, "returned"),
            field(
                ObservabilityFieldKey::ScoreObservation,
                r#"{"role":"returned","score":{"schema":{"levels":["hard","soft"]}}}"#,
            ),
            field(ObservabilityFieldKey::ScoreLevelId, "soft"),
            field(ObservabilityFieldKey::ScoreLevelValue, 7_i64),
        ];

        let values = TraceFieldValues::from_fields(&fields);

        assert_eq!(values.score_role, ["latest", "returned"]);
        let parsed = values
            .score_observation
            .iter()
            .map(|value| serde_json::from_str::<serde_json::Value>(value))
            .collect::<Result<Vec<_>, _>>();
        assert!(
            parsed.is_ok(),
            "structured score fields should be valid JSON"
        );
        let observations = parsed.unwrap_or_default();
        assert_eq!(observations[0]["role"], "latest");
        assert_eq!(
            observations[0]["score"]["schema"]["levels"],
            serde_json::json!(["hard"])
        );
        assert_eq!(observations[1]["role"], "returned");
        assert_eq!(
            observations[1]["score"]["schema"]["levels"],
            serde_json::json!(["hard", "soft"])
        );
        assert_eq!(values.score_level_id, ["hard", "soft"]);
        assert_eq!(values.score_level_value, ["2", "7"]);
    }
}
