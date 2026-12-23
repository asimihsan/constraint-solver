// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Buffered refinement execution, normalization, and convergent lineage.
#![expect(
    clippy::branches_sharing_code,
    clippy::expect_used,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::unwrap_in_result,
    reason = "solver-private transactional orchestration keeps explicit authorities and checked invariant conversions together"
)]

use crate::{
    DomainEvidenceRef, PreRefinementCandidateOccurrence, RefinementPathStep, RepairCandidate,
    RepairCandidateId, RepairSubproblem,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[path = "execution/error.rs"]
mod error;
#[path = "execution/evidence.rs"]
mod evidence;
#[path = "execution/final_identity.rs"]
mod final_identity;
#[path = "execution/normalize.rs"]
mod normalize;
#[path = "execution/rollback.rs"]
mod rollback;
use error::post_invocation_error;
pub use error::{ProposalRefinementExecutionError, ProposalRefinementInvocationFailure};
pub use evidence::{ProposalRefinementVisit, RefinedProposalCandidate, RefinedProposalCandidates};
use normalize::{deduplicate, merged_domain_evidence, normalize_drafts, outcome_disposition};

use super::{
    OperatorWorkContext, ProposalRefinementBinding, ProposalRefinementLayerBinding,
    ProposalRefinerError, ProposalRefinerRegistry,
};

/// Canonically ordered ancestry for one intermediate or final candidate.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct RefinementCandidatePath {
    /// Backend repair-pool rank.
    pub backend_pool_rank: u64,
    /// Changed refinement steps from root to leaf.
    pub steps: Vec<RefinementPathStep>,
}

/// One discarded convergent path and its canonical retained path.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConvergentRefinementAlias {
    /// Embedded alias schema version.
    pub schema_version: u32,
    /// Noncanonical path removed after a layer.
    pub discarded_path: RefinementCandidatePath,
    /// Smallest full path retained for the same assignment fingerprint.
    pub retained_path: RefinementCandidatePath,
    /// Shared normalized scoped-assignment fingerprint.
    pub assignment_fingerprint: crate::RepairAssignmentFingerprint,
}

#[derive(Clone)]
struct Branch {
    root_candidate_id: RepairCandidateId,
    candidate: RepairCandidate,
    path: RefinementCandidatePath,
    domain_evidence: Vec<DomainEvidenceRef>,
    producing_operator_visit: Option<crate::OperatorVisitId>,
}

enum InputDisposition {
    Outputs(Vec<Branch>, ProposalRefinementVisit),
    RollbackLayer(ProposalRefinementVisit),
}

