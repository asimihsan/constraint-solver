// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    CpAssignment, EntityId, EvaluationStatus, MultiLevelScore, OperatorVisitParent,
    ProposalRefinementDraftAttemptResetScope, ProposalRefinementOutcomePolicy,
    ProposalRefinementScheduleEntry, RepairCandidate, RepairSource, RepairSubproblem, ScoreSchema,
    SearchStateVisitId, SearchStateVisitIdentity,
};

struct StubRefiner {
    operator_id: LnsOperatorId,
    maximum: u64,
}

impl StubRefiner {
    fn boxed(id: &str, maximum: u64) -> Box<dyn ProposalRefiner<()>> {
        Box::new(Self {
            operator_id: LnsOperatorId::from(id),
            maximum,
        })
    }
}

impl ProposalRefiner<()> for StubRefiner {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.operator_id
    }

    fn max_outputs_per_input(&self) -> u64 {
        self.maximum
    }

    fn refine(
        &mut self,
        _problem: &(),
        _occurrence: &PreRefinementCandidateOccurrence,
        _context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
        Ok(Vec::new())
    }
}

fn entry(id: &str, enabled: bool, maximum: u64) -> ProposalRefinementScheduleEntry {
    ProposalRefinementScheduleEntry {
        operator_id: LnsOperatorId::from(id),
        enabled,
        max_outputs_per_input: maximum,
        max_draft_attempts_per_invocation: maximum,
        draft_attempt_reset_scope: ProposalRefinementDraftAttemptResetScope::PerInput,
        outcomes: ProposalRefinementOutcomePolicy::default(),
    }
}

#[test]
fn registry_rejects_empty_and_duplicate_runtime_ids() {
    assert!(matches!(
        ProposalRefinerRegistry::new(vec![StubRefiner::boxed("", 1)]),
        Err(ProposalRefinementPreflightError::EmptyRuntimeId)
    ));
    assert!(matches!(
        ProposalRefinerRegistry::new(vec![
            StubRefiner::boxed("refine:a", 1),
            StubRefiner::boxed("refine:a", 1),
        ]),
        Err(ProposalRefinementPreflightError::DuplicateRuntimeId { operator_id })
            if operator_id == LnsOperatorId::from("refine:a")
    ));
}

#[test]
fn preflight_binds_only_enabled_entries_in_schedule_order() {
    let registry = ProposalRefinerRegistry::new(vec![
        StubRefiner::boxed("refine:b", 3),
        StubRefiner::boxed("unused", 9),
        StubRefiner::boxed("refine:a", 2),
    ])
    .expect("valid registry");
    let schedule = ProposalRefinementScheduleConfig {
        entries: vec![
            entry("refine:a", true, 2),
            entry("disabled-and-missing", false, 7),
            entry("refine:b", true, 3),
        ],
    };

    let binding = registry.preflight(&schedule).expect("valid binding");
    assert_eq!(
        binding.operator_ids().cloned().collect::<Vec<_>>(),
        vec![
            LnsOperatorId::from("refine:a"),
            LnsOperatorId::from("refine:b")
        ]
    );
    assert_eq!(
        binding
            .compose_bound(ProposalRealizationBound {
                max_realized_proposals: 5,
                max_operator_visits: 11,
            })
            .expect("bounded composition"),
        ProposalRealizationBound {
            max_realized_proposals: 30,
            max_operator_visits: 26,
        }
    );
}

#[test]
fn preflight_rejects_missing_and_mismatched_enabled_entries() {
    let registry = ProposalRefinerRegistry::new(vec![StubRefiner::boxed("refine:a", 2)])
        .expect("valid registry");
    assert!(matches!(
        registry.preflight(&ProposalRefinementScheduleConfig {
            entries: vec![entry("missing", true, 1)],
        }),
        Err(ProposalRefinementPreflightError::MissingEnabledRuntime {
            schedule_slot: 0,
            ..
        })
    ));
    assert!(matches!(
        registry.preflight(&ProposalRefinementScheduleConfig {
            entries: vec![entry("refine:a", true, 3)],
        }),
        Err(ProposalRefinementPreflightError::MultiplicityMismatch {
            configured: 3,
            runtime: 2,
            ..
        })
    ));
}

