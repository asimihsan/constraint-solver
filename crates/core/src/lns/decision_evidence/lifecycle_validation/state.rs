// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! The mutable ledgers used while validating one lifecycle event stream.

use std::collections::{BTreeMap, BTreeSet};

use super::super::{
    LnsProposalDecisionIdentity, LnsStepDecisionIdentity, OperatorVisitSequence,
    RetainedRefinementLineage, SearchSource, SearchStateAuthority, SearchStateVisitIdentity,
    SearchableRestoreKind, SearchableRestoreOutcome,
};
use super::archive::ArchiveReplay;
use super::support::RealizedOperatorVisits;

#[derive(Clone, Copy)]
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "shared with the restore validator"
)]
pub(super) struct PendingFailedRestore {
    pub(super) attempt: u64,
    pub(super) kind: SearchableRestoreKind,
    pub(super) authority: SearchStateAuthority,
    pub(super) outcome: SearchableRestoreOutcome,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LiveSelection {
    RunStart,
    PreLnsSeed,
    CommittedProposal,
}

/// Complete state of the lifecycle validation automaton.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "transition-family modules share one private validation state"
)]
///
/// Keeping these ledgers behind one named value makes it impossible for the
/// event driver to accidentally introduce a second parallel source of truth.
pub(super) struct LifecycleValidationState {
    pub(super) searchable: SearchSource,
    pub(super) last_minted: SearchStateVisitIdentity,
    pub(super) rollbacks: BTreeMap<LnsProposalDecisionIdentity, SearchStateVisitIdentity>,
    pub(super) proposal_sources: BTreeMap<LnsProposalDecisionIdentity, SearchStateVisitIdentity>,
    pub(super) seen_steps: BTreeSet<LnsStepDecisionIdentity>,
    pub(super) active_step: Option<LnsStepDecisionIdentity>,
    pub(super) next_proposal_ordinal: u64,
    pub(super) pending_rollback: Option<LnsProposalDecisionIdentity>,
    pub(super) applied: BTreeSet<LnsProposalDecisionIdentity>,
    pub(super) proposal_results: BTreeMap<LnsProposalDecisionIdentity, SearchStateVisitIdentity>,
    pub(super) trajectory_visits: BTreeSet<SearchStateVisitIdentity>,
    pub(super) committed_trajectory_last_step: Option<LnsStepDecisionIdentity>,
    pub(super) archive: ArchiveReplay,
    pub(super) live_selection: LiveSelection,
    pub(super) restore_attempt: u64,
    pub(super) last_failed_restore: Option<PendingFailedRestore>,
    pub(super) operator_visits: OperatorVisitSequence,
    pub(super) operator_step_sources:
        BTreeMap<LnsStepDecisionIdentity, super::super::lifecycle_model::SearchStateVisitIdentity>,
    pub(super) realized_operator_visits: RealizedOperatorVisits,
    pub(super) refinement_visit_records: Vec<super::super::OperatorVisitEvent>,
    pub(super) refinement_lineage: BTreeMap<crate::RepairCandidateId, RetainedRefinementLineage>,
    pub(super) refinement_lineage_seen: bool,
    pub(super) pending_pre_lns_visit: Option<super::super::OperatorVisitEvent>,
    pub(super) live_score: crate::EvaluatedScore,
    pub(super) live_fingerprint: Option<crate::StateFingerprint>,
}

impl LifecycleValidationState {
    pub(super) fn new(start: &super::super::SearchRunStartedTransition) -> Self {
        Self {
            searchable: SearchSource::Live {
                visit: start.visit.clone(),
            },
            last_minted: start.visit.clone(),
            rollbacks: BTreeMap::new(),
            proposal_sources: BTreeMap::new(),
            seen_steps: BTreeSet::new(),
            active_step: None,
            next_proposal_ordinal: 0,
            pending_rollback: None,
            applied: BTreeSet::new(),
            proposal_results: BTreeMap::new(),
            trajectory_visits: BTreeSet::new(),
            committed_trajectory_last_step: None,
            archive: ArchiveReplay::default(),
            live_selection: LiveSelection::RunStart,
            restore_attempt: 0,
            last_failed_restore: None,
            operator_visits: OperatorVisitSequence::default(),
            operator_step_sources: BTreeMap::new(),
            realized_operator_visits: RealizedOperatorVisits::new(),
            refinement_visit_records: Vec::new(),
            refinement_lineage: BTreeMap::new(),
            refinement_lineage_seen: false,
            pending_pre_lns_visit: None,
            live_score: start.initial_score.clone(),
            live_fingerprint: start.initial_fingerprint.clone(),
        }
    }
}
