// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Pre-LNS operator/selection lifecycle join validation.

use crate::{
    LnsDecisionStreamError, OperatorVisitParent, PreLnsNoSelectionReason, PreLnsSelectionRecord,
};

use super::support::{RealizedOperatorVisits, mint};

#[expect(
    clippy::too_many_arguments,
    reason = "each mutable lifecycle authority remains explicit"
)]
pub(super) fn validate_transition(
    record: &crate::PreLnsSelectionTransition,
    run_id: &str,
    before_ordinary_steps: bool,
    pending: &mut Option<crate::OperatorVisitEvent>,
    source: &mut crate::SearchSource,
    live_score: &mut crate::EvaluatedScore,
    live_fingerprint: &mut Option<crate::StateFingerprint>,
    last_minted: &mut crate::SearchStateVisitIdentity,
    realized: &mut RealizedOperatorVisits,
) -> Result<(), LnsDecisionStreamError> {
    let Some(visit) = pending.take() else {
        return Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition);
    };
    if record.schema_version != crate::PRE_LNS_SELECTION_TRANSITION_SCHEMA_VERSION
        || !before_ordinary_steps
    {
        return Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition);
    }
    match &record.selection {
        PreLnsSelectionRecord::Selected {
            schema_version,
            source_visit,
            origin,
            score,
            ledger,
        } => {
            let Some(realized_visit) = realized.get_mut(&visit.id) else {
                return Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition);
            };
            let Some(resulting_visit) = record.resulting_visit.as_ref() else {
                return Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition);
            };
            if *schema_version != crate::PRE_LNS_SELECTION_SCHEMA_VERSION
                || source_visit != source.live()
                || origin.run_id != run_id
                || origin.producing_operator_visit != visit.id
                || score != &record.resulting_score
                || realized_visit.expected_count() != 1
                || realized_visit.observed_count() != 0
                || realized_visit.domain_evidence() != origin.domain_evidence
                || !matches!(realized_visit.parent(), OperatorVisitParent::PreLns { .. })
                || !ledger_is_valid(ledger, &visit, Some(origin))
            {
                return Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition);
            }
            mint(last_minted, resulting_visit)?;
            source.advance_live(resulting_visit.clone());
            live_score.clone_from(&record.resulting_score);
            live_fingerprint.clone_from(&record.resulting_fingerprint);
            realized_visit.set_observed_count(1);
        }
        PreLnsSelectionRecord::NoSelection {
            schema_version,
            source_visit,
            producing_operator_visit,
            reason,
            ledger,
        } => {
            if *schema_version != crate::PRE_LNS_SELECTION_SCHEMA_VERSION
                || source_visit != source.live()
                || producing_operator_visit != &visit.id
                || record.resulting_visit.is_some()
                || record.resulting_score != *live_score
                || !outcome_matches(*reason, &visit.outcome)
                || !reason_matches_ledger(*reason, ledger)
                || !ledger_is_valid(ledger, &visit, None)
            {
                return Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition);
            }
        }
    }
    Ok(())
}

