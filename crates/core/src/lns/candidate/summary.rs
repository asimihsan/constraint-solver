// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-pool evidence projection.

use super::{RepairCandidateEvaluation, TrialEvaluation};
use crate::{
    EvaluatedScore, RepairEvidence,
    lns::outcome::{BuiltIterationContext, RepairedReportParts},
    repair::{RepairCandidate, RepairPoolReport},
};

pub(super) fn summary_backend_evidence(
    candidate: &RepairCandidate,
    pool_report: Option<&RepairPoolReport>,
    evaluated_candidate_count: usize,
    mut batch_evidence: Vec<RepairEvidence>,
) -> Vec<RepairEvidence> {
    batch_evidence.extend(
        candidate
            .evidence
            .iter()
            .filter(|evidence| !matches!(evidence, RepairEvidence::RepairAssignmentScoped { .. }))
            .cloned(),
    );
    if candidate.ignored_assignment_count > 0 {
        batch_evidence.push(RepairEvidence::LnsFilteredOutOfNeighborhoodAssignments {
            count: crate::repair::evidence_count(candidate.ignored_assignment_count),
        });
    }
    if let Some(pool) = pool_report {
        batch_evidence.extend(pool.evidence());
        batch_evidence.push(RepairEvidence::RepairPoolEvaluatedCandidateCount {
            count: crate::repair::evidence_count(evaluated_candidate_count),
        });
    }
    batch_evidence.sort_by_key(RepairEvidence::label);
    batch_evidence.dedup();
    batch_evidence
}

pub(super) fn report_parts(
    context: BuiltIterationContext,
    representative: &TrialEvaluation,
    candidate_evaluations: Vec<RepairCandidateEvaluation>,
    pool_report: Option<RepairPoolReport>,
    batch_evidence: Vec<RepairEvidence>,
    best_score: EvaluatedScore,
) -> RepairedReportParts {
    let candidate = representative.candidate();
    let measured = representative.facts();
    let evaluated_candidate_count = candidate_evaluations.len();
    RepairedReportParts {
        context,
        backend_evidence: summary_backend_evidence(
            candidate,
            pool_report.as_ref(),
            evaluated_candidate_count,
            batch_evidence,
        ),
        score_estimate: candidate.score_estimate.clone(),
        post_apply_score: measured.map(|facts| facts.post_apply_score.clone()),
        score_delta: measured.and_then(|facts| facts.score_delta.clone()),
        score_delta_error: measured.and_then(|facts| facts.score_delta_error.clone()),
        memory: measured.and_then(|facts| facts.memory.clone()),
        acceptance: measured.and_then(|facts| facts.acceptance.clone()),
        representative_candidate_id: candidate.id.clone(),
        candidate_evaluations,
        best_score,
    }
}
