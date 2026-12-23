// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Human-readable labels for typed repair evidence.

use crate::{CandidateRef, EntityId, ModelEntityRef};

use super::RepairEvidence;

impl RepairEvidence {
    /// Creates domain-specific typed evidence.
    #[must_use]
    pub fn domain_label(label: impl Into<String>) -> Self {
        Self::DomainLabel {
            label: label.into(),
        }
    }

    /// Creates backend-specific diagnostic evidence.
    #[must_use]
    pub fn backend_diagnostic(label: impl Into<String>) -> Self {
        Self::BackendDiagnostic {
            label: label.into(),
        }
    }

    /// Stable text label for human-readable reports and set membership checks.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::RepairAssembly { .. }
            | Self::RepairBudget { .. }
            | Self::RepairMode { .. }
            | Self::RepairModel { .. }
            | Self::RepairModelName { .. }
            | Self::RepairItem { .. }
            | Self::RepairCandidate { .. }
            | Self::RepairConflict { .. }
            | Self::RepairCost { .. }
            | Self::RepairTupleCost { .. } => repair_model_evidence_label(self).unwrap_or_default(),
            Self::CandidateSelectionRepairSourceModel { .. }
            | Self::CandidateSelectionRepairInvalidModel { .. }
            | Self::ScopedCandidateSelectionItemCount { .. }
            | Self::ScopedCandidateSelectionCandidateCount { .. }
            | Self::ScopedCandidateSelectionConflictCount { .. }
            | Self::ScopedCandidateSelectionCostCount { .. }
            | Self::ScopedCandidateSelectionTupleCostCount { .. }
            | Self::FrozenCandidateSelectionAssignmentCount { .. }
            | Self::CandidateSelectionFrozenConflictPrunedCandidateCount { .. }
            | Self::CandidateSelectionFrozenConflictPrunedPairCount { .. }
            | Self::CandidateSelectionFrozenConflictPruned { .. }
            | Self::CandidateSelectionRepairEmptyFreeScope
            | Self::CandidateSelectionRepairMissingFreeItem { .. }
            | Self::CandidateSelectionRepairDuplicateFreeItem { .. }
            | Self::CandidateSelectionRepairMissingFrozenItem { .. }
            | Self::CandidateSelectionRepairDuplicateFrozenItem { .. }
            | Self::CandidateSelectionRepairFreeFrozenScopeOverlap { .. }
            | Self::CandidateSelectionRepairMissingFrozenAssignment { .. }
            | Self::CandidateSelectionRepairMissingFrozenCandidate { .. }
            | Self::CandidateSelectionRepairEmptyFreeCandidateSet { .. }
            | Self::CandidateSelectionRepairDomainValidation { .. }
            | Self::CandidateSelectionRepairEmptyDecisionScope
            | Self::CandidateSelectionRepairMissingDecisionItem { .. }
            | Self::CandidateSelectionRepairDuplicateDecisionItem { .. }
            | Self::CandidateSelectionRepairDuplicateFrozenDecisionItem { .. }
            | Self::CandidateSelectionRepairDecisionFrozenScopeOverlap { .. }
            | Self::CandidateSelectionRepairMissingFrozenDecisionItem { .. }
            | Self::CandidateSelectionRepairMissingFrozenDecisionAssignment { .. }
            | Self::CandidateSelectionRepairMissingFrozenDecisionCandidate { .. }
            | Self::CandidateSelectionRepairEmptyDecisionCandidateSet { .. }
            | Self::CandidateSelectionRepairUnknownCompoundCandidate { .. }
            | Self::CandidateSelectionRepairDuplicateCompoundCandidate { .. }
            | Self::CandidateSelectionRepairMissingCompoundCandidateMetadata { .. }
            | Self::CandidateSelectionRepairCompoundChangedEntityOutsideScope { .. }
            | Self::CandidateSelectionDecisionItemCount { .. }
            | Self::CandidateSelectionCompoundCandidateMetadataCount { .. }
            | Self::CandidateSelectionCompoundCandidateChangedEntities { .. }
            | Self::CandidateSelectionCompoundCandidateSource { .. }
            | Self::CandidateSelectionCompoundCandidateDirtyRegion { .. } => {
                candidate_selection_evidence_label(self).unwrap_or_default()
            }
            Self::Selector { id } => format!("selector-id:{id}"),
            Self::NeighborhoodReason { reason } => format!("neighborhood-reason:{reason}"),
            Self::DirtyRegion { region } => format!("dirty-region:{region}"),
            Self::SourceLabel { label } => format!("source-label:{label}"),
            Self::DomainLabel { label } => format!("domain-label:{label}"),
            Self::CandidateSelectionRepair { name } => {
                format!("candidate-selection-repair:{name}")
            }
            Self::RepairPoolStatus { .. }
            | Self::RepairPoolRequestedCandidateCount { .. }
            | Self::RepairPoolReturnedCandidateCount { .. }
            | Self::RepairPoolDeduplicatedCandidateCount { .. }
            | Self::RepairPoolEvaluatedCandidateCount { .. }
            | Self::RepairPoolCandidateRank { .. }
            | Self::RepairPoolAssignmentFingerprint { .. } => {
                repair_pool_evidence_label(self).unwrap_or_default()
            }
            Self::HeuristicRepair { name } => format!("heuristic-repair:{name}"),
            Self::BackendDiagnostic { label } => format!("backend-diagnostic:{label}"),
            Self::Backend { evidence } => evidence.label(),
            Self::RepairBackendDispatch {
                selected_backend,
                reason,
            } => match reason {
                super::RepairBackendDispatchReason::Forced => {
                    format!("repair-backend-dispatch:slot-{selected_backend}:forced")
                }
                super::RepairBackendDispatchReason::PreferredSupported { preferred_backend } => {
                    format!(
                        "repair-backend-dispatch:slot-{selected_backend}:preferred-supported:slot-{preferred_backend}"
                    )
                }
                super::RepairBackendDispatchReason::PreferredUnsupported {
                    preferred_backend,
                    issues,
                } => format!(
                    "repair-backend-dispatch:slot-{selected_backend}:preferred-unsupported:slot-{preferred_backend}:issues:{}",
                    issues.len()
                ),
            },
            Self::LnsFilteredOutOfNeighborhoodAssignments { count } => {
                format!("lns-filtered-out-of-neighborhood-assignments:{count}")
            }
            Self::RepairAssignmentScoped { ignored_count } => {
                format!("repair-assignment-scoped:{ignored_count}")
            }
        }
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only repair model evidence"
)]
fn repair_model_evidence_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::RepairAssembly { name } => Some(format!("repair-assembly:{name}")),
        RepairEvidence::RepairBudget { budget } => {
            Some(format!("repair-budget:{}", budget.label()))
        }
        RepairEvidence::RepairMode { mode } => Some(format!("repair-mode:{mode:?}")),
        RepairEvidence::RepairModel { kind } => Some(kind.as_ref().map_or_else(
            || "repair-model:none".to_owned(),
            |model_kind| format!("repair-model:{}", model_kind.label()),
        )),
        RepairEvidence::RepairModelName { name } => Some(format!("repair-model-name:{name}")),
        RepairEvidence::RepairItem { item } => Some(format!("repair-item:{item}")),
        RepairEvidence::RepairCandidate { item, candidate } => {
            Some(format!("repair-candidate:{item}:{candidate}"))
        }
        RepairEvidence::RepairConflict { left, right } => Some(format!(
            "repair-conflict:{}:{}|{}:{}",
            left.item, left.candidate, right.item, right.candidate,
        )),
        RepairEvidence::RepairCost { feature, candidate } => Some(format!(
            "repair-cost:{feature}:{}:{}",
            candidate.item, candidate.candidate,
        )),
        RepairEvidence::RepairTupleCost {
            feature,
            candidates,
        } => Some(format!(
            "repair-tuple-cost:{feature}:{}",
            candidate_tuple_label(candidates),
        )),
        _ => None,
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only repair-pool evidence"
)]
fn repair_pool_evidence_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::RepairPoolStatus { status } => {
            Some(format!("repair-pool-status:{}", status.label()))
        }
        RepairEvidence::RepairPoolRequestedCandidateCount { count } => {
            Some(format!("repair-pool-requested-candidates:{count}"))
        }
        RepairEvidence::RepairPoolReturnedCandidateCount { count } => {
            Some(format!("repair-pool-returned-candidates:{count}"))
        }
        RepairEvidence::RepairPoolDeduplicatedCandidateCount { count } => {
            Some(format!("repair-pool-deduplicated-candidates:{count}"))
        }
        RepairEvidence::RepairPoolEvaluatedCandidateCount { count } => {
            Some(format!("repair-pool-evaluated-candidates:{count}"))
        }
        RepairEvidence::RepairPoolCandidateRank { candidate, rank } => {
            Some(format!("repair-pool-candidate-rank:{candidate}:{rank}"))
        }
        RepairEvidence::RepairPoolAssignmentFingerprint {
            candidate,
            fingerprint,
        } => Some(format!(
            "repair-pool-assignment-fingerprint:{candidate}:{fingerprint}"
        )),
        _ => None,
    }
}

