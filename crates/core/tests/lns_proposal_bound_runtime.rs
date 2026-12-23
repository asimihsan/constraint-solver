// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Runtime realization never exceeds the checked finalized-portfolio bound.

#![expect(
    clippy::expect_used,
    dead_code,
    reason = "shared runtime support exposes broader fixture helpers"
)]

#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/lns_proposal_bound_authority.rs"]
mod lns_proposal_bound_authority;
#[path = "support/lns_proposal_bound_sampled.rs"]
mod lns_proposal_bound_sampled;
#[path = "support/proposal_bound_sampled.rs"]
mod proposal_bound_sampled_support;

use std::{cell::Cell, num::NonZeroUsize};

use constraint_solver_core::{
    DestroyOperatorKind, LnsArchiveOptions, LnsExplorationConfig, LnsOperatorAction,
    LnsOperatorSelector, LnsOptions, LnsProblem, LnsRepairStatus, Neighborhood,
    NeighborhoodSelector, OperatorSelectionSlot, RepairBatch, RepairBatchBackend,
    RepairBatchValidationError, RepairCapabilities, RepairPoolBoundCapability, RepairPoolOptions,
    RepairSubproblem, StateFingerprint, run_lns,
};
use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};
use lns_proposal_bound_authority::canonical_authority;
use proposal_bound_sampled_support::sampled_neighborhood_with_pool;
#[test]
fn reachable_ordinary_fixture_meets_bound_exactly() {
    let mut action = LnsOperatorAction::new(
        "op:two-candidate",
        DestroyOperatorKind::domain("destroy:two-candidate"),
    );
    action.repair_pool = Some(RepairPoolOptions::up_to(
        NonZeroUsize::new(2).expect("two is nonzero"),
    ));
    let mut selector = LnsOperatorSelector::round_robin("runtime-bound")
        .with_slot(
            OperatorSelectionSlot::new(
                action,
                NamedSelector::new(vec!["step-0", "step-1", "step-2"]),
            )
            .expect("slot"),
        )
        .expect("portfolio");
    let options = LnsOptions::synthetic(3, 3).with_archive(LnsArchiveOptions::disabled());
    let before = canonical_authority(&selector, &options);
    let bound = selector
        .proposal_realization_bound(&options)
        .unwrap_or_else(|error| panic!("authoritative checked bound failed: {error}"));
    let backend = BatchBackend::new(vec![
        (
            "step-0",
            vec![
                CandidateSpec::new("0:a", 1, 1),
                CandidateSpec::new("0:b", 2, 2),
            ],
        ),
        (
            "step-1",
            vec![
                CandidateSpec::new("1:a", 1, 1),
                CandidateSpec::new("1:b", 2, 2),
            ],
        ),
        (
            "step-2",
            vec![
                CandidateSpec::new("2:a", 1, 1),
                CandidateSpec::new("2:b", 2, 2),
            ],
        ),
    ]);
    let mut problem = MultiRepairProblem::new(0).with_fingerprints();
    let report = run_lns(&mut problem, &mut selector, &backend, options.clone()).expect("LNS run");
    let realized = report
        .iterations
        .iter()
        .map(|iteration| u64::try_from(iteration.candidate_evaluations.len()).unwrap_or(u64::MAX))
        .sum::<u64>();

    assert_eq!(realized, 6);
    assert_eq!(realized, bound.max_realized_proposals);
    assert_eq!(canonical_authority(&selector, &options), before);
    assert_eq!(
        selector
            .proposal_realization_bound(
                &LnsOptions::synthetic(3, 3).with_archive(LnsArchiveOptions::disabled()),
            )
            .expect("post-run bound"),
        bound,
    );
}

#[test]
fn reachable_barren_startup_and_ordinary_fall_through_meet_bound_exactly() {
    let mut action =
        LnsOperatorAction::new("op:startup", DestroyOperatorKind::domain("destroy:startup"));
    action.repair_pool = Some(RepairPoolOptions::up_to(
        NonZeroUsize::new(2).expect("two is nonzero"),
    ));
    let mut selector = LnsOperatorSelector::round_robin("startup-bound")
        .with_slot(OperatorSelectionSlot::new(action, RepeatSelector("startup")).expect("slot"))
        .expect("portfolio");
    let options = LnsOptions::synthetic(3, 1)
        .with_archive(LnsArchiveOptions::disabled())
        .with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(9)
                .with_max_sequence_depth(1)
                .with_operator_repeat_attempts(2),
        );
    let bound = selector
        .proposal_realization_bound(&options)
        .expect("startup bound");
    let backend = BatchBackend::new(vec![(
        "startup",
        vec![
            CandidateSpec::new("startup:a", 1, 1),
            CandidateSpec::new("startup:b", 2, 2),
        ],
    )]);
    let mut problem = MultiRepairProblem::new(0).with_fingerprints();
    let report = run_lns(&mut problem, &mut selector, &backend, options).expect("LNS run");
    let realized = report
        .exploration_phases
        .iter()
        .flat_map(|phase| &phase.probes)
        .flat_map(|probe| &probe.steps)
        .map(|step| u64::try_from(step.candidate_evaluations.len()).unwrap_or(u64::MAX))
        .sum::<u64>();
    assert_eq!(realized, 4);
    assert_eq!(
        report.exploration_phases[0].decision,
        constraint_solver_core::LnsExplorationPhaseDecision::NoAcceptedProbe
    );
    let ordinary = report
        .iterations
        .iter()
        .map(|step| u64::try_from(step.candidate_evaluations.len()).unwrap_or(u64::MAX))
        .sum::<u64>();
    assert_eq!(ordinary, 2);
    assert_eq!(realized + ordinary, bound.max_realized_proposals);
}