fn ledger_is_valid(
    ledger: &crate::PreLnsCandidateLedger,
    visit: &crate::OperatorVisitEvent,
    selected_origin: Option<&crate::PreLnsCandidateOrigin>,
) -> bool {
    let Ok(entry_count) = u64::try_from(ledger.entries.len()) else {
        return false;
    };
    let returned = visit
        .pre_lns_work
        .as_ref()
        .map(|work| work.draft_attempts.returned);
    if entry_count != ledger.normalized_draft_count
        || returned != Some(ledger.normalized_draft_count)
    {
        return false;
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut trial_count = 0_u64;
    let mut selected_entries = Vec::new();
    for (index, entry) in ledger.entries.iter().enumerate() {
        let Ok(rank) = u64::try_from(index) else {
            return false;
        };
        if entry.candidate_rank != rank
            || entry.candidate_id.is_empty()
            || !ids.insert(&entry.candidate_id)
        {
            return false;
        }
        if !matches!(entry.outcome, crate::PreLnsCandidateLedgerOutcome::Identity) {
            trial_count = match trial_count.checked_add(1) {
                Some(value) => value,
                None => return false,
            };
            if matches!(
                entry.outcome,
                crate::PreLnsCandidateLedgerOutcome::Trial { selected: true, .. }
            ) {
                selected_entries.push(entry);
            }
        }
    }
    if trial_count != ledger.trial_apply_count {
        return false;
    }
    selected_origin.map_or_else(
        || selected_entries.is_empty(),
        |origin| {
            selected_entries.len() == 1
                && selected_entries[0].candidate_rank == origin.candidate_rank
                && selected_entries[0].candidate_id == origin.candidate_id
                && selected_entries[0].assignment_fingerprint == origin.assignment_fingerprint
                && selected_entries[0].domain_evidence == origin.domain_evidence
                && matches!(
                    selected_entries[0].outcome,
                    crate::PreLnsCandidateLedgerOutcome::Trial {
                        strict_improvement: true,
                        selected: true,
                        ..
                    }
                )
        },
    )
}

fn reason_matches_ledger(
    reason: PreLnsNoSelectionReason,
    ledger: &crate::PreLnsCandidateLedger,
) -> bool {
    use crate::PreLnsCandidateLedgerOutcome as Outcome;
    match reason {
        PreLnsNoSelectionReason::EmptyBatch => ledger.entries.is_empty(),
        PreLnsNoSelectionReason::IdentityOnly => {
            !ledger.entries.is_empty()
                && ledger
                    .entries
                    .iter()
                    .all(|entry| matches!(entry.outcome, Outcome::Identity))
        }
        PreLnsNoSelectionReason::AllTrialsRefused => {
            ledger.trial_apply_count > 0
                && ledger.entries.iter().all(|entry| {
                    matches!(entry.outcome, Outcome::Identity | Outcome::Refused { .. })
                })
        }
        PreLnsNoSelectionReason::NoStrictImprovement => {
            ledger
                .entries
                .iter()
                .any(|entry| matches!(entry.outcome, Outcome::Trial { .. }))
                && ledger.entries.iter().all(|entry| {
                    !matches!(
                        entry.outcome,
                        Outcome::Trial {
                            strict_improvement: true,
                            ..
                        }
                    )
                })
        }
        PreLnsNoSelectionReason::Ineligible | PreLnsNoSelectionReason::Incomplete => {
            ledger.entries.is_empty()
        }
    }
}

const fn outcome_matches(
    reason: PreLnsNoSelectionReason,
    outcome: &crate::OperatorVisitOutcome,
) -> bool {
    match reason {
        PreLnsNoSelectionReason::EmptyBatch => matches!(
            outcome,
            crate::OperatorVisitOutcome::EligibleNoProposal {
                reason: crate::OperatorVisitNoProposalReason::EmptyBatch
            }
        ),
        PreLnsNoSelectionReason::IdentityOnly => {
            matches!(outcome, crate::OperatorVisitOutcome::UnchangedNoOp)
        }
        PreLnsNoSelectionReason::NoStrictImprovement
        | PreLnsNoSelectionReason::AllTrialsRefused => matches!(
            outcome,
            crate::OperatorVisitOutcome::EligibleNoProposal {
                reason: crate::OperatorVisitNoProposalReason::AllCandidatesFiltered
            }
        ),
        PreLnsNoSelectionReason::Ineligible => matches!(
            outcome,
            crate::OperatorVisitOutcome::Ineligible {
                reason: crate::OperatorVisitIneligibleReason::ScopeUnavailable
            }
        ),
        PreLnsNoSelectionReason::Incomplete => matches!(
            outcome,
            crate::OperatorVisitOutcome::Unsupported { .. }
                | crate::OperatorVisitOutcome::DeterministicWorkExhausted { .. }
                | crate::OperatorVisitOutcome::Failed { .. }
        ),
    }
}
