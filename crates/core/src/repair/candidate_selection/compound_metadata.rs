// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validation and evidence for compound repair candidate metadata.

#![allow(
    clippy::pub_with_shorthand,
    reason = "rustfmt rewrites pub(in super) to pub(super), while plain pub would leak helper functions"
)]

use std::collections::BTreeSet;

use crate::{CandidateRef, CandidateSelectionProblem, EntityId, RepairEvidence};

use super::{CandidateSelectionRepairAssemblyError, CompoundRepairCandidate};

pub(super) fn validate_compound_candidates(
    full_problem: &CandidateSelectionProblem,
    scoped_problem: &CandidateSelectionProblem,
    free_entities: &[EntityId],
    explicit_metadata_required: bool,
    metadata: &[CompoundRepairCandidate],
) -> Result<Vec<CompoundRepairCandidate>, CandidateSelectionRepairAssemblyError> {
    if metadata.is_empty() && !explicit_metadata_required {
        return Ok(Vec::new());
    }

    let full_candidates = candidate_refs(full_problem);
    let scoped_candidates = candidate_refs(scoped_problem);
    let free_entity_set: BTreeSet<_> = free_entities.iter().collect();
    let mut seen = BTreeSet::new();
    let mut candidates = Vec::with_capacity(metadata.len());
    for candidate_metadata in metadata {
        if !full_candidates.contains(&candidate_metadata.candidate) {
            return Err(
                CandidateSelectionRepairAssemblyError::UnknownCompoundCandidate {
                    candidate: candidate_metadata.candidate.clone(),
                },
            );
        }
        if !seen.insert(candidate_metadata.candidate.clone()) {
            return Err(
                CandidateSelectionRepairAssemblyError::DuplicateCompoundCandidate {
                    candidate: candidate_metadata.candidate.clone(),
                },
            );
        }
        if !scoped_candidates.contains(&candidate_metadata.candidate) {
            continue;
        }
        for entity in &candidate_metadata.changed_entities {
            if !free_entity_set.contains(entity) {
                return Err(
                    CandidateSelectionRepairAssemblyError::CompoundChangedEntityOutsideScope {
                        candidate: candidate_metadata.candidate.clone(),
                        entity: entity.clone(),
                    },
                );
            }
        }
        candidates.push(normalized_compound_candidate(candidate_metadata.clone()));
    }
    if explicit_metadata_required || !metadata.is_empty() {
        for candidate in scoped_candidates {
            if !seen.contains(&candidate) {
                return Err(
                    CandidateSelectionRepairAssemblyError::MissingCompoundCandidateMetadata {
                        candidate,
                    },
                );
            }
        }
    }
    candidates.sort_by(|left, right| left.candidate.cmp(&right.candidate));
    Ok(candidates)
}

pub(super) fn compound_candidate_evidence(
    candidates: &[CompoundRepairCandidate],
) -> Vec<RepairEvidence> {
    let mut evidence = Vec::new();
    if !candidates.is_empty() {
        evidence.push(RepairEvidence::CandidateSelectionDecisionItemCount {
            count: crate::repair::evidence_count(decision_item_count(candidates)),
        });
        evidence.push(
            RepairEvidence::CandidateSelectionCompoundCandidateMetadataCount {
                count: crate::repair::evidence_count(candidates.len()),
            },
        );
    }
    for candidate in candidates {
        evidence.push(
            RepairEvidence::CandidateSelectionCompoundCandidateChangedEntities {
                candidate: candidate.candidate.clone(),
                changed_entities: candidate.changed_entities.clone(),
            },
        );
        evidence.extend(candidate.source_labels.iter().cloned().map(|label| {
            RepairEvidence::CandidateSelectionCompoundCandidateSource {
                candidate: candidate.candidate.clone(),
                label,
            }
        }));
        evidence.extend(candidate.dirty_regions.iter().cloned().map(|region| {
            RepairEvidence::CandidateSelectionCompoundCandidateDirtyRegion {
                candidate: candidate.candidate.clone(),
                region,
            }
        }));
    }
    evidence
}

fn candidate_refs(problem: &CandidateSelectionProblem) -> BTreeSet<CandidateRef> {
    problem
        .items
        .iter()
        .flat_map(|item| {
            item.candidates
                .iter()
                .map(move |candidate| CandidateRef::new(item.id.clone(), candidate.id.clone()))
        })
        .collect()
}

fn normalized_compound_candidate(
    mut candidate: CompoundRepairCandidate,
) -> CompoundRepairCandidate {
    candidate.changed_entities.sort();
    candidate.changed_entities.dedup();
    candidate.source_labels.sort();
    candidate.source_labels.dedup();
    candidate.dirty_regions.sort();
    candidate.dirty_regions.dedup();
    candidate
}

fn decision_item_count(candidates: &[CompoundRepairCandidate]) -> usize {
    candidates
        .iter()
        .map(|candidate| candidate.candidate.item.clone())
        .collect::<BTreeSet<_>>()
        .len()
}
