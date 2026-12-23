// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive normalization, reversible trial evaluation, and ledger capture.

use std::cmp::Ordering;

use crate::{LnsProblem, PreLnsCandidateOrigin, PreLnsExecutionError};

use super::execution::{PreLnsRuntime, TrialCandidate};

pub(super) struct TrialEvaluation<P: LnsProblem> {
    pub trials: Vec<TrialCandidate<P>>,
    pub ledger: crate::PreLnsCandidateLedger,
    pub identity_count: u64,
}

/// Normalized metadata whose final outcome has not yet been established.
struct PendingCandidateEntry {
    candidate_rank: u64,
    candidate_id: String,
    assignment_fingerprint: crate::RepairAssignmentFingerprint,
    source_label: crate::SourceLabel,
    domain_evidence: Vec<crate::DomainEvidenceRef>,
}

impl PendingCandidateEntry {
    /// Consumes the metadata once the caller has established the actual outcome.
    fn finish(
        self,
        outcome: crate::PreLnsCandidateLedgerOutcome,
    ) -> crate::PreLnsCandidateLedgerEntry {
        crate::PreLnsCandidateLedgerEntry {
            candidate_rank: self.candidate_rank,
            candidate_id: self.candidate_id,
            assignment_fingerprint: self.assignment_fingerprint,
            source_label: self.source_label,
            domain_evidence: self.domain_evidence,
            outcome,
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "trial transaction authorities and canonical identities remain explicit"
)]
pub(super) fn evaluate_drafts<P: LnsProblem>(
    problem: &mut P,
    runtime: &mut PreLnsRuntime<'_, P>,
    objective: &mut crate::lns::objective_evidence::ObjectiveRuntimeAuthority<'_, P>,
    scope: &crate::PreLnsAssignmentScope,
    visit: &super::registry::PreLnsVisitBinding,
    visit_id: &crate::OperatorVisitId,
    drafts: Vec<crate::OperatorCandidateDraft>,
    draft_count: u64,
    schema: &crate::ScoreSchemaIdentity,
    current_score: &crate::EvaluatedScore,
) -> Result<TrialEvaluation<P>, PreLnsExecutionError> {
    let mut trials = Vec::new();
    let mut identity_count = 0_u64;
    let mut entries = Vec::with_capacity(drafts.len());
    for (rank, draft) in drafts.into_iter().enumerate() {
        let crate::OperatorCandidateDraft {
            assignment,
            source_label,
            domain_evidence,
        } = draft;
        let scoped = assignment.scoped_to_entities(scope.entities());
        if scoped.ignored_assignment_count != 0 {
            return Err(PreLnsExecutionError::ScopeViolation);
        }
        let candidate_rank =
            u64::try_from(rank).map_err(|_error| PreLnsExecutionError::IdentityOverflow)?;
        let assignment_fingerprint = scoped.assignment.fingerprint();
        let candidate_id = format!(
            "pre-lns:{}:{candidate_rank}:{}",
            visit.operator_id(),
            assignment_fingerprint.as_str()
        );
        let entry = PendingCandidateEntry {
            candidate_rank,
            candidate_id,
            assignment_fingerprint,
            source_label,
            domain_evidence,
        };
        if scoped.assignment.is_empty() {
            identity_count += 1;
            entries.push(entry.finish(crate::PreLnsCandidateLedgerOutcome::Identity));
            continue;
        }
        let origin = PreLnsCandidateOrigin {
            run_id: runtime.run_id.clone(),
            schedule_slot: visit.schedule_slot(),
            producing_operator_visit: visit_id.clone(),
            candidate_rank,
            candidate_id: entry.candidate_id.clone(),
            assignment_fingerprint: entry.assignment_fingerprint.clone(),
            domain_evidence: entry.domain_evidence.clone(),
        };
        let trial = run_reversible_trial(
            problem,
            runtime,
            objective,
            &scoped.assignment,
            &origin,
            current_score,
        )?;
        let (captured, trial_fingerprint) = match trial {
            ReversibleTrial::Evaluated {
                captured,
                fingerprint,
            } => (captured, fingerprint),
            ReversibleTrial::Refused(refusal) => {
                entries
                    .push(entry.finish(crate::PreLnsCandidateLedgerOutcome::Refused { refusal }));
                continue;
            }
        };
        crate::lns::score_state::validate_lns_score(
            &captured.score,
            crate::LnsScoreRole::PreLnsTrial,
            Some(schema),
        )?;
        let strict_improvement = captured.score.compare_score(current_score)? == Ordering::Less;
        entries.push(entry.finish(crate::PreLnsCandidateLedgerOutcome::Trial {
            score: captured.score.clone(),
            strict_improvement,
            selected: false,
        }));
        if strict_improvement {
            trials.push(TrialCandidate::<P> {
                assignment: scoped.assignment,
                origin,
                score: captured.score,
                objective_snapshot: captured.snapshot,
                state_fingerprint: trial_fingerprint,
                _problem: std::marker::PhantomData,
            });
        }
    }
    Ok(TrialEvaluation {
        trials,
        ledger: crate::PreLnsCandidateLedger {
            normalized_draft_count: draft_count,
            trial_apply_count: draft_count.saturating_sub(identity_count),
            entries,
        },
        identity_count,
    })
}

enum ReversibleTrial {
    Evaluated {
        captured: crate::lns::objective_evidence::AuthoritativeObjectiveState,
        fingerprint: Option<crate::StateFingerprint>,
    },
    Refused(crate::TrialRefusalEvidence),
}

/// Applies one scoped nonidentity candidate reversibly and fails closed unless
/// state, score, and objective authority all restore exactly.
fn run_reversible_trial<P: LnsProblem>(
    problem: &mut P,
    runtime: &mut PreLnsRuntime<'_, P>,
    objective: &mut crate::lns::objective_evidence::ObjectiveRuntimeAuthority<'_, P>,
    assignment: &crate::RepairAssignment,
    origin: &PreLnsCandidateOrigin,
    current_score: &crate::EvaluatedScore,
) -> Result<ReversibleTrial, PreLnsExecutionError> {
    let prior_fingerprint = problem.state_fingerprint();
    runtime.resources.observe("trials", 1)?;
    let applied = crate::lns::objective_evidence::AppliedObjectiveTrial::apply(
        problem,
        objective,
        crate::lns::objective_evidence::TrialApplication::PreLns { assignment, origin },
        current_score,
        prior_fingerprint,
    );
    let mut undo_observation = Ok(());
    let on_rollback = || {
        undo_observation = runtime.resources.observe("undos", 1);
    };
    let result = match applied.capture() {
        crate::lns::objective_evidence::CapturedObjectiveTrial::Measured(trial) => {
            let fingerprint = trial.problem().state_fingerprint();
            trial
                .rollback_and_verify(on_rollback)
                .map(|captured| ReversibleTrial::Evaluated {
                    captured,
                    fingerprint,
                })
                .map_err(|source| {
                    crate::PreLnsObjectiveTransactionError {
                        primary: crate::PreLnsObjectivePrimaryError::TrialRestoreVerification {
                            source,
                        },
                        restore_verification: None,
                    }
                    .into()
                })
        }
        crate::lns::objective_evidence::CapturedObjectiveTrial::Refused(trial) => trial
            .rollback_and_verify(on_rollback)
            .map(|verified| ReversibleTrial::Refused(verified.into_evidence()))
            .map_err(PreLnsExecutionError::from),
        crate::lns::objective_evidence::CapturedObjectiveTrial::Failed(trial) => {
            Err(trial.rollback_and_verify(on_rollback).into())
        }
    };
    let restored = result?;
    undo_observation?;
    Ok(restored)
}
