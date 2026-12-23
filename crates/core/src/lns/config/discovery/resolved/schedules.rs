// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::super::{
    LnsConfigApplicability as Applicability, LnsConfigDiscoveryError, LnsConfigValue as Value,
    ResolvedLnsConfigOccurrence as Occurrence,
};
use crate::{
    LnsSearchConfig, PreLnsDraftAttemptResetScope, PreLnsOutcomeAction,
    ProposalRefinementDraftAttemptResetScope, ProposalRefinementOutcomeAction,
};

use super::super::schedule::ScheduleFamily;
use super::support::{applicability, collection_path, configured, structured};

pub(super) fn pre_lns_occurrences(
    config: &LnsSearchConfig,
) -> Result<Vec<Occurrence>, LnsConfigDiscoveryError> {
    let mut occurrences = Vec::new();
    for (index, entry) in config.pre_lns_operators.entries.iter().enumerate() {
        schedule_common(
            &mut occurrences,
            ScheduleOccurrence {
                family: ScheduleFamily::PreLns,
                index,
                stable_id: entry.operator_id.as_str(),
                enabled: entry.enabled,
                retained: entry.max_drafts_per_visit,
                draft_attempts: entry.max_draft_attempts_per_invocation,
                reset_scope: reset_pre(entry.draft_attempt_reset_scope),
                outcomes: [
                    pre_outcome(entry.outcomes.unsupported),
                    pre_outcome(entry.outcomes.work_exhausted),
                    pre_outcome(entry.outcomes.failed),
                ],
            },
        )?;
    }
    Ok(occurrences)
}

pub(super) fn refiner_occurrences(
    config: &LnsSearchConfig,
) -> Result<Vec<Occurrence>, LnsConfigDiscoveryError> {
    let mut occurrences = Vec::new();
    for (index, entry) in config.proposal_refiners.entries.iter().enumerate() {
        schedule_common(
            &mut occurrences,
            ScheduleOccurrence {
                family: ScheduleFamily::ProposalRefiner,
                index,
                stable_id: entry.operator_id.as_str(),
                enabled: entry.enabled,
                retained: entry.max_outputs_per_input,
                draft_attempts: entry.max_draft_attempts_per_invocation,
                reset_scope: reset_refiner(entry.draft_attempt_reset_scope),
                outcomes: [
                    refiner_outcome(entry.outcomes.unsupported),
                    refiner_outcome(entry.outcomes.work_exhausted),
                    refiner_outcome(entry.outcomes.failed),
                ],
            },
        )?;
    }
    Ok(occurrences)
}

struct ScheduleOccurrence<'config> {
    family: ScheduleFamily,
    index: usize,
    stable_id: &'config str,
    enabled: bool,
    retained: u64,
    draft_attempts: u64,
    reset_scope: &'config str,
    outcomes: [&'config str; 3],
}

fn schedule_common(
    occurrences: &mut Vec<Occurrence>,
    schedule: ScheduleOccurrence<'_>,
) -> Result<(), LnsConfigDiscoveryError> {
    let active = applicability(schedule.enabled);
    let leaves = [
        (
            vec!["operator_id"],
            structured("lns-operator-id/v1", &schedule.stable_id)?,
            Applicability::Applicable,
        ),
        (
            vec!["enabled"],
            Value::Boolean(schedule.enabled),
            Applicability::Applicable,
        ),
        (
            vec![schedule.family.retained_field()],
            Value::UnsignedScalar(schedule.retained),
            active,
        ),
        (
            vec!["max_draft_attempts_per_invocation"],
            Value::UnsignedScalar(schedule.draft_attempts),
            active,
        ),
        (
            vec!["draft_attempt_reset_scope"],
            Value::ClosedVariant(schedule.reset_scope.into()),
            active,
        ),
        (
            vec!["outcomes", "unsupported"],
            Value::ClosedVariant(schedule.outcomes[0].into()),
            active,
        ),
        (
            vec!["outcomes", "work_exhausted"],
            Value::ClosedVariant(schedule.outcomes[1].into()),
            active,
        ),
        (
            vec!["outcomes", "failed"],
            Value::ClosedVariant(schedule.outcomes[2].into()),
            active,
        ),
    ];
    for (payload, value, applicability) in leaves {
        occurrences.push(configured(
            collection_path(
                &[schedule.family.root(), "entries"],
                schedule.index,
                schedule.stable_id,
                &payload,
            ),
            value,
            None,
            applicability,
        ));
    }
    Ok(())
}

const fn reset_pre(value: PreLnsDraftAttemptResetScope) -> &'static str {
    match value {
        PreLnsDraftAttemptResetScope::PerVisit => "per-visit",
    }
}

const fn reset_refiner(value: ProposalRefinementDraftAttemptResetScope) -> &'static str {
    match value {
        ProposalRefinementDraftAttemptResetScope::PerInput => "per-input",
    }
}

const fn pre_outcome(value: PreLnsOutcomeAction) -> &'static str {
    match value {
        PreLnsOutcomeAction::ContinueSchedule => "continue-schedule",
        PreLnsOutcomeAction::TerminateRun => "terminate-run",
    }
}

const fn refiner_outcome(value: ProposalRefinementOutcomeAction) -> &'static str {
    match value {
        ProposalRefinementOutcomeAction::DropInput => "drop-input",
        ProposalRefinementOutcomeAction::PassThroughInput => "pass-through-input",
        ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough => {
            "rollback-layer-and-pass-through"
        }
        ProposalRefinementOutcomeAction::TerminateRun => "terminate-run",
    }
}
