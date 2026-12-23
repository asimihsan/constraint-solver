// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS trace and log projections.

use crate::{
    CandidateRejectionReason, LnsArchiveObservabilityRecord, LnsCandidateObservabilityRecord,
    LnsIterationObservabilityRecord, LnsObservabilityRecord, LnsObservabilityRow,
    LnsRunObservabilityRecord,
};

use super::{ObservabilityFieldKey, ObservabilityProjection, ObservabilityTraceEvent, field};

impl ObservabilityProjection for LnsRunObservabilityRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        let mut fields = vec![
            field(ObservabilityFieldKey::Fixture, self.fixture.clone()),
            field(ObservabilityFieldKey::Iteration, self.budget_iterations),
            field(
                ObservabilityFieldKey::CandidateCount,
                self.accepted_count.saturating_add(self.rejected_count),
            ),
        ];
        append_score_fields(&mut fields, "latest-accepted", &self.latest_accepted_score);
        append_score_fields(&mut fields, "best", &self.best_score);
        append_score_fields(&mut fields, "returned", &self.returned_score);
        fields.extend([
            field(
                ObservabilityFieldKey::FinalStatePolicy,
                self.final_state.policy.label(),
            ),
            field(
                ObservabilityFieldKey::SnapshotStatus,
                self.final_state.snapshot_status.label(),
            ),
            field(
                ObservabilityFieldKey::FinalStateOutcome,
                self.final_state.outcome.label(),
            ),
            field(
                ObservabilityFieldKey::ArchiveStatus,
                self.archive.status.label(),
            ),
            field(
                ObservabilityFieldKey::ArchiveCapacity,
                self.archive.capacity,
            ),
            field(
                ObservabilityFieldKey::ArchiveInsertionPolicy,
                self.archive.insertion_policy.label(),
            ),
            field(
                ObservabilityFieldKey::ArchiveSelectionPolicy,
                self.archive.selection_policy.label(),
            ),
        ]);
        ObservabilityTraceEvent::new(self.event_name, self.span.clone(), fields)
    }
}

fn append_score_fields(
    fields: &mut Vec<crate::ObservabilityField>,
    role: &'static str,
    score: &crate::EvaluatedScore,
) {
    super::append_score_observation_fields(
        fields,
        Some(role),
        &crate::observability::ScoreObservation::from(score),
    );
}

impl ObservabilityProjection for LnsIterationObservabilityRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        let mut fields = vec![
            field(ObservabilityFieldKey::Fixture, self.fixture.clone()),
            field(ObservabilityFieldKey::Iteration, self.iteration),
            field(
                ObservabilityFieldKey::Neighborhood,
                self.neighborhood.clone(),
            ),
            field(
                ObservabilityFieldKey::RepairStatus,
                self.subproblem_status.label(),
            ),
            field(
                ObservabilityFieldKey::CandidateCount,
                self.candidate_evaluation_count,
            ),
            field(ObservabilityFieldKey::Improvement, self.improvement),
            field(ObservabilityFieldKey::Stagnation, self.stagnation),
            field(
                ObservabilityFieldKey::MemoryDecision,
                self.memory_decision.label(),
            ),
        ];
        if let Some(decision) = &self.difficulty_decision {
            fields.extend([
                field(
                    ObservabilityFieldKey::TargetFreeEntities,
                    decision.size.target_free_entities,
                ),
                field(
                    ObservabilityFieldKey::DestroySeverity,
                    decision.severity.severity.label(),
                ),
                field(
                    ObservabilityFieldKey::DifficultySizeDirection,
                    decision.size.direction.label(),
                ),
                field(
                    ObservabilityFieldKey::DifficultySeverityDirection,
                    decision.severity.direction.label(),
                ),
                field(
                    ObservabilityFieldKey::RepairBudgetBump,
                    u64::from(decision.repair_budget_bump),
                ),
                field(
                    ObservabilityFieldKey::DifficultyReasonCount,
                    decision.size.reasons.len(),
                ),
            ]);
            fields.extend(
                decision
                    .size
                    .reasons
                    .iter()
                    .map(|reason| field(ObservabilityFieldKey::DifficultyReason, reason.label())),
            );
        }
        if let Some(sampling) = &self.sampling {
            fields.extend([
                field(
                    ObservabilityFieldKey::SampledNeighborhoodCount,
                    sampling.sampled_count,
                ),
                field(
                    ObservabilityFieldKey::SelectedNeighborhoodCount,
                    sampling.selected_count,
                ),
                field(
                    ObservabilityFieldKey::RejectedNeighborhoodCount,
                    sampling.rejected_count,
                ),
                field(
                    ObservabilityFieldKey::SelectedNeighborhoodSampleId,
                    sampling.selected_sample_id.as_str(),
                ),
            ]);
            if let Some(score) = sampling.selected_rank_score {
                fields.push(field(ObservabilityFieldKey::NeighborhoodRankScore, score));
            }
            if let Some(count) = sampling.requested_repair_candidate_count {
                fields.push(field(
                    ObservabilityFieldKey::RequestedRepairCandidateCount,
                    count,
                ));
            }
        }
        ObservabilityTraceEvent::new(self.event_name, self.span.clone(), fields)
    }
}