fn candidate_selection_evidence_label(evidence: &RepairEvidence) -> Option<String> {
    candidate_selection_scoped_model_label(evidence)
        .or_else(|| candidate_selection_pruning_label(evidence))
        .or_else(|| candidate_selection_repair_failure_label(evidence))
        .or_else(|| candidate_selection_compound_metadata_label(evidence))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only candidate-selection scoped-model evidence"
)]
fn candidate_selection_scoped_model_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::CandidateSelectionRepairSourceModel { name } => {
            Some(format!("candidate-selection-repair-source-model:{name}"))
        }
        RepairEvidence::ScopedCandidateSelectionItemCount { count } => {
            Some(format!("scoped-candidate-selection-items:{count}"))
        }
        RepairEvidence::ScopedCandidateSelectionCandidateCount { count } => {
            Some(format!("scoped-candidate-selection-candidates:{count}"))
        }
        RepairEvidence::ScopedCandidateSelectionConflictCount { count } => {
            Some(format!("scoped-candidate-selection-conflicts:{count}"))
        }
        RepairEvidence::ScopedCandidateSelectionCostCount { count } => {
            Some(format!("scoped-candidate-selection-costs:{count}"))
        }
        RepairEvidence::ScopedCandidateSelectionTupleCostCount { count } => {
            Some(format!("scoped-candidate-selection-tuple-costs:{count}"))
        }
        RepairEvidence::FrozenCandidateSelectionAssignmentCount { count } => {
            Some(format!("frozen-candidate-selection-assignments:{count}"))
        }
        RepairEvidence::CandidateSelectionDecisionItemCount { count } => {
            Some(format!("candidate-selection-decision-items:{count}"))
        }
        _ => None,
    }
}

