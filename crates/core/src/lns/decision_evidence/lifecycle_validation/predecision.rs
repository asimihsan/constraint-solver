// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validation of append-only predecision records.

use std::collections::{BTreeMap, BTreeSet};

use super::super::{
    LnsDecisionEvent, LnsDecisionStreamError, LnsStepDecisionIdentity, LnsStepDecisionOutcome,
    event_access,
};
use crate::{
    DecisionRecordOrdinal, LnsOperatorAction, OperatorSelectionVisitOccurrence,
    OperatorVisitParent, PredecisionSearchConfigurationDomain, PredecisionStateRef,
    SearchStateVisitIdentity,
};

#[derive(Clone)]
struct NeighborhoodAttempt {
    record_ordinal: DecisionRecordOrdinal,
    occurrence: OperatorSelectionVisitOccurrence,
    action: LnsOperatorAction,
}

struct NeighborhoodVisit<'event> {
    record_ordinal: DecisionRecordOrdinal,
    step: &'event LnsStepDecisionIdentity,
    occurrence: &'event OperatorSelectionVisitOccurrence,
    action: &'event LnsOperatorAction,
    source_visit: &'event SearchStateVisitIdentity,
    selected: bool,
}

#[derive(Clone)]
struct Chain {
    stage: u8,
    state: PredecisionStateRef,
    action: Option<LnsOperatorAction>,
    eligible_actions: Vec<LnsOperatorAction>,
    operator_record_ordinal: DecisionRecordOrdinal,
    last_occurrence: Option<OperatorSelectionVisitOccurrence>,
    attempts: Vec<NeighborhoodAttempt>,
}