#[test]
fn empty_schedule_is_identity_and_checked_bound_overflow_fails() {
    let registry = ProposalRefinerRegistry::new(vec![StubRefiner::boxed("unused", 2)])
        .expect("valid registry");
    let empty = registry
        .preflight(&ProposalRefinementScheduleConfig::disabled())
        .expect("empty schedule is valid");
    let base = ProposalRealizationBound {
        max_realized_proposals: u64::MAX,
        max_operator_visits: 4,
    };
    assert_eq!(empty.compose_bound(base), Ok(base));

    let expanded = registry
        .preflight(&ProposalRefinementScheduleConfig {
            entries: vec![entry("unused", true, 2)],
        })
        .expect("valid expansion");
    assert!(matches!(
        expanded.compose_bound(base),
        Err(ProposalRefinementPreflightError::ArithmeticOverflow {
            operation: ProposalBoundArithmeticOperation::Multiply,
            left: u64::MAX,
            right: 2,
        })
    ));
}

#[test]
fn refinement_visit_capacity_uses_checked_prefix_expansion() {
    let registry = ProposalRefinerRegistry::new(vec![
        StubRefiner::boxed("refine:wide", u64::MAX),
        StubRefiner::boxed("refine:next", 2),
    ])
    .expect("valid registry");
    assert!(matches!(
        registry.preflight(&ProposalRefinementScheduleConfig {
            entries: vec![
                entry("refine:wide", true, u64::MAX),
                entry("refine:next", true, 2),
            ],
        }),
        Err(ProposalRefinementPreflightError::ArithmeticOverflow { .. }
            | ProposalRefinementPreflightError::SearchConfig(_))
    ));

    let one = ProposalRefinerRegistry::new(vec![StubRefiner::boxed("refine:one", 1)])
        .expect("valid registry")
        .preflight(&ProposalRefinementScheduleConfig {
            entries: vec![entry("refine:one", true, 1)],
        })
        .expect("valid binding");
    assert!(matches!(
        one.compose_bound(ProposalRealizationBound {
            max_realized_proposals: 1,
            max_operator_visits: u64::MAX,
        }),
        Err(ProposalRefinementPreflightError::ArithmeticOverflow {
            operation: ProposalBoundArithmeticOperation::Add,
            left: u64::MAX,
            right: 1,
        })
    ));
}

struct ExpandingRefiner {
    operator_id: LnsOperatorId,
    values: Vec<i64>,
}

impl ProposalRefiner<()> for ExpandingRefiner {
    fn operator_id(&self) -> &LnsOperatorId {
        &self.operator_id
    }

    fn max_outputs_per_input(&self) -> u64 {
        u64::try_from(self.values.len()).expect("small fixture")
    }

    fn refine(
        &mut self,
        _problem: &(),
        _occurrence: &PreRefinementCandidateOccurrence,
        context: &mut OperatorWorkContext,
    ) -> Result<Vec<OperatorCandidateDraft>, ProposalRefinerError> {
        let count =
            u64::try_from(self.values.len()).map_err(|_error| ProposalRefinerError::Failed {
                code: "fixture-output-count-overflow".into(),
            })?;
        context.reserve_draft_attempts(count)?;
        Ok(self
            .values
            .iter()
            .map(|&value| OperatorCandidateDraft {
                assignment: assignment(value),
                source_label: SourceLabel::from("refiner:fixture"),
                domain_evidence: Vec::new(),
            })
            .collect())
    }
}

#[test]
fn execution_normalizes_expands_and_records_convergent_aliases() {
    let mut registry = ProposalRefinerRegistry::new(vec![Box::new(ExpandingRefiner {
        operator_id: LnsOperatorId::from("refine:expand"),
        values: vec![2, 2],
    })])
    .expect("valid registry");
    let binding = registry
        .preflight(&ProposalRefinementScheduleConfig {
            entries: vec![entry("refine:expand", true, 2)],
        })
        .expect("valid binding");
    let subproblem = subproblem();
    let parents = vec![candidate("backend:0", 0, 0), candidate("backend:1", 1, 1)];
    let result = registry
        .refine_candidates(
            &binding,
            &(),
            &subproblem,
            parents,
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
                            run_id: "run:fixture".to_owned(),
                            ordinal: SearchStateVisitId::RUN_START,
                        },
                    },
                    DeterministicRng::with_stream(7, format!("{id}:0")),
                    DraftAttemptMeter::new(format!("{id}:0"), 2),
                )
            },
        )
        .expect("refinement succeeds");

    assert_eq!(result.candidates.len(), 1);
    assert_eq!(
        result.candidates[0].candidate.id.as_str(),
        "refinement:final:0"
    );
    assert_eq!(result.candidates[0].candidate.repair_pool_rank, 0);
    assert_eq!(result.candidates[0].path.backend_pool_rank, 0);
    assert_eq!(result.aliases.len(), 3);
    assert!(
        result
            .aliases
            .iter()
            .all(|alias| alias.retained_path == result.candidates[0].path)
    );
}