#[test]
fn oversized_backend_batch_is_rejected_before_ordinary_apply_or_evaluate() {
    let (mut selector, options) = bounded_runtime_selector_and_options(false);
    let bound = selector
        .proposal_realization_bound(&options)
        .expect("ordinary bound");
    let backend = oversized_backend("ordinary");
    let mut problem = MultiRepairProblem::new(0).with_fingerprints();
    let report = run_lns(&mut problem, &mut selector, &backend, options).expect("LNS run");
    let iteration = report.iterations.first().expect("rejected iteration");

    assert_eq!(bound.max_realized_proposals, 2);
    assert_eq!(
        iteration.candidate_evaluations,
        Vec::<constraint_solver_core::RepairCandidateEvaluation>::new()
    );
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert!(matches!(
        iteration.repair_status,
        LnsRepairStatus::Built {
            outcome: constraint_solver_core::LnsBuiltRepairStatus::InvalidBatch {
                error: RepairBatchValidationError::CandidateCountExceedsRequestedMaximum {
                    requested: 2,
                    returned: 3,
                },
            },
            ..
        }
    ));
}

#[test]
fn oversized_backend_batch_is_rejected_before_exploration_apply_or_evaluate() {
    let (mut selector, options) = bounded_runtime_selector_and_options(true);
    let bound = selector
        .proposal_realization_bound(&options)
        .expect("startup bound");
    let backend = oversized_backend("startup-oversized");
    let mut problem = MultiRepairProblem::new(0).with_fingerprints();
    let report = run_lns(&mut problem, &mut selector, &backend, options).expect("LNS run");
    let phase = report.exploration_phases.first().expect("startup phase");

    assert_eq!(bound.max_realized_proposals, 6);
    assert_eq!(phase.probes.len(), 2);
    assert!(
        phase
            .probes
            .iter()
            .flat_map(|probe| &probe.steps)
            .all(|step| step.candidate_evaluations.is_empty())
    );
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert!(
        phase
            .probes
            .iter()
            .flat_map(|probe| &probe.steps)
            .all(|step| {
                matches!(
                    step.repair_status,
                    LnsRepairStatus::Built {
                        outcome: constraint_solver_core::LnsBuiltRepairStatus::InvalidBatch {
                            error:
                                RepairBatchValidationError::CandidateCountExceedsRequestedMaximum {
                                    requested: 2,
                                    returned: 3,
                                }
                        },
                        ..
                    }
                )
            })
    );
}

#[derive(Clone, Debug)]
struct RepeatSelector(&'static str);

impl NeighborhoodSelector<MultiRepairProblem> for RepeatSelector {
    fn selector_id(&self) -> &str {
        self.0
    }

    fn repair_pool_bound_capability(&self) -> RepairPoolBoundCapability {
        RepairPoolBoundCapability::Explicit(NonZeroUsize::new(2).expect("two is nonzero"))
    }

    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(Neighborhood::new(self.0, vec!["entity:focus".into()]))
    }
}

fn bounded_runtime_selector_and_options(
    exploration: bool,
) -> (LnsOperatorSelector<MultiRepairProblem>, LnsOptions) {
    let name = if exploration {
        "startup-oversized"
    } else {
        "ordinary"
    };
    let mut action =
        LnsOperatorAction::new("op:bounded", DestroyOperatorKind::domain("destroy:bounded"));
    action.repair_pool = Some(RepairPoolOptions::up_to(
        NonZeroUsize::new(2).expect("two is nonzero"),
    ));
    let selector = LnsOperatorSelector::round_robin("bounded")
        .with_slot(OperatorSelectionSlot::new(action, RepeatSelector(name)).expect("slot"))
        .expect("portfolio");
    let mut options = LnsOptions::synthetic(3, 1).with_archive(LnsArchiveOptions::disabled());
    if exploration {
        options = options.with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(1)
                .with_operator_repeat_attempts(2),
        );
    }
    (selector, options)
}

fn oversized_backend(name: &'static str) -> BatchBackend {
    BatchBackend::new(vec![(
        name,
        vec![
            CandidateSpec::new("oversized:a", 1, 1),
            CandidateSpec::new("oversized:b", 2, 2),
            CandidateSpec::new("oversized:c", 3, 3),
        ],
    )])
}

