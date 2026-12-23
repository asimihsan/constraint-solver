// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::panic,
    unreachable_pub,
    reason = "shared integration-test support is imported by sibling test crates"
)]
use constraint_solver_core::{
    CandidateRef, CandidateSelectionAssignment, CpSolveStatus, EntityId, ModelBuilder, ModelIr,
};

#[path = "exhaustive_indexes.rs"]
mod exhaustive_indexes;
#[path = "diagram_layout/fixtures.rs"]
mod fixtures;
#[path = "diagram_layout/geometry.rs"]
mod geometry;
#[path = "diagram_layout/types.rs"]
mod types;

use exhaustive_indexes::ExhaustiveIndexAssignments;
pub use fixtures::{box_non_overlap_infeasible, fixtures};
pub use geometry::{Point, Rect, Segment};
pub use types::*;

const MAX_GENERATED_ORACLE_ASSIGNMENTS: u64 = 10_000;

impl DiagramLayoutFixture {
    pub fn build_model(&self) -> ModelIr {
        let mut builder = ModelBuilder::new(format!("corpus-diagram-layout/{}", self.id));
        for item in &self.items {
            builder
                .add_choice_item(
                    item.id,
                    item.candidates.iter().map(|candidate| candidate.id),
                )
                .add_exact_one(item.id);
            for candidate in &item.candidates {
                builder.add_candidate_cost(
                    candidate_ref(item.id, candidate.id),
                    format!("diagram:{}:{}:{}", self.id, item.id, candidate.id),
                    1,
                    candidate.cost,
                    format!("{} chooses {}", item.id, candidate.id),
                );
            }
        }
        self.add_hard_conflicts(&mut builder);
        let Ok(model) = builder.finish() else {
            panic!("diagram-layout fixture should build through public ModelBuilder");
        };
        model
    }

    pub fn check_assignment(
        &self,
        assignment: &CandidateSelectionAssignment,
        expected: Option<DiagramQualityMetrics>,
    ) -> DiagramCheckReport {
        let mut selected = Vec::new();
        let mut failures = Vec::new();
        for item in &self.items {
            let Some(candidate_id) = assignment.get(item.id) else {
                failures.push(failure(
                    DiagramCheckFailureKind::MissingSelection,
                    item.id,
                    None,
                    None,
                    DiagramCheckFailureDetail::MissingSelection,
                ));
                continue;
            };
            let Some(candidate) = item.candidate(candidate_id) else {
                failures.push(failure(
                    DiagramCheckFailureKind::UnknownCandidate,
                    item.id,
                    Some(candidate_id.as_str()),
                    None,
                    DiagramCheckFailureDetail::UnknownCandidate,
                ));
                continue;
            };
            selected.push(SelectedCandidate { item, candidate });
        }
        failures.extend(checks::hard_failures(self, &selected));
        let metrics = metrics::metrics(&selected);
        if let Some(expected_metrics) = expected
            && metrics != expected_metrics
        {
            failures.push(failure(
                DiagramCheckFailureKind::ObjectiveMismatch,
                "",
                None,
                None,
                DiagramCheckFailureDetail::ObjectiveMismatch {
                    actual: Box::new(metrics),
                    expected: Box::new(expected_metrics),
                },
            ));
        }
        DiagramCheckReport { metrics, failures }
    }

    pub fn oracle(&self) -> DiagramOracleReport {
        let cardinalities = self
            .items
            .iter()
            .map(|item| item.candidates.len())
            .collect::<Vec<_>>();
        let assignment_space_size = assignment_space_size(&cardinalities);
        assert!(
            assignment_space_size <= MAX_GENERATED_ORACLE_ASSIGNMENTS,
            "{} has {assignment_space_size} candidate assignments; keep generated layout fixtures oracle-sized",
            self.id
        );
        let mut assignments = ExhaustiveIndexAssignments::new(cardinalities);
        let mut feasible_count = 0;
        let mut assignments_visited = 0;
        let mut best = None;
        while let Some(indexes) = assignments.next() {
            assignments_visited += 1;
            let selected = self.selected_from_indexes(indexes);
            if checks::hard_failures(self, &selected).is_empty() {
                feasible_count += 1;
                let metrics = metrics::metrics(&selected);
                if best.as_ref().is_none_or(|current: &DiagramQualityMetrics| {
                    metrics.encoded_score < current.encoded_score
                }) {
                    best = Some(metrics);
                }
            }
        }
        DiagramOracleReport {
            status: if best.is_some() {
                CpSolveStatus::Optimal
            } else {
                CpSolveStatus::Infeasible
            },
            metrics: best,
            feasible_count,
            assignments_visited,
        }
    }

    fn add_hard_conflicts(&self, builder: &mut ModelBuilder) {
        for conflict in &self.hard_conflicts {
            builder.add_forbidden_pair(
                candidate_ref(conflict.left_item, conflict.left_candidate),
                candidate_ref(conflict.right_item, conflict.right_candidate),
            );
        }
    }

    fn selected_from_indexes(&self, indexes: &[usize]) -> Vec<SelectedCandidate<'_>> {
        self.items
            .iter()
            .zip(indexes.iter().copied())
            .map(|(item, index)| SelectedCandidate {
                item,
                candidate: &item.candidates[index],
            })
            .collect()
    }
}

fn assignment_space_size(cardinalities: &[usize]) -> u64 {
    cardinalities
        .iter()
        .copied()
        .map(usize_to_u64)
        .fold(1, u64::saturating_mul)
}

fn usize_to_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

#[derive(Copy, Clone)]
struct SelectedCandidate<'fixture> {
    item: &'fixture DiagramItem,
    candidate: &'fixture DiagramCandidate,
}

impl DiagramItem {
    fn candidate(&self, id: &EntityId) -> Option<&DiagramCandidate> {
        self.candidates
            .iter()
            .find(|candidate| candidate.id == id.as_str())
    }
}

fn candidate_ref(item: &'static str, candidate: &'static str) -> CandidateRef {
    CandidateRef::new(item, candidate)
}

fn failure(
    kind: DiagramCheckFailureKind,
    item: &'static str,
    candidate: Option<&str>,
    peer: Option<&str>,
    detail: DiagramCheckFailureDetail,
) -> DiagramCheckFailure {
    DiagramCheckFailure {
        kind,
        item: (!item.is_empty()).then(|| EntityId::from(item)),
        candidate: candidate.map(EntityId::from),
        peer: peer.map(EntityId::from),
        detail,
    }
}

#[path = "diagram_layout/checks.rs"]
mod checks;
#[path = "diagram_layout/metrics.rs"]
mod metrics;