#[expect(
    clippy::multiple_inherent_impl,
    reason = "execution is split from registry construction to keep both concepts reviewable"
)]
impl<P> ProposalRefinerRegistry<P> {
    /// Runs a preflight-validated schedule as transactional buffered layers.
    ///
    /// `make_context` is solver orchestration's sole authority for exact visit
    /// identity, deterministic child RNG, and per-input draft-attempt meter.
    pub(crate) fn refine_candidates<F>(
        &mut self,
        binding: &ProposalRefinementBinding,
        problem: &P,
        subproblem: &RepairSubproblem,
        candidates: impl IntoIterator<Item = RepairCandidate>,
        initial_producing_visit: Option<crate::OperatorVisitId>,
        initial_domain_evidence: Vec<DomainEvidenceRef>,
        evidence_policy: &crate::LnsEvidencePolicyConfig,
        mut make_context: F,
    ) -> Result<RefinedProposalCandidates, ProposalRefinementExecutionError>
    where
        F: FnMut(
            u64,
            &crate::LnsOperatorId,
            &PreRefinementCandidateOccurrence,
        ) -> OperatorWorkContext,
    {
        for layer in &binding.layers {
            let Some(entry) = self.entries.get(layer.registry_index) else {
                return Err(ProposalRefinementExecutionError::RegistryBindingMismatch {
                    schedule_slot: layer.schedule_slot,
                });
            };
            if entry.operator_id != layer.operator_id
                || entry.implementation.max_outputs_per_input()
                    != layer.config.max_outputs_per_input
            {
                return Err(ProposalRefinementExecutionError::RegistryBindingMismatch {
                    schedule_slot: layer.schedule_slot,
                });
            }
        }
        let mut branches = candidates
            .into_iter()
            .map(|candidate| Branch {
                root_candidate_id: candidate.id.clone(),
                path: RefinementCandidatePath {
                    backend_pool_rank: candidate.repair_pool_rank,
                    steps: Vec::new(),
                },
                candidate,
                domain_evidence: initial_domain_evidence.clone(),
                producing_operator_visit: initial_producing_visit.clone(),
            })
            .collect::<Vec<_>>();
        let mut aliases = Vec::new();
        let mut visits = Vec::new();
        let mut layer_transitions = Vec::new();
        for layer in &binding.layers {
            let parents = branches.clone();
            let mut buffered = Vec::new();
            let mut buffered_visits = Vec::new();
            let mut rollback = false;
            for (parent_index, branch) in parents.iter().cloned().enumerate() {
                let disposition = match self.refine_one(
                    layer,
                    problem,
                    subproblem,
                    branch,
                    evidence_policy,
                    &mut make_context,
                ) {
                    Ok(disposition) => disposition,
                    Err(mut error) => {
                        let Some(invocation_visits) = error.invocation_visits_mut() else {
                            return Err(error);
                        };
                        visits.append(&mut buffered_visits);
                        visits.append(invocation_visits);
                        *invocation_visits = visits;
                        return Err(error);
                    }
                };
                match disposition {
                    InputDisposition::Outputs(mut outputs, visit) => {
                        buffered.append(&mut outputs);
                        buffered_visits.push(visit);
                    }
                    InputDisposition::RollbackLayer(visit) => {
                        let boundary =
                            rollback::boundary(layer.schedule_slot, parent_index, &parents, &visit);
                        buffered_visits.push(visit);
                        rollback = true;
                        branches.clone_from(&parents);
                        layer_transitions.push(rollback::transition(
                            layer.schedule_slot,
                            &parents,
                            &buffered_visits,
                            &[],
                            &branches,
                            Some(boundary),
                        ));
                        break;
                    }
                }
            }
            if rollback {
                visits.append(&mut buffered_visits);
            } else {
                visits.append(&mut buffered_visits);
                branches = buffered;
                branches.sort_by(|left, right| {
                    left.path.cmp(&right.path).then_with(|| {
                        left.candidate
                            .assignment_fingerprint
                            .cmp(&right.candidate.assignment_fingerprint)
                    })
                });
                let alias_start = aliases.len();
                branches = deduplicate(branches, &mut aliases);
                layer_transitions.push(rollback::transition(
                    layer.schedule_slot,
                    &parents,
                    &visits[visits.len() - parents.len()..],
                    &aliases[alias_start..],
                    &branches,
                    None,
                ));
            }
        }
        aliases.retain(|alias| {
            branches
                .iter()
                .any(|branch| path_prefix(&alias.retained_path, &branch.path))
        });
        let mut used_ids = branches
            .iter()
            .filter(|branch| branch.path.steps.is_empty())
            .map(|branch| branch.candidate.id.clone())
            .collect::<BTreeSet<_>>();
        let mut final_candidates = Vec::with_capacity(branches.len());
        for (rank_index, mut branch) in branches.into_iter().enumerate() {
            let rank = u64::try_from(rank_index).map_err(|_error| {
                ProposalRefinementExecutionError::CandidateRankOutOfRange {
                    operands: crate::PortableRankOverflowOperands::from_source_index(
                        rank_index,
                        0,
                        u64::MAX,
                    ),
                    visits: visits.clone(),
                }
            })?;
            if !branch.path.steps.is_empty() {
                branch.candidate.id =
                    final_identity::allocate_changed_candidate_id(rank, &mut used_ids);
            }
            branch.candidate.repair_pool_rank = rank;
            final_candidates.push(RefinedProposalCandidate {
                candidate: branch.candidate,
                path: branch.path,
                domain_evidence: branch.domain_evidence,
                producing_operator_visit: branch.producing_operator_visit,
            });
        }
        aliases.sort_by(|left, right| left.discarded_path.cmp(&right.discarded_path));
        let rollback_boundaries = layer_transitions
            .iter()
            .filter_map(|transition| transition.rollback.clone())
            .collect();
        Ok(RefinedProposalCandidates {
            candidates: final_candidates,
            aliases,
            visits,
            layer_transitions,
            rollback_boundaries,
        })
    }

