// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Transactional multi-layer refinement behavior contracts.

use super::*;
use crate::{
    CpAssignment, EntityId, EvaluationStatus, MultiLevelScore, OperatorVisitOutcome,
    OperatorVisitParent, ProposalRefinementDraftAttemptResetScope, ProposalRefinementOutcomeAction,
    ProposalRefinementOutcomePolicy, ProposalRefinementScheduleEntry, RepairCandidate,
    RepairSource, RepairSubproblem, ScoreSchema, SearchStateVisitId, SearchStateVisitIdentity,
};

#[derive(Clone, Copy)]
enum Behavior {
    Shift(i64),
    Fixed(i64),
    Identity,
    Empty,
    FailOnRank(u64),
    Unsupported,
}

struct ScenarioRefiner {
    id: LnsOperatorId,
    maximum: u64,
    behavior: Behavior,
}

impl ScenarioRefiner {
    fn boxed(id: &str, maximum: u64, behavior: Behavior) -> Box<dyn ProposalRefiner<()>> {
        Box::new(Self {
            id: id.into(),
            maximum,
            behavior,
        })
    }
}

impl ProposalRefiner<()> for ScenarioRefiner {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.id
    }

    fn max_outputs_per_input(&self) -> u64 {
        self.maximum
    }

    fn refine(
        &mut self,
        _problem: &(),
        occurrence: &PreRefinementCandidateOccurrence,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
        match self.behavior {
            Behavior::FailOnRank(rank) if occurrence.source_pool_rank == rank => {
                Err(ProposalRefinerError::Failed {
                    code: "fixture-failure".into(),
                })
            }
            Behavior::Unsupported => Err(ProposalRefinerError::Unsupported {
                code: "fixture-unsupported".into(),
            }),
            Behavior::Empty | Behavior::FailOnRank(_) => Ok(Vec::new()),
            Behavior::Fixed(value) => draft(context, value),
            Behavior::Identity => {
                let value = i64::try_from(occurrence.source_pool_rank).map_err(|_error| {
                    ProposalRefinerError::Failed {
                        code: "fixture-rank-overflow".into(),
                    }
                })?;
                draft(context, value)
            }
            Behavior::Shift(offset) => {
                let base = i64::try_from(occurrence.source_pool_rank).map_err(|_error| {
                    ProposalRefinerError::Failed {
                        code: "fixture-rank-overflow".into(),
                    }
                })?;
                let depth = i64::try_from(occurrence.refinement_path.len()).map_err(|_error| {
                    ProposalRefinerError::Failed {
                        code: "fixture-depth-overflow".into(),
                    }
                })?;
                draft(context, offset + base + depth)
            }
        }
    }
}

fn draft(
    context: &mut OperatorWorkContext,
    value: i64,
) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
    context.reserve_draft_attempts(1)?;
    Ok(vec![OperatorCandidateDraft {
        assignment: assignment(value),
        source_label: SourceLabel::from("refiner:scenario"),
        domain_evidence: Vec::new(),
    }])
}

#[test]
fn changed_then_changed_preserves_full_paths_and_exact_visits() {
    let (mut registry, binding) = registry_and_binding(
        vec![
            ScenarioRefiner::boxed("layer:a", 1, Behavior::Shift(10)),
            ScenarioRefiner::boxed("layer:b", 1, Behavior::Shift(20)),
        ],
        vec![
            entry("layer:a", ProposalRefinementOutcomePolicy::default()),
            entry("layer:b", ProposalRefinementOutcomePolicy::default()),
        ],
    );
    let result = run(&mut registry, &binding, parents()).expect("two layers succeed");
    assert_eq!(result.candidates.len(), 2);
    assert_eq!(result.visits.len(), 4);
    assert!(
        result
            .candidates
            .iter()
            .all(|candidate| candidate.path.steps.len() == 2)
    );
    assert_eq!(result.aliases.as_slice(), []);
    assert!(result.visits.iter().all(|visit| matches!(
        visit.outcome,
        OperatorVisitOutcome::CandidatesRealized { proposal_count: 1 }
    )));
}