impl ObservabilityProjection for LnsCandidateObservabilityRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        ObservabilityTraceEvent::new(
            self.event_name,
            self.span.clone(),
            vec![
                field(ObservabilityFieldKey::Fixture, self.fixture.clone()),
                field(ObservabilityFieldKey::Iteration, self.iteration),
                field(
                    ObservabilityFieldKey::Neighborhood,
                    self.neighborhood.clone(),
                ),
                field(
                    ObservabilityFieldKey::CandidateId,
                    self.candidate_id.as_str(),
                ),
                field(
                    ObservabilityFieldKey::AssignmentFingerprint,
                    self.assignment_fingerprint.as_str(),
                ),
                field(ObservabilityFieldKey::RepairPoolRank, self.repair_pool_rank),
                field(ObservabilityFieldKey::Selected, self.selected()),
                field(
                    ObservabilityFieldKey::CheckerStatus,
                    self.checker_status.label(),
                ),
                field(
                    ObservabilityFieldKey::MemoryDecision,
                    self.memory_decision().label(),
                ),
                field(
                    ObservabilityFieldKey::RejectionReason,
                    self.rejection_reason()
                        .map_or("none", CandidateRejectionReason::label),
                ),
            ],
        )
    }
}

impl ObservabilityProjection for LnsArchiveObservabilityRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        let mut fields = vec![
            field(ObservabilityFieldKey::Fixture, self.fixture.clone()),
            field(ObservabilityFieldKey::Iteration, self.iteration),
            field(
                ObservabilityFieldKey::Neighborhood,
                self.neighborhood.clone(),
            ),
            field(
                ObservabilityFieldKey::ArchiveStatus,
                self.archive_status.label(),
            ),
            field(ObservabilityFieldKey::ArchiveEvent, self.event_kind.label()),
            field(ObservabilityFieldKey::ArchiveSize, self.archive_size),
            field(ObservabilityFieldKey::ArchiveCapacity, self.capacity),
            field(
                ObservabilityFieldKey::ArchiveInsertionPolicy,
                self.insertion_policy.label(),
            ),
            field(
                ObservabilityFieldKey::ArchiveSelectionPolicy,
                self.selection_policy.label(),
            ),
        ];
        if let Some(fingerprint) = &self.fingerprint {
            fields.push(field(
                ObservabilityFieldKey::StateFingerprint,
                fingerprint.as_str(),
            ));
        }
        if let Some(source_iteration) = self.source_accepted_iteration {
            fields.push(field(
                ObservabilityFieldKey::SourceIteration,
                source_iteration,
            ));
        }
        if let Some(retention) = self.retention {
            fields.push(field(
                ObservabilityFieldKey::ArchiveRetentionMode,
                retention.label(),
            ));
        }
        if let Some(restart_kind) = self.restart_kind {
            fields.push(field(
                ObservabilityFieldKey::ArchiveRestartKind,
                restart_kind.label(),
            ));
        }
        if let Some(restore_outcome) = self.restore_outcome {
            fields.push(field(
                ObservabilityFieldKey::ArchiveRestoreOutcome,
                restore_outcome.label(),
            ));
        }
        if let Some(non_improving_iterations) = self.non_improving_iterations {
            fields.push(field(
                ObservabilityFieldKey::NonImprovingIterations,
                non_improving_iterations,
            ));
        }
        if let Some(rng_stream_id) = &self.rng_stream_id {
            fields.push(field(
                ObservabilityFieldKey::RngStream,
                rng_stream_id.as_str(),
            ));
        }
        if let Some(selection_reason) = &self.selection_reason {
            fields.push(field(ObservabilityFieldKey::Note, selection_reason.clone()));
        }
        ObservabilityTraceEvent::new(self.event_name, self.span.clone(), fields)
    }
}

impl ObservabilityProjection for LnsObservabilityRecord {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        match self.row() {
            LnsObservabilityRow::RunSummary(record) => record.trace_event(),
            LnsObservabilityRow::Iteration(record) => record.trace_event(),
            LnsObservabilityRow::Archive(record) => record.trace_event(),
            LnsObservabilityRow::Candidate(record) => record.trace_event(),
        }
    }
}