fn candidate_tuple_label(candidates: &[crate::CandidateRef]) -> String {
    candidates
        .iter()
        .map(|candidate| ModelEntityRef::from(candidate.clone()).to_string())
        .collect::<Vec<_>>()
        .join("|")
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only candidate-selection pruning evidence"
)]
fn candidate_selection_pruning_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::CandidateSelectionFrozenConflictPrunedCandidateCount { count } => Some(
            format!("candidate-selection-frozen-conflict-pruned-candidates:{count}"),
        ),
        RepairEvidence::CandidateSelectionFrozenConflictPrunedPairCount { count } => Some(format!(
            "candidate-selection-frozen-conflict-pruned-pairs:{count}"
        )),
        RepairEvidence::CandidateSelectionFrozenConflictPruned { pruned, frozen } => Some(format!(
            "candidate-selection-frozen-conflict-pruned:{}:{}|{}:{}",
            pruned.item, pruned.candidate, frozen.item, frozen.candidate,
        )),
        _ => None,
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only compound-candidate metadata evidence"
)]
fn candidate_selection_compound_metadata_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::CandidateSelectionCompoundCandidateMetadataCount { count } => Some(
            format!("candidate-selection-compound-candidate-metadata:{count}"),
        ),
        RepairEvidence::CandidateSelectionCompoundCandidateChangedEntities {
            candidate,
            changed_entities,
        } => Some(format!(
            "candidate-selection-compound-candidate-changed-entities:{}:{}:{}",
            candidate.item,
            candidate.candidate,
            entity_ids_label(changed_entities),
        )),
        RepairEvidence::CandidateSelectionCompoundCandidateSource { candidate, label } => {
            Some(format!(
                "candidate-selection-compound-candidate-source:{}:{}:{label}",
                candidate.item, candidate.candidate,
            ))
        }
        RepairEvidence::CandidateSelectionCompoundCandidateDirtyRegion { candidate, region } => {
            Some(format!(
                "candidate-selection-compound-candidate-dirty-region:{}:{}:{region}",
                candidate.item, candidate.candidate,
            ))
        }
        _ => None,
    }
}