#[test]
fn convergence_then_later_zero_output_prunes_dead_alias_and_consumes_branch() {
    let (mut registry, binding) = registry_and_binding(
        vec![
            ScenarioRefiner::boxed("converge", 1, Behavior::Fixed(7)),
            ScenarioRefiner::boxed("drop", 1, Behavior::Empty),
        ],
        vec![
            entry("converge", ProposalRefinementOutcomePolicy::default()),
            entry("drop", ProposalRefinementOutcomePolicy::default()),
        ],
    );
    let result = run(&mut registry, &binding, parents()).expect("zero output is valid");
    assert_eq!(result.candidates.as_slice(), []);
    assert_eq!(result.aliases.as_slice(), []);
    assert_eq!(result.visits.len(), 3);
    assert!(matches!(
        result.visits.last().map(|visit| &visit.outcome),
        Some(OperatorVisitOutcome::EligibleNoProposal { .. })
    ));
}

#[test]
fn all_noop_final_branches_preserve_backend_ids_and_ranks() {
    let (mut registry, binding) = registry_and_binding(
        vec![ScenarioRefiner::boxed("identity", 1, Behavior::Identity)],
        vec![entry(
            "identity",
            ProposalRefinementOutcomePolicy::default(),
        )],
    );
    let result = run(&mut registry, &binding, parents()).expect("identity layer succeeds");
    assert_eq!(
        result
            .candidates
            .iter()
            .map(|candidate| (
                candidate.candidate.id.as_str(),
                candidate.candidate.repair_pool_rank
            ))
            .collect::<Vec<_>>(),
        vec![("backend:0", 0), ("backend:1", 1)]
    );
    assert!(
        result
            .candidates
            .iter()
            .all(|candidate| candidate.path.steps.is_empty())
    );
}

#[test]
fn convergence_alias_survives_rollback_and_changed_descendant_prefixes() {
    let rollback = ProposalRefinementOutcomePolicy {
        failed: ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough,
        ..ProposalRefinementOutcomePolicy::default()
    };
    let (mut rollback_registry, rollback_binding) = registry_and_binding(
        vec![
            ScenarioRefiner::boxed("converge", 1, Behavior::Fixed(7)),
            ScenarioRefiner::boxed("rollback", 1, Behavior::FailOnRank(0)),
        ],
        vec![
            entry("converge", ProposalRefinementOutcomePolicy::default()),
            entry("rollback", rollback),
        ],
    );
    let rolled_back = run(&mut rollback_registry, &rollback_binding, parents())
        .expect("rollback retains converged winner");
    assert_eq!(rolled_back.aliases.len(), 1);
    assert_eq!(
        rolled_back.aliases[0].retained_path,
        rolled_back.candidates[0].path
    );

    let (mut changed_registry, changed_binding) = registry_and_binding(
        vec![
            ScenarioRefiner::boxed("converge", 1, Behavior::Fixed(7)),
            ScenarioRefiner::boxed("changed", 1, Behavior::Shift(20)),
        ],
        vec![
            entry("converge", ProposalRefinementOutcomePolicy::default()),
            entry("changed", ProposalRefinementOutcomePolicy::default()),
        ],
    );
    let changed = run(&mut changed_registry, &changed_binding, parents())
        .expect("changed descendant succeeds");
    assert_eq!(changed.aliases.len(), 1);
    assert!(
        changed.candidates[0]
            .path
            .steps
            .starts_with(&changed.aliases[0].retained_path.steps)
    );
}