#[expect(
    clippy::too_many_lines,
    reason = "closed per-branch predecision state machine"
)]
pub(super) fn validate(
    events: &[LnsDecisionEvent],
    effective_config_id: &str,
    stream_run_id: &str,
) -> Result<(), LnsDecisionStreamError> {
    // Build the canonical ordinal table before resolving parent anchors. A parent
    // may refer to any earlier event family, not only another predecision event.
    let mut ordinals = BTreeSet::new();
    let mut step_outcomes = Vec::new();
    let mut neighborhood_visits = Vec::new();
    for event in events {
        event_access::ensure_event_run(event, stream_run_id)?;
        let ordinal = event_access::record_ordinal(event);
        if !ordinals.insert(ordinal) {
            return Err(LnsDecisionStreamError::InvalidDecisionRecordOrdinal);
        }
        if let LnsDecisionEvent::StepDecision(record) = event {
            step_outcomes.push((
                record.record_ordinal,
                record.identity.clone(),
                record.outcome.clone(),
            ));
        }
        if let LnsDecisionEvent::OperatorVisit(record) = event
            && let OperatorVisitParent::Neighborhood {
                step,
                occurrence,
                selection_record,
                action,
                source_visit,
            } = &record.parent
        {
            neighborhood_visits.push(NeighborhoodVisit {
                record_ordinal: record.record_ordinal,
                step,
                occurrence,
                action,
                source_visit,
                selected: selection_record.selected,
            });
        }
    }

    let mut previous = None;
    let mut run_start: Option<PredecisionSearchConfigurationDomain> = None;
    let mut run_start_branch: Option<String> = None;
    let mut selected: Option<String> = None;
    let mut chains: BTreeMap<(String, LnsStepDecisionIdentity), Chain> = BTreeMap::new();
    let mut branch_parents: BTreeMap<String, Option<DecisionRecordOrdinal>> = BTreeMap::new();
    let mut has_predecision = false;

    for event in events {
        let LnsDecisionEvent::Predecision(record) = event else {
            continue;
        };
        has_predecision = true;
        record
            .validate()
            .map_err(|source| LnsDecisionStreamError::InvalidPredecisionEvent { source })?;
        let ordinal = record.record_ordinal();
        let observer_ordinal = record.context().observer_ordinal;
        if previous.is_some_and(|last| observer_ordinal <= last) {
            return Err(LnsDecisionStreamError::InvalidPredecisionObserverOrdinal);
        }
        previous = Some(observer_ordinal);
        let context = record.context();

        // The branch's parent anchor is immutable, including an explicit None.
        match branch_parents.entry(context.branch_id.clone()) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(context.parent_event_ordinal);
            }
            std::collections::btree_map::Entry::Occupied(entry)
                if *entry.get() != context.parent_event_ordinal =>
            {
                return Err(LnsDecisionStreamError::InvalidPredecisionSequence);
            }
            std::collections::btree_map::Entry::Occupied(_) => {}
        }
        if let Some(parent) = context.parent_event_ordinal
            && (parent >= ordinal || !ordinals.contains(&parent))
        {
            return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
        }

        match record.as_ref() {
            super::super::predecision::LnsPredecisionEvent::RunStart(entry) => {
                if run_start.is_some() {
                    return Err(LnsDecisionStreamError::InvalidPredecisionSequence);
                }
                if entry.state.visit() != &context.visit {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                run_start_branch = Some(context.branch_id.clone());
                run_start = Some(entry.domain.clone());
            }
            super::super::predecision::LnsPredecisionEvent::ConfigurationSelected(entry) => {
                if selected.is_some() || effective_config_id != entry.effective_config_id {
                    return Err(LnsDecisionStreamError::InvalidPredecisionSequence);
                }
                let Some(domain) = run_start.as_ref() else {
                    return Err(LnsDecisionStreamError::MissingPredecisionJoin);
                };
                if run_start_branch.as_deref() != Some(context.branch_id.as_str())
                    || entry.state != *domain.state()
                    || entry.state.visit() != &context.visit
                    || entry.selection.validate_against(domain).is_err()
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                selected = Some(entry.effective_config_id.clone());
            }
            super::super::predecision::LnsPredecisionEvent::OperatorDomain(entry) => {
                if run_start_branch.as_deref() != Some(context.branch_id.as_str())
                    || selected.as_deref() != Some(entry.effective_config_id.as_str())
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                let key = (context.branch_id.clone(), entry.state.coordinate().clone());
                let eligible_actions = entry
                    .domain
                    .entries()
                    .iter()
                    .filter(|row| row.eligibility.is_eligible())
                    .map(|row| row.action.clone())
                    .collect();
                if chains.get(&key).is_some_and(|chain| chain.stage != 6) {
                    return Err(LnsDecisionStreamError::InvalidPredecisionSequence);
                }
                chains.insert(
                    key,
                    Chain {
                        stage: 3,
                        state: entry.state.clone(),
                        action: None,
                        eligible_actions,
                        operator_record_ordinal: ordinal,
                        last_occurrence: None,
                        attempts: Vec::new(),
                    },
                );
            }
            super::super::predecision::LnsPredecisionEvent::NeighborhoodDomain(entry) => {
                if run_start_branch.as_deref() != Some(context.branch_id.as_str())
                    || selected.as_deref() != Some(entry.effective_config_id.as_str())
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                let key = (context.branch_id.clone(), entry.state.coordinate().clone());
                let Some(chain) = chains.get_mut(&key) else {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                };
                if chain.stage != 3 && chain.stage != 4 {
                    return Err(LnsDecisionStreamError::InvalidPredecisionSequence);
                }
                if chain.state != entry.state
                    || chain
                        .last_occurrence
                        .as_ref()
                        .is_some_and(|last| entry.occurrence <= *last)
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                if entry.domain.selected_action != entry.selected_action
                    || !chain.eligible_actions.contains(&entry.selected_action)
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                chain.stage = 4;
                chain.action = Some(entry.selected_action.clone());
                chain.last_occurrence = Some(entry.occurrence.clone());
                chain.attempts.push(NeighborhoodAttempt {
                    record_ordinal: ordinal,
                    occurrence: entry.occurrence.clone(),
                    action: entry.selected_action.clone(),
                });
            }
            super::super::predecision::LnsPredecisionEvent::RepairDomain(entry) => {
                if run_start_branch.as_deref() != Some(context.branch_id.as_str())
                    || selected.as_deref() != Some(entry.effective_config_id.as_str())
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                let key = (context.branch_id.clone(), entry.state.coordinate().clone());
                let Some(chain) = chains.get_mut(&key) else {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                };
                if chain.stage != 4
                    || chain.state != entry.state
                    || chain.action.as_ref() != Some(&entry.selected_action)
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                chain.stage = 5;
            }
            super::super::predecision::LnsPredecisionEvent::ProposalPool(entry) => {
                if run_start_branch.as_deref() != Some(context.branch_id.as_str())
                    || selected.as_deref() != Some(entry.effective_config_id.as_str())
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                let key = (context.branch_id.clone(), entry.state.coordinate().clone());
                let Some(chain) = chains.get_mut(&key) else {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                };
                if chain.stage != 5
                    || chain.state != entry.state
                    || chain.action.as_ref() != Some(&entry.selected_action)
                {
                    return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
                }
                chain.stage = 6;
            }
        }
    }

    if !has_predecision {
        return Ok(());
    }
    if selected.is_none() {
        return Err(LnsDecisionStreamError::MissingPredecisionJoin);
    }

    for chain in chains.values() {
        validate_operator_visit_joins(chain, &neighborhood_visits)?;
        let terminal = match chain.stage {
            6 => true,
            3 if chain.eligible_actions.is_empty() => true,
            3 => has_later_outcome(&step_outcomes, chain, |outcome| {
                matches!(
                    outcome,
                    LnsStepDecisionOutcome::Ineligible | LnsStepDecisionOutcome::NoOperatorProposal
                )
            }),
            4 => has_later_outcome(&step_outcomes, chain, |outcome| {
                matches!(
                    outcome,
                    LnsStepDecisionOutcome::NoOperatorProposal
                        | LnsStepDecisionOutcome::NoProposal(_)
                )
            }),
            5 => has_later_outcome(&step_outcomes, chain, |outcome| {
                matches!(outcome, LnsStepDecisionOutcome::NoProposal(_))
            }),
            _ => false,
        };
        if !terminal {
            return Err(LnsDecisionStreamError::InvalidPredecisionSequence);
        }
    }
    Ok(())
}