#[test]
fn execution_rejects_out_of_scope_drafts_before_publication() {
    let mut registry = ProposalRefinerRegistry::new(vec![Box::new(ExpandingRefiner {
        operator_id: LnsOperatorId::from("refine:scope"),
        values: vec![2],
    })])
    .expect("valid registry");
    let binding = registry
        .preflight(&ProposalRefinementScheduleConfig {
            entries: vec![entry("refine:scope", true, 1)],
        })
        .expect("valid binding");
    let mut restricted = subproblem();
    restricted.free_entities = vec![EntityId::from("different")];
    let error = registry
        .refine_candidates(
            &binding,
            &(),
            &restricted,
            vec![candidate("backend:0", 0, 0)],
            None,
            Vec::new(),
            &crate::LnsEvidencePolicyConfig::default(),
            |_slot, _id, occurrence| {
                OperatorWorkContext::from_parent(
                    OperatorVisitParent::ProposalRefinement {
                        candidate: occurrence.clone(),
                        schedule_slot: 0,
                        operator_id: "refine:scope".to_owned(),
                        source_visit: SearchStateVisitIdentity {
                            run_id: "run:fixture".to_owned(),
                            ordinal: SearchStateVisitId::RUN_START,
                        },
                    },
                    DeterministicRng::new(7),
                    DraftAttemptMeter::new("scope", 1),
                )
            },
        )
        .expect_err("scope violation must fail closed");
    assert!(matches!(
        error,
        ProposalRefinementExecutionError::PostInvocation {
            failure: ProposalRefinementInvocationFailure::ScopeViolation {
                ignored_count: 1,
                ..
            },
            visits,
        } if visits.len() == 1
    ));
}

#[test]
fn mixed_unchanged_and_changed_outputs_count_only_changed_descendants() {
    let mut registry = ProposalRefinerRegistry::new(vec![Box::new(ExpandingRefiner {
        operator_id: LnsOperatorId::from("refine:mixed"),
        values: vec![0, 2],
    })])
    .expect("valid registry");
    let binding = registry
        .preflight(&ProposalRefinementScheduleConfig {
            entries: vec![entry("refine:mixed", true, 2)],
        })
        .expect("valid binding");
    let result = registry
        .refine_candidates(
            &binding,
            &(),
            &subproblem(),
            vec![candidate("refinement:final:1", 0, 0)],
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
                            run_id: "run:mixed".to_owned(),
                            ordinal: SearchStateVisitId::RUN_START,
                        },
                    },
                    DeterministicRng::new(7),
                    DraftAttemptMeter::new("mixed", 2),
                )
            },
        )
        .expect("mixed refinement succeeds");
    assert_eq!(result.candidates.len(), 2);
    assert_eq!(
        result.candidates[0].candidate.id.as_str(),
        "refinement:final:1"
    );
    assert_eq!(result.candidates[0].path.steps.as_slice(), []);
    assert_eq!(
        result.candidates[1].candidate.id.as_str(),
        "refinement:final:1:1"
    );
    assert_eq!(result.candidates[0].candidate.repair_pool_rank, 0);
    assert_eq!(result.candidates[1].candidate.repair_pool_rank, 1);
    assert!(matches!(
        result.visits.as_slice(),
        [ProposalRefinementVisit {
            outcome: crate::OperatorVisitOutcome::CandidatesRealized { proposal_count: 1 },
            realized_outputs,
            ..
        }] if realized_outputs.len() == 1
    ));
}

#[test]
fn work_identity_ignores_positional_schedule_slots() {
    let operator_id = LnsOperatorId::from("refine:stable");
    let occurrence = PreRefinementCandidateOccurrence {
        source_candidate_id: "candidate:root".into(),
        source_pool_rank: 3,
        source_assignment_fingerprint: assignment(7).fingerprint(),
        refinement_path: vec![crate::RefinementPathStep {
            schedule_slot: 1,
            visit_ordinal: 4,
            child_ordinal: 2,
        }],
    };
    let mut shifted = occurrence.clone();
    shifted.refinement_path[0].schedule_slot = 8;

    assert_eq!(
        refinement_work_identity("run:stable", &operator_id, &occurrence),
        refinement_work_identity("run:stable", &operator_id, &shifted),
        "inserting disabled or unchanged schedule entries must not perturb another refiner's RNG"
    );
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

fn subproblem() -> RepairSubproblem {
    let schema = ScoreSchema::new("refinement-test", 1, ["hard"]).expect("valid schema");
    let score = MultiLevelScore::from_values(schema, [0])
        .expect("matching score")
        .evaluated(EvaluationStatus::ModelFeasible);
    RepairSubproblem::new("refinement", vec![EntityId::from("entity:x")], score)
}
