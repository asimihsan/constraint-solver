// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Post-scope, pre-origin proposal-refinement preparation.
#![expect(
    clippy::field_scoped_visibility_modifiers,
    clippy::too_many_lines,
    reason = "parent candidate orchestration consumes this internal transfer object"
)]

use crate::repair::RepairCandidates;
use std::collections::BTreeMap;

use super::super::{operator_lifecycle::ProposalRefinementRuntime, outcome::IterationContext};

pub(super) struct PreparedRefinement {
    pub(super) candidates: RepairCandidates,
    pub(super) origins: BTreeMap<crate::RepairCandidateId, super::origin::CandidateOriginOverride>,
}

pub(super) fn refine_repair_candidates<P>(
    problem: &P,
    context: &IterationContext,
    subproblem: &crate::RepairSubproblem,
    repair_candidates: RepairCandidates,
    runtime: &mut ProposalRefinementRuntime<'_, P>,
    observer: &mut dyn crate::LnsLifecycleObserver,
) -> Result<Option<PreparedRefinement>, crate::LnsRunError> {
    let (registry, binding_ref, seed, evidence_policy) = runtime.parts();
    let binding = binding_ref.clone();
    if binding.is_empty() {
        return Ok(Some(PreparedRefinement {
            candidates: repair_candidates,
            origins: BTreeMap::new(),
        }));
    }
    let Some(pending) = context.pending_operator_visit.as_ref() else {
        return Err(crate::LnsRunError::DecisionContextRequired);
    };
    let source_visit = observer
        .active_refinement_source_visit()
        .unwrap_or_else(|| pending.source_visit.clone());
    let root_input_count = u64::try_from(repair_candidates.len())
        .map_err(|_error| crate::LnsRunError::IdentityIntegerOverflow)?;
    let Some(root_producing_operator_visit) = context.producing_operator_visit.clone() else {
        return Err(crate::LnsRunError::DecisionContextRequired);
    };
    let refined = match registry.refine_candidates(
        &binding,
        problem,
        subproblem,
        repair_candidates,
        context.producing_operator_visit.clone(),
        pending.domain_evidence.clone(),
        evidence_policy,
        |schedule_slot, operator_id, occurrence| {
            let (stream, reset_identity) = crate::lns::operator_lifecycle::refinement_work_identity(
                &source_visit.run_id,
                operator_id,
                occurrence,
            );
            crate::OperatorWorkContext::from_parent(
                crate::OperatorVisitParent::ProposalRefinement {
                    candidate: occurrence.clone(),
                    schedule_slot,
                    operator_id: operator_id.as_str().to_owned(),
                    source_visit: source_visit.clone(),
                },
                crate::DeterministicRng::with_stream(seed, stream.as_str()),
                crate::DraftAttemptMeter::new(
                    reset_identity,
                    binding.max_draft_attempts(schedule_slot).unwrap_or(0),
                ),
            )
        },
    ) {
        Ok(refined) => refined,
        Err(error) if error.invocation_visits().is_some() => {
            if let Some(visits) = error.invocation_visits() {
                observer.on_proposal_refinement_visits_finalized(visits);
            }
            return Err(error.into());
        }
        Err(error) => return Err(error.into()),
    };
    observer.on_proposal_refinement_visits_finalized(&refined.visits);
    let retained = refined
        .candidates
        .iter()
        .map(|candidate| crate::RetainedRefinementLineage {
            candidate_id: candidate.candidate.id.clone(),
            assignment_fingerprint: candidate.candidate.assignment_fingerprint.clone(),
            path: candidate.path.clone(),
            producing_operator_visit: candidate.producing_operator_visit.clone(),
            domain_evidence: candidate.domain_evidence.clone(),
        })
        .collect::<Vec<_>>();
    let mut discarded_paths = refined
        .visits
        .iter()
        .flat_map(|visit| visit.realized_outputs.iter().map(|node| node.path.clone()))
        .filter(|path| {
            !retained.iter().any(|item| path_prefix(path, &item.path))
                && !refined
                    .aliases
                    .iter()
                    .any(|alias| path_prefix(path, &alias.discarded_path))
        })
        .collect::<Vec<_>>();
    discarded_paths.sort();
    discarded_paths.dedup();
    observer.on_proposal_refinement_lineage_finalized(
        &root_producing_operator_visit,
        root_input_count,
        &retained,
        &refined.aliases,
        &discarded_paths,
        &refined.layer_transitions,
    );
    let mut origins = BTreeMap::new();
    let final_candidates = refined
        .candidates
        .into_iter()
        .map(|candidate| {
            origins.insert(
                candidate.candidate.id.clone(),
                super::origin::CandidateOriginOverride {
                    producing_operator_visit: candidate.producing_operator_visit,
                    domain_evidence: candidate.domain_evidence,
                },
            );
            candidate.candidate
        })
        .collect();
    Ok(
        RepairCandidates::from_vec(final_candidates).map(|refined_candidates| PreparedRefinement {
            candidates: refined_candidates,
            origins,
        }),
    )
}

fn path_prefix(
    prefix: &crate::RefinementCandidatePath,
    path: &crate::RefinementCandidatePath,
) -> bool {
    prefix.backend_pool_rank == path.backend_pool_rank && path.steps.starts_with(&prefix.steps)
}