fn candidate_selection_repair_failure_label(evidence: &RepairEvidence) -> Option<String> {
    candidate_selection_invalid_model_label(evidence)
        .or_else(|| candidate_selection_free_scope_failure_label(evidence))
        .or_else(|| candidate_selection_decision_scope_failure_label(evidence))
        .or_else(|| candidate_selection_compound_failure_label(evidence))
        .or_else(|| candidate_selection_domain_failure_label(evidence))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only typed invalid-model evidence"
)]
fn candidate_selection_invalid_model_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::CandidateSelectionRepairInvalidModel { cause } => Some(format!(
            "candidate-selection-repair-invalid-model:{cause:?}"
        )),
        _ => None,
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only free/frozen scope repair failures"
)]
fn candidate_selection_free_scope_failure_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::CandidateSelectionRepairEmptyFreeScope => {
            Some("candidate-selection-repair-empty-free-scope".to_owned())
        }
        RepairEvidence::CandidateSelectionRepairMissingFreeItem { item } => Some(format!(
            "candidate-selection-repair-missing-free-item:{item}"
        )),
        RepairEvidence::CandidateSelectionRepairDuplicateFreeItem { item } => Some(format!(
            "candidate-selection-repair-duplicate-free-item:{item}"
        )),
        RepairEvidence::CandidateSelectionRepairMissingFrozenItem { item } => Some(format!(
            "candidate-selection-repair-missing-frozen-item:{item}"
        )),
        RepairEvidence::CandidateSelectionRepairDuplicateFrozenItem { item } => Some(format!(
            "candidate-selection-repair-duplicate-frozen-item:{item}"
        )),
        RepairEvidence::CandidateSelectionRepairFreeFrozenScopeOverlap { item } => Some(format!(
            "candidate-selection-repair-free-frozen-overlap:{item}"
        )),
        RepairEvidence::CandidateSelectionRepairMissingFrozenAssignment { item } => Some(format!(
            "candidate-selection-repair-missing-frozen-assignment:{item}"
        )),
        RepairEvidence::CandidateSelectionRepairMissingFrozenCandidate { item, candidate } => Some(
            format!("candidate-selection-repair-missing-frozen-candidate:{item}:{candidate}"),
        ),
        RepairEvidence::CandidateSelectionRepairEmptyFreeCandidateSet { item } => Some(format!(
            "candidate-selection-repair-empty-free-candidate-set:{item}"
        )),
        _ => None,
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only decision-scope repair failures"
)]
fn candidate_selection_decision_scope_failure_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::CandidateSelectionRepairDomainValidation { .. } => {
            candidate_selection_domain_failure_label(evidence)
        }
        RepairEvidence::CandidateSelectionRepairEmptyDecisionScope => {
            Some("candidate-selection-repair-empty-decision-scope".to_owned())
        }
        RepairEvidence::CandidateSelectionRepairMissingDecisionItem { item } => Some(format!(
            "candidate-selection-repair-missing-decision-item:{item}"
        )),
        RepairEvidence::CandidateSelectionRepairDuplicateDecisionItem { item } => Some(format!(
            "candidate-selection-repair-duplicate-decision-item:{item}"
        )),
        RepairEvidence::CandidateSelectionRepairDuplicateFrozenDecisionItem { item } => Some(
            format!("candidate-selection-repair-duplicate-frozen-decision-item:{item}"),
        ),
        RepairEvidence::CandidateSelectionRepairDecisionFrozenScopeOverlap { item } => Some(
            format!("candidate-selection-repair-decision-frozen-overlap:{item}"),
        ),
        RepairEvidence::CandidateSelectionRepairMissingFrozenDecisionItem { item } => Some(
            format!("candidate-selection-repair-missing-frozen-decision-item:{item}"),
        ),
        RepairEvidence::CandidateSelectionRepairMissingFrozenDecisionAssignment { item } => Some(
            format!("candidate-selection-repair-missing-frozen-decision-assignment:{item}"),
        ),
        RepairEvidence::CandidateSelectionRepairMissingFrozenDecisionCandidate {
            item,
            candidate,
        } => Some(format!(
            "candidate-selection-repair-missing-frozen-decision-candidate:{item}:{candidate}"
        )),
        RepairEvidence::CandidateSelectionRepairEmptyDecisionCandidateSet { item } => Some(
            format!("candidate-selection-repair-empty-decision-candidate-set:{item}"),
        ),
        _ => None,
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only compound-metadata repair failures"
)]
fn candidate_selection_compound_failure_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::CandidateSelectionRepairUnknownCompoundCandidate { candidate } => {
            Some(format!(
                "candidate-selection-repair-unknown-compound-candidate:{}:{}",
                candidate.item, candidate.candidate,
            ))
        }
        RepairEvidence::CandidateSelectionRepairDuplicateCompoundCandidate { candidate } => {
            Some(format!(
                "candidate-selection-repair-duplicate-compound-candidate:{}:{}",
                candidate.item, candidate.candidate,
            ))
        }
        RepairEvidence::CandidateSelectionRepairMissingCompoundCandidateMetadata { candidate } => {
            Some(format!(
                "candidate-selection-repair-missing-compound-candidate-metadata:{}:{}",
                candidate.item, candidate.candidate,
            ))
        }
        RepairEvidence::CandidateSelectionRepairCompoundChangedEntityOutsideScope {
            candidate,
            entity,
        } => Some(format!(
            "candidate-selection-repair-compound-changed-entity-outside-scope:{}:{}:{entity}",
            candidate.item, candidate.candidate,
        )),
        _ => None,
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "helper intentionally labels only domain-validator repair failures"
)]
fn candidate_selection_domain_failure_label(evidence: &RepairEvidence) -> Option<String> {
    match evidence {
        RepairEvidence::CandidateSelectionRepairDomainValidation {
            key,
            severity,
            entity_ids,
            candidate_refs,
        } => Some(format!(
            "candidate-selection-repair-domain-validation:{key}:{severity}:entities={}:candidates={}",
            entity_ids_label(entity_ids),
            candidate_refs_label(candidate_refs),
        )),
        _ => None,
    }
}

fn entity_ids_label(entity_ids: &[EntityId]) -> String {
    entity_ids
        .iter()
        .map(EntityId::as_str)
        .collect::<Vec<_>>()
        .join(",")
}

fn candidate_refs_label(candidate_refs: &[CandidateRef]) -> String {
    candidate_refs
        .iter()
        .map(|candidate_ref| format!("{}:{}", candidate_ref.item, candidate_ref.candidate))
        .collect::<Vec<_>>()
        .join(",")
}
