// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "focused sibling modules share one private lifecycle runtime"
)]

use serde::Serialize;
use std::cmp::Ordering;

use crate::{
    DeterministicRng, DraftAttemptMeter, LnsProblem, OperatorVisitParent, PreLnsCandidateOrigin,
    PreLnsExecutionError, PreLnsHeuristicError, PreLnsNoSelectionReason, PreLnsScopeOutcome,
    PreLnsSelectionRecord, SearchStateVisitId, SearchStateVisitIdentity,
};

use super::registry::{PreLnsBinding, registered_mut};

pub(in crate::lns) struct PreLnsRuntime<'runtime, P> {
    registry: &'runtime mut crate::PreLnsRegistry<P>,
    binding: PreLnsBinding,
    seed: u64,
    pub(super) run_id: String,
    pub(super) records: Vec<PreLnsSelectionRecord>,
    pub(super) resources: crate::PreLnsResourceLimitsV1,
}

impl<'runtime, P> PreLnsRuntime<'runtime, P> {
    pub(in crate::lns) const fn new(
        registry: &'runtime mut crate::PreLnsRegistry<P>,
        binding: PreLnsBinding,
        seed: u64,
        run_id: String,
        resources: crate::PreLnsResourceLimitsV1,
    ) -> Self {
        Self {
            registry,
            binding,
            seed,
            run_id,
            records: Vec::new(),
            resources,
        }
    }

    pub(in crate::lns) fn take_records(&mut self) -> Vec<PreLnsSelectionRecord> {
        std::mem::take(&mut self.records)
    }

    pub(in crate::lns) fn current_state_origin(
        &self,
    ) -> Result<crate::LnsReturnedStateOrigin, PreLnsExecutionError> {
        let selected = self
            .records
            .iter()
            .enumerate()
            .rev()
            .find(|(_ordinal, record)| matches!(record, PreLnsSelectionRecord::Selected { .. }));
        let Some((ordinal, _record)) = selected else {
            return Ok(crate::LnsReturnedStateOrigin::RunStart);
        };
        Ok(crate::LnsReturnedStateOrigin::PreLnsSelection {
            record_ordinal: u64::try_from(ordinal)
                .map_err(|_error| PreLnsExecutionError::IdentityOverflow)?,
        })
    }

    pub(in crate::lns) fn finish_resources(
        &mut self,
        records: &[PreLnsSelectionRecord],
    ) -> Result<crate::PreLnsResourceLimitsV1, PreLnsExecutionError> {
        if records.is_empty() {
            return Ok(self.resources.clone());
        }
        let record_count = u64::try_from(records.len())
            .map_err(|_error| PreLnsExecutionError::IdentityOverflow)?;
        self.resources.observe("records", record_count)?;
        let canonical_bytes = serde_json::to_vec(records).map_err(|error| {
            PreLnsExecutionError::CanonicalSerialization {
                reason: error.to_string(),
            }
        })?;
        let canonical_byte_count = u64::try_from(canonical_bytes.len())
            .map_err(|_error| PreLnsExecutionError::IdentityOverflow)?;
        self.resources.finish_evidence_bytes(canonical_byte_count)?;
        Ok(self.resources.clone())
    }

    fn observe_retained_snapshot<P2: LnsProblem>(
        &mut self,
        problem: &P2,
        snapshot: Option<&P2::StateSnapshot>,
    ) -> Result<(), PreLnsExecutionError> {
        let measured = snapshot.and_then(|value| problem.retained_snapshot_bytes(value));
        self.resources.observe_retained_snapshot_bytes(measured)
    }
}

pub(super) struct TrialCandidate<P: LnsProblem> {
    pub(super) assignment: crate::RepairAssignment,
    pub(super) origin: PreLnsCandidateOrigin,
    pub(super) score: crate::EvaluatedScore,
    pub(super) objective_snapshot: Option<crate::ValidatedObjectiveObservationSnapshot>,
    pub(super) state_fingerprint: Option<crate::StateFingerprint>,
    pub(super) _problem: std::marker::PhantomData<P>,
}