#[test]
fn rollback_is_transactional_for_immediate_later_and_prior_layer_cases() {
    let rollback = ProposalRefinementOutcomePolicy {
        failed: ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough,
        ..ProposalRefinementOutcomePolicy::default()
    };
    for (rank, expected_visits) in [(0, 1), (1, 2)] {
        let (mut registry, binding) = registry_and_binding(
            vec![ScenarioRefiner::boxed(
                "rollback",
                1,
                Behavior::FailOnRank(rank),
            )],
            vec![entry("rollback", rollback)],
        );
        let result = run(&mut registry, &binding, parents()).expect("rollback passes parents");
        assert_eq!(result.visits.len(), expected_visits);
        let boundaries = result
            .layer_transitions
            .iter()
            .filter_map(|transition| transition.rollback.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(boundaries.len(), 1);
        assert_eq!(
            boundaries[0].processed_input_prefix,
            u64::try_from(expected_visits).expect("fixture count")
        );
        assert_eq!(
            boundaries[0]
                .first_uninvoked
                .as_ref()
                .map(|occurrence| occurrence.source_pool_rank),
            (rank == 0).then_some(1)
        );
        assert_eq!(result.candidates.len(), 2);
        assert!(
            result
                .candidates
                .iter()
                .all(|candidate| candidate.path.steps.is_empty())
        );
        assert_eq!(result.aliases.as_slice(), []);
    }

    let (mut registry, binding) = registry_and_binding(
        vec![
            ScenarioRefiner::boxed("changed", 1, Behavior::Shift(10)),
            ScenarioRefiner::boxed("rollback", 1, Behavior::FailOnRank(1)),
        ],
        vec![
            entry("changed", ProposalRefinementOutcomePolicy::default()),
            entry("rollback", rollback),
        ],
    );
    let result =
        run(&mut registry, &binding, parents()).expect("later rollback passes prior layer");
    assert_eq!(result.visits.len(), 4);
    let boundaries = result
        .layer_transitions
        .iter()
        .filter_map(|transition| transition.rollback.as_ref())
        .collect::<Vec<_>>();
    assert_eq!(boundaries.len(), 1);
    assert_eq!(boundaries[0].schedule_slot, 1);
    assert!(
        result
            .candidates
            .iter()
            .all(|candidate| candidate.path.steps.len() == 1)
    );
}

#[test]
fn termination_retains_only_actual_invocation_history() {
    let terminate = ProposalRefinementOutcomePolicy {
        failed: ProposalRefinementOutcomeAction::TerminateRun,
        ..ProposalRefinementOutcomePolicy::default()
    };
    for (rank, expected_visits) in [(0, 1), (1, 2)] {
        let (mut registry, binding) = registry_and_binding(
            vec![ScenarioRefiner::boxed(
                "terminate",
                1,
                Behavior::FailOnRank(rank),
            )],
            vec![entry("terminate", terminate)],
        );
        let error = run(&mut registry, &binding, parents()).expect_err("termination fails closed");
        assert!(matches!(
            error,
            ProposalRefinementExecutionError::Terminated { visits, .. }
                if visits.len() == expected_visits
        ));
    }

    let (mut registry, binding) = registry_and_binding(
        vec![
            ScenarioRefiner::boxed("changed", 1, Behavior::Shift(10)),
            ScenarioRefiner::boxed("terminate", 1, Behavior::FailOnRank(1)),
        ],
        vec![
            entry("changed", ProposalRefinementOutcomePolicy::default()),
            entry("terminate", terminate),
        ],
    );
    let error = run(&mut registry, &binding, parents()).expect_err("later termination fails");
    assert!(matches!(
        error,
        ProposalRefinementExecutionError::Terminated { visits, .. } if visits.len() == 4
    ));
}

#[test]
fn explicit_drop_input_and_zero_output_have_closed_distinct_outcomes() {
    let drop_policy = ProposalRefinementOutcomePolicy {
        unsupported: ProposalRefinementOutcomeAction::DropInput,
        ..ProposalRefinementOutcomePolicy::default()
    };
    let (mut registry, binding) = registry_and_binding(
        vec![ScenarioRefiner::boxed(
            "unsupported",
            1,
            Behavior::Unsupported,
        )],
        vec![entry("unsupported", drop_policy)],
    );
    let dropped = run(&mut registry, &binding, vec![candidate("backend:0", 0, 0)])
        .expect("drop is a successful closed disposition");
    assert_eq!(dropped.candidates.as_slice(), []);
    assert!(matches!(
        dropped.visits[0].outcome,
        OperatorVisitOutcome::Unsupported { .. }
    ));

    let (mut empty_registry, empty_binding) = registry_and_binding(
        vec![ScenarioRefiner::boxed("empty", 1, Behavior::Empty)],
        vec![entry("empty", ProposalRefinementOutcomePolicy::default())],
    );
    let empty = run(
        &mut empty_registry,
        &empty_binding,
        vec![candidate("backend:0", 0, 0)],
    )
    .expect("zero output is valid");
    assert_eq!(empty.candidates.as_slice(), []);
    assert!(matches!(
        empty.visits[0].outcome,
        OperatorVisitOutcome::EligibleNoProposal { .. }
    ));
}

fn registry_and_binding(
    implementations: Vec<Box<dyn ProposalRefiner<()>>>,
    entries: Vec<ProposalRefinementScheduleEntry>,
) -> (ProposalRefinerRegistry<()>, ProposalRefinementBinding) {
    let registry = ProposalRefinerRegistry::new(implementations).expect("registry");
    let binding = registry
        .preflight(&ProposalRefinementScheduleConfig { entries })
        .expect("binding");
    (registry, binding)
}

fn entry(id: &str, outcomes: ProposalRefinementOutcomePolicy) -> ProposalRefinementScheduleEntry {
    ProposalRefinementScheduleEntry {
        operator_id: id.into(),
        enabled: true,
        max_outputs_per_input: 1,
        max_draft_attempts_per_invocation: 1,
        draft_attempt_reset_scope: ProposalRefinementDraftAttemptResetScope::PerInput,
        outcomes,
    }
}

fn run(
    registry: &mut ProposalRefinerRegistry<()>,
    binding: &ProposalRefinementBinding,
    candidates: Vec<RepairCandidate>,
) -> Result<RefinedProposalCandidates, ProposalRefinementExecutionError> {
    registry.refine_candidates(
        binding,
        &(),
        &subproblem(),
        candidates,
        None,
        Vec::new(),
        &crate::LnsEvidencePolicyConfig::default(),
        |slot, id, occurrence| {
            OperatorWorkContext::from_parent(
                OperatorVisitParent::ProposalRefinement {
                    candidate: occurrence.clone(),
                    schedule_slot: slot,
                    operator_id: id.as_str().to_owned(),
                    source_visit: SearchStateVisitIdentity {
                        run_id: "run:behavior".into(),
                        ordinal: SearchStateVisitId::RUN_START,
                    },
                },
                DeterministicRng::with_stream(11, format!("{id}:{slot}")),
                DraftAttemptMeter::new(format!("{id}:{slot}"), 1),
            )
        },
    )
}

fn assignment(value: i64) -> RepairAssignment {
    let mut assignment = CpAssignment::default();
    assignment.insert(EntityId::from("entity:x"), value);
    RepairAssignment::FiniteDomain(assignment)
}

fn candidate(id: &str, rank: u64, value: i64) -> RepairCandidate {
    RepairCandidate::new(id, RepairSource::new("backend"), assignment(value))
        .with_repair_pool_rank(rank)
}

fn parents() -> Vec<RepairCandidate> {
    vec![candidate("backend:0", 0, 0), candidate("backend:1", 1, 1)]
}

fn subproblem() -> RepairSubproblem {
    let schema = ScoreSchema::new("refinement-behavior", 1, ["hard"]).expect("schema");
    let score = MultiLevelScore::from_values(schema, [0])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible);
    RepairSubproblem::new("refinement", vec![EntityId::from("entity:x")], score)
}