fn validate_operator_visit_joins(
    chain: &Chain,
    visits: &[NeighborhoodVisit<'_>],
) -> Result<(), LnsDecisionStreamError> {
    let matching = visits
        .iter()
        .filter(|visit| visit.step == chain.state.coordinate())
        .collect::<Vec<_>>();
    if matching.len() != chain.attempts.len() {
        return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
    }
    for (attempt, visit) in chain.attempts.iter().zip(&matching) {
        if visit.record_ordinal <= attempt.record_ordinal
            || visit.occurrence != &attempt.occurrence
            || visit.action != &attempt.action
            || visit.source_visit != chain.state.visit()
        {
            return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
        }
    }
    let selected = matching
        .iter()
        .filter(|visit| visit.selected)
        .copied()
        .collect::<Vec<_>>();
    match chain.stage {
        5.. => {
            let [selected_visit] = selected.as_slice() else {
                return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
            };
            if !selected_matches_chain(selected_visit, chain) {
                return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
            }
        }
        4 => {
            if selected.len() > 1
                || selected
                    .first()
                    .is_some_and(|visit| !selected_matches_chain(visit, chain))
            {
                return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
            }
        }
        _ if !selected.is_empty() => {
            return Err(LnsDecisionStreamError::InvalidPredecisionJoin);
        }
        _ => {}
    }
    Ok(())
}

fn selected_matches_chain(selected: &NeighborhoodVisit<'_>, chain: &Chain) -> bool {
    chain.action.as_ref() == Some(selected.action)
        && Some(selected.occurrence.clone()) == chain.last_occurrence
}

fn has_later_outcome(
    step_outcomes: &[(
        DecisionRecordOrdinal,
        LnsStepDecisionIdentity,
        LnsStepDecisionOutcome,
    )],
    chain: &Chain,
    predicate: impl Fn(&LnsStepDecisionOutcome) -> bool,
) -> bool {
    step_outcomes.iter().any(|(ordinal, identity, outcome)| {
        *ordinal > chain.operator_record_ordinal
            && identity == chain.state.coordinate()
            && predicate(outcome)
    })
}