#[derive(Serialize)]
struct StableWorkIdentity<'identity> {
    run_id: &'identity str,
    role: &'static str,
    operator_id: &'identity crate::LnsOperatorId,
    source_fingerprint: Option<&'identity crate::StateFingerprint>,
    source_fingerprint_unavailable: bool,
    ancestry: &'identity [String],
}

#[expect(
    clippy::too_many_lines,
    reason = "transactional visit ordering keeps trial, rollback, selection, and policy visibly linear"
)]
pub(in crate::lns) fn execute_pre_lns<P, O>(
    problem: &mut P,
    runtime: &mut PreLnsRuntime<'_, P>,
    objective: &mut crate::lns::objective_evidence::ObjectiveRuntimeAuthority<'_, P>,
    observer: &mut O,
    initial_score: crate::EvaluatedScore,
) -> Result<crate::EvaluatedScore, PreLnsExecutionError>
where
    P: LnsProblem,
    O: crate::LnsLifecycleObserver,
{
    let schema = initial_score.score.schema().identity().clone();
    let mut current_score = initial_score;
    let prior_snapshot = problem.snapshot_state();
    runtime.observe_retained_snapshot(problem, prior_snapshot.as_ref())?;
    let mut source_visit = SearchStateVisitIdentity {
        run_id: runtime.run_id.clone(),
        ordinal: SearchStateVisitId::RUN_START,
    };
    let mut ancestry = Vec::new();
    for visit in runtime.binding.visits().to_vec() {
        runtime.resources.observe("visits", 1)?;
        let source_fingerprint = problem.state_fingerprint();
        let canonical = serde_json::to_vec(&StableWorkIdentity {
            run_id: &runtime.run_id,
            role: "pre-lns-heuristic",
            operator_id: visit.operator_id(),
            source_fingerprint: source_fingerprint.as_ref(),
            source_fingerprint_unavailable: source_fingerprint.is_none(),
            ancestry: &ancestry,
        })
        .map_err(|error| PreLnsExecutionError::CanonicalSerialization {
            reason: error.to_string(),
        })?;
        let digest = blake3::hash(&canonical).to_hex().to_string();
        let parent = OperatorVisitParent::PreLns {
            schedule_slot: visit.schedule_slot(),
            operator_id: visit.operator_id().as_str().to_owned(),
            semantic_ordinal: visit.semantic_ordinal(),
            source_visit: source_visit.clone(),
        };
        let mut context = crate::OperatorWorkContext::from_parent(
            parent,
            DeterministicRng::with_stream(runtime.seed, format!("pre-lns:{digest}")),
            DraftAttemptMeter::new(
                format!("pre-lns:{digest}"),
                visit.config().max_draft_attempts_per_invocation,
            ),
        );
        let scope = match problem.pre_lns_assignment_scope() {
            PreLnsScopeOutcome::Eligible(scope) => scope,
            PreLnsScopeOutcome::Ineligible => {
                super::emission::record_none(
                    runtime,
                    &source_visit,
                    context.visit_id(),
                    PreLnsNoSelectionReason::Ineligible,
                    crate::PreLnsCandidateLedger::empty(),
                );
                let record = runtime
                    .records
                    .last()
                    .cloned()
                    .ok_or(PreLnsExecutionError::IdentityOverflow)?;
                super::emission::publish_visit(
                    observer,
                    context,
                    &record,
                    &current_score,
                    problem.state_fingerprint().as_ref(),
                    crate::OperatorVisitOutcome::Ineligible {
                        reason: crate::OperatorVisitIneligibleReason::ScopeUnavailable,
                    },
                    Vec::new(),
                )?;
                ancestry.push(format!("{digest}:ineligible"));
                continue;
            }
            PreLnsScopeOutcome::Unsupported => {
                super::emission::handle_policy(
                    runtime,
                    &source_visit,
                    context,
                    observer,
                    &current_score,
                    problem.state_fingerprint().as_ref(),
                    &visit,
                    "unsupported",
                    crate::OperatorVisitOutcome::Unsupported {
                        code: crate::OperatorVisitUnsupportedCode::Scope,
                    },
                    visit.config().outcomes.unsupported,
                )?;
                ancestry.push(format!("{digest}:unsupported"));
                continue;
            }
            PreLnsScopeOutcome::Failed { code } => {
                return Err(PreLnsExecutionError::ScopeFailed { code });
            }
        };
        let (registered_id, heuristic) = registered_mut(runtime.registry, visit.registry_index())
            .ok_or_else(|| {
            PreLnsExecutionError::RegistryBindingMismatch {
                schedule_slot: visit.schedule_slot(),
            }
        })?;
        if registered_id != visit.operator_id()
            || heuristic.max_drafts_per_visit() != visit.config().max_drafts_per_visit
        {
            return Err(PreLnsExecutionError::RegistryBindingMismatch {
                schedule_slot: visit.schedule_slot(),
            });
        }
        let drafts = match heuristic.propose(problem, &scope, &mut context) {
            Ok(drafts) => drafts,
            Err(PreLnsHeuristicError::Unsupported { code }) => {
                super::emission::handle_policy(
                    runtime,
                    &source_visit,
                    context,
                    observer,
                    &current_score,
                    problem.state_fingerprint().as_ref(),
                    &visit,
                    &code,
                    crate::OperatorVisitOutcome::Unsupported {
                        code: crate::OperatorVisitUnsupportedCode::Role,
                    },
                    visit.config().outcomes.unsupported,
                )?;
                ancestry.push(format!("{digest}:unsupported:{code}"));
                continue;
            }
            Err(PreLnsHeuristicError::Work(error)) => {
                super::emission::handle_policy(
                    runtime,
                    &source_visit,
                    context,
                    observer,
                    &current_score,
                    problem.state_fingerprint().as_ref(),
                    &visit,
                    &error.to_string(),
                    crate::OperatorVisitOutcome::DeterministicWorkExhausted {
                        code: crate::OperatorVisitWorkExhaustedCode::DraftAttempts,
                    },
                    visit.config().outcomes.work_exhausted,
                )?;
                ancestry.push(format!("{digest}:exhausted"));
                continue;
            }
            Err(PreLnsHeuristicError::Failed { code }) => {
                super::emission::handle_policy(
                    runtime,
                    &source_visit,
                    context,
                    observer,
                    &current_score,
                    problem.state_fingerprint().as_ref(),
                    &visit,
                    &code,
                    crate::OperatorVisitOutcome::Failed {
                        code: crate::OperatorVisitFailureCode::DomainRejected,
                    },
                    visit.config().outcomes.failed,
                )?;
                ancestry.push(format!("{digest}:failed:{code}"));
                continue;
            }
        };
        let draft_count =
            u64::try_from(drafts.len()).map_err(|_error| PreLnsExecutionError::IdentityOverflow)?;
        runtime.resources.observe("drafts", draft_count)?;
        context
            .record_returned_drafts(draft_count)
            .map_err(PreLnsHeuristicError::from)
            .map_err(|error| PreLnsExecutionError::CanonicalSerialization {
                reason: error.to_string(),
            })?;
        if draft_count > visit.config().max_drafts_per_visit {
            return Err(PreLnsExecutionError::DraftBoundExceeded {
                actual: draft_count,
                maximum: visit.config().max_drafts_per_visit,
            });
        }
        let evaluation = super::candidate_ledger::evaluate_drafts(
            problem,
            runtime,
            objective,
            &scope,
            &visit,
            context.visit_id(),
            drafts,
            draft_count,
            &schema,
            &current_score,
        )?;
        let mut trials = evaluation.trials;
        let identity_count = evaluation.identity_count;
        let mut ledger = evaluation.ledger;
        trials.sort_by(|left, right| {
            left.score
                .compare_score(&right.score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| left.origin.candidate_rank.cmp(&right.origin.candidate_rank))
                .then_with(|| left.origin.candidate_id.cmp(&right.origin.candidate_id))
        });
        let Some(selected) = trials.into_iter().next() else {
            let reason = if draft_count == 0 {
                PreLnsNoSelectionReason::EmptyBatch
            } else if identity_count == draft_count {
                PreLnsNoSelectionReason::IdentityOnly
            } else if ledger.entries.iter().all(|entry| {
                matches!(
                    entry.outcome,
                    crate::PreLnsCandidateLedgerOutcome::Identity
                        | crate::PreLnsCandidateLedgerOutcome::Refused { .. }
                )
            }) {
                PreLnsNoSelectionReason::AllTrialsRefused
            } else {
                PreLnsNoSelectionReason::NoStrictImprovement
            };
            super::emission::record_none(
                runtime,
                &source_visit,
                context.visit_id(),
                reason,
                ledger,
            );
            let record = runtime
                .records
                .last()
                .cloned()
                .ok_or(PreLnsExecutionError::IdentityOverflow)?;
            let outcome = match reason {
                PreLnsNoSelectionReason::EmptyBatch => {
                    crate::OperatorVisitOutcome::EligibleNoProposal {
                        reason: crate::OperatorVisitNoProposalReason::EmptyBatch,
                    }
                }
                PreLnsNoSelectionReason::IdentityOnly => crate::OperatorVisitOutcome::UnchangedNoOp,
                PreLnsNoSelectionReason::NoStrictImprovement
                | PreLnsNoSelectionReason::AllTrialsRefused => {
                    crate::OperatorVisitOutcome::EligibleNoProposal {
                        reason: crate::OperatorVisitNoProposalReason::AllCandidatesFiltered,
                    }
                }
                PreLnsNoSelectionReason::Ineligible | PreLnsNoSelectionReason::Incomplete => {
                    crate::OperatorVisitOutcome::Failed {
                        code: crate::OperatorVisitFailureCode::InternalInvariant,
                    }
                }
            };
            super::emission::publish_visit(
                observer,
                context,
                &record,
                &current_score,
                problem.state_fingerprint().as_ref(),
                outcome,
                Vec::new(),
            )?;
            ancestry.push(format!("{digest}:no-selection"));
            continue;
        };
        for entry in &mut ledger.entries {
            if entry.candidate_rank == selected.origin.candidate_rank
                && let crate::PreLnsCandidateLedgerOutcome::Trial {
                    selected: entry_selected,
                    ..
                } = &mut entry.outcome
            {
                *entry_selected = true;
            }
        }
        super::transaction::commit_selected(
            problem,
            runtime,
            objective,
            &selected,
            &current_score,
        )?;
        let selected_snapshot = problem.snapshot_state();
        runtime.observe_retained_snapshot(problem, selected_snapshot.as_ref())?;
        current_score = selected.score.clone();
        runtime.records.push(PreLnsSelectionRecord::Selected {
            schema_version: crate::PRE_LNS_SELECTION_SCHEMA_VERSION,
            source_visit: source_visit.clone(),
            origin: Box::new(selected.origin.clone()),
            score: current_score.clone(),
            ledger,
        });
        let record = runtime
            .records
            .last()
            .cloned()
            .ok_or(PreLnsExecutionError::IdentityOverflow)?;
        super::emission::publish_visit(
            observer,
            context,
            &record,
            &current_score,
            problem.state_fingerprint().as_ref(),
            crate::OperatorVisitOutcome::CandidatesRealized { proposal_count: 1 },
            selected.origin.domain_evidence.clone(),
        )?;
        source_visit.ordinal = source_visit
            .ordinal
            .checked_next()
            .ok_or(PreLnsExecutionError::IdentityOverflow)?;
        ancestry.push(format!("{digest}:selected"));
    }
    Ok(current_score)
}