    fn refine_one<F>(
        &mut self,
        layer: &ProposalRefinementLayerBinding,
        problem: &P,
        subproblem: &RepairSubproblem,
        parent: Branch,
        evidence_policy: &crate::LnsEvidencePolicyConfig,
        make_context: &mut F,
    ) -> Result<InputDisposition, ProposalRefinementExecutionError>
    where
        F: FnMut(
            u64,
            &crate::LnsOperatorId,
            &PreRefinementCandidateOccurrence,
        ) -> OperatorWorkContext,
    {
        let occurrence = PreRefinementCandidateOccurrence {
            source_candidate_id: parent.root_candidate_id.clone(),
            source_pool_rank: parent.path.backend_pool_rank,
            source_assignment_fingerprint: parent.candidate.assignment_fingerprint.clone(),
            refinement_path: parent.path.steps.clone(),
        };
        let mut context = make_context(layer.schedule_slot, &layer.operator_id, &occurrence);
        if context.visit_id().run_id.is_empty()
            || context.visit_id().parent
                != (crate::OperatorVisitParentId::ProposalRefinement {
                    candidate: occurrence.clone(),
                    schedule_slot: layer.schedule_slot,
                })
        {
            return Err(ProposalRefinementExecutionError::WorkContextMismatch {
                schedule_slot: layer.schedule_slot,
            });
        }
        let Some(visit_parent) = context.visit_parent().cloned() else {
            return Err(ProposalRefinementExecutionError::WorkContextMismatch {
                schedule_slot: layer.schedule_slot,
            });
        };
        let visit_id = context.visit_id().clone();
        let result = self.entries[layer.registry_index].implementation.refine(
            problem,
            &occurrence,
            &mut context,
        );
        let drafts = match result {
            Ok(drafts) => drafts,
            Err(ProposalRefinerError::Unsupported { .. }) => {
                return outcome_disposition(
                    &layer.operator_id,
                    visit_id,
                    visit_parent,
                    layer.config.outcomes.unsupported,
                    parent,
                    "unsupported",
                    crate::OperatorVisitOutcome::Unsupported {
                        code: crate::OperatorVisitUnsupportedCode::Scope,
                    },
                    context.finish(),
                );
            }
            Err(ProposalRefinerError::Work(_)) => {
                return outcome_disposition(
                    &layer.operator_id,
                    visit_id,
                    visit_parent,
                    layer.config.outcomes.work_exhausted,
                    parent,
                    "work-exhausted",
                    crate::OperatorVisitOutcome::DeterministicWorkExhausted {
                        code: crate::OperatorVisitWorkExhaustedCode::DraftAttempts,
                    },
                    context.finish(),
                );
            }
            Err(ProposalRefinerError::Failed { .. }) => {
                return outcome_disposition(
                    &layer.operator_id,
                    visit_id,
                    visit_parent,
                    layer.config.outcomes.failed,
                    parent,
                    "failed",
                    crate::OperatorVisitOutcome::Failed {
                        code: crate::OperatorVisitFailureCode::DomainRejected,
                    },
                    context.finish(),
                );
            }
        };
        for draft in &drafts {
            if crate::lns::decision_evidence::validate_domain_evidence_refs(
                &draft.domain_evidence,
                evidence_policy,
            )
            .is_err()
            {
                return Err(post_invocation_error(
                    ProposalRefinementInvocationFailure::MalformedDomainEvidence {
                        operator_id: layer.operator_id.clone(),
                    },
                    visit_id,
                    visit_parent,
                    context.finish(),
                ));
            }
        }
        let actual = match u64::try_from(drafts.len()) {
            Ok(actual) => actual,
            Err(_error) => {
                return Err(post_invocation_error(
                    ProposalRefinementInvocationFailure::IdentityIntegerOverflow,
                    visit_id,
                    visit_parent,
                    context.finish(),
                ));
            }
        };
        if actual > layer.config.max_outputs_per_input {
            return Err(post_invocation_error(
                ProposalRefinementInvocationFailure::OutputLimitExceeded {
                    operator_id: layer.operator_id.clone(),
                    actual,
                    maximum: layer.config.max_outputs_per_input,
                },
                visit_id,
                visit_parent,
                context.finish(),
            ));
        }
        if let Err(source) = context.record_returned_drafts(actual) {
            return Err(post_invocation_error(
                ProposalRefinementInvocationFailure::DraftAccounting {
                    operator_id: layer.operator_id.clone(),
                    source,
                },
                visit_id,
                visit_parent,
                context.finish(),
            ));
        }
        let producing_visit = context.visit_id().clone();
        let visit_ordinal = context.visit_id().parent_visit_ordinal;
        let parent_path = parent.path.clone();
        let normalized = match normalize_drafts(
            layer,
            subproblem,
            parent,
            drafts,
            visit_ordinal,
            producing_visit,
        ) {
            Ok(outputs) => outputs,
            Err(failure) => {
                return Err(post_invocation_error(
                    failure,
                    visit_id,
                    visit_parent,
                    context.finish(),
                ));
            }
        };
        let (outputs, unchanged_outputs) = normalized.into_parts();
        let work = context.finish();
        let realized_outputs = outputs
            .iter()
            .filter(|output| output.path != parent_path)
            .map(|output| crate::RefinementOutputNode {
                path: output.path.clone(),
                assignment_fingerprint: output.candidate.assignment_fingerprint.clone(),
                producing_operator_visit: visit_id.clone(),
                domain_evidence: output.domain_evidence.clone(),
            })
            .collect::<Vec<_>>();
        let domain_evidence = merged_domain_evidence(&realized_outputs, &unchanged_outputs);
        let changed_count = outputs
            .iter()
            .filter(|output| output.path != parent_path)
            .count();
        let outcome = if outputs.is_empty() {
            crate::OperatorVisitOutcome::EligibleNoProposal {
                reason: crate::OperatorVisitNoProposalReason::EmptyBatch,
            }
        } else if changed_count == 0 {
            crate::OperatorVisitOutcome::UnchangedNoOp
        } else {
            crate::OperatorVisitOutcome::CandidatesRealized {
                proposal_count: u64::try_from(changed_count)
                    .expect("changed outputs are bounded by validated u64 draft limits"),
            }
        };
        let disposition = if changed_count == 0 {
            if outputs.is_empty() {
                crate::RefinementVisitDisposition::Drop
            } else {
                crate::RefinementVisitDisposition::UnchangedNoOp
            }
        } else {
            crate::RefinementVisitDisposition::Changed
        };
        Ok(InputDisposition::Outputs(
            outputs,
            ProposalRefinementVisit {
                id: visit_id,
                parent: visit_parent,
                outcome,
                disposition,
                domain_evidence,
                realized_outputs,
                unchanged_outputs,
                work,
            },
        ))
    }
}

fn path_prefix(prefix: &RefinementCandidatePath, path: &RefinementCandidatePath) -> bool {
    prefix.backend_pool_rank == path.backend_pool_rank && path.steps.starts_with(&prefix.steps)
}