#[test]
fn domain_request_above_finalized_maximum_never_reaches_backend_ordinary_or_exploration() {
    for exploration in [false, true] {
        let (mut selector, mut options) = bounded_override_selector();
        if exploration {
            options = options.with_exploration(
                LnsExplorationConfig::disabled()
                    .with_startup_iterations(1)
                    .with_max_sequence_depth(1)
                    .with_operator_repeat_attempts(2),
            );
        }
        let backend = CountingBackend::default();
        let mut problem = OversizedRequestProblem::new();
        let report = run_lns(&mut problem, &mut selector, &backend, options).expect("LNS run");
        let statuses = if exploration {
            report.exploration_phases[0]
                .probes
                .iter()
                .flat_map(|probe| &probe.steps)
                .map(|step| &step.repair_status)
                .collect::<Vec<_>>()
        } else {
            report
                .iterations
                .iter()
                .map(|iteration| &iteration.repair_status)
                .collect::<Vec<_>>()
        };
        assert_ne!(
            statuses,
            Vec::<&constraint_solver_core::LnsRepairStatus>::new()
        );
        assert!(statuses.iter().all(|status| {
            matches!(
                status,
                LnsRepairStatus::Built {
                    outcome: constraint_solver_core::LnsBuiltRepairStatus::InvalidBatch {
                        error: RepairBatchValidationError::RequestedPoolExceedsFinalizedMaximum {
                            requested: 3,
                            finalized_maximum: 2,
                        }
                    },
                    ..
                }
            )
        }));
        assert_eq!(backend.calls.get(), 0);
        assert_eq!(problem.inner.applied_values, Vec::<i64>::new());
    }
}

fn bounded_override_selector() -> (LnsOperatorSelector<OversizedRequestProblem>, LnsOptions) {
    let action = LnsOperatorAction::new(
        "op:domain-override",
        DestroyOperatorKind::domain("destroy:domain-override"),
    );
    let selector = LnsOperatorSelector::round_robin("domain-override")
        .with_slot(
            OperatorSelectionSlot::new(action, OverrideSelector).expect("domain override slot"),
        )
        .expect("portfolio");
    (
        selector,
        LnsOptions::synthetic(1, 1).with_archive(LnsArchiveOptions::disabled()),
    )
}

struct OversizedRequestProblem {
    inner: MultiRepairProblem,
}

impl OversizedRequestProblem {
    const fn new() -> Self {
        Self {
            inner: MultiRepairProblem::new(0).with_fingerprints(),
        }
    }
}

impl LnsProblem for OversizedRequestProblem {
    type RepairUndo = i64;
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        "oversized-request"
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        self.inner.current_score()
    }

    fn build_repair_subproblem(
        &self,
        neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, constraint_solver_core::LnsRepairBuildFailure> {
        Ok(RepairSubproblem::new(
            neighborhood.name.clone(),
            neighborhood.free_entities.clone(),
            self.current_score(),
        )
        .with_repair_pool(RepairPoolOptions::up_to(
            NonZeroUsize::new(3).expect("three is nonzero"),
        )))
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        self.inner.apply_repair_assignment(context)
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.inner.undo_repair_assignment(undo);
    }

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        Some(self.inner.focus)
    }

    fn restore_state(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), constraint_solver_core::LnsStateRestoreError> {
        self.inner.focus = snapshot;
        Ok(())
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        Some(StateFingerprint::new(format!("focus:{}", self.inner.focus)))
    }
}

#[derive(Clone, Debug)]
struct OverrideSelector;

impl NeighborhoodSelector<OversizedRequestProblem> for OverrideSelector {
    fn selector_id(&self) -> &str {
        "override-child"
    }

    fn repair_pool_bound_capability(&self) -> RepairPoolBoundCapability {
        RepairPoolBoundCapability::Explicit(NonZeroUsize::new(2).expect("two is nonzero"))
    }

    fn select(
        &mut self,
        _problem: &OversizedRequestProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(Neighborhood::new(
            "domain-override",
            vec!["entity:focus".into()],
        ))
    }
}

#[derive(Default)]
struct CountingBackend {
    calls: Cell<u64>,
}

impl RepairBatchBackend for CountingBackend {
    fn batch_backend_name(&self) -> &'static str {
        "counting-backend"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities::default()
    }

    fn repair_batch(&self, _subproblem: &RepairSubproblem) -> RepairBatch {
        self.calls.set(self.calls.get().saturating_add(1));
        RepairBatch::timeout()
    }
}

#[derive(Clone, Debug)]
struct SampledSelector;

impl NeighborhoodSelector<MultiRepairProblem> for SampledSelector {
    fn selector_id(&self) -> &str {
        "sampled-child"
    }

    fn repair_pool_bound_capability(&self) -> RepairPoolBoundCapability {
        RepairPoolBoundCapability::Explicit(NonZeroUsize::new(2).expect("two is nonzero"))
    }

    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        Some(sampled_neighborhood_with_pool(3))
    }
}
