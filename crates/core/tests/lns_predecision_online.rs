// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Front-door guards for ordinary predecision evidence.

#![expect(
    dead_code,
    reason = "front-door fixtures fail loudly and shared support is intentionally partial"
)]

#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/predecision_online.rs"]
mod predecision_online_support;

use std::{cell::RefCell, rc::Rc};

use constraint_solver_core::*;

use lns_memory_support::FOCUS;
use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem};
use predecision_online_support::{AuthorityProvider, action};

struct TestObserver;
impl LnsLifecycleObserver for TestObserver {
    fn on_lifecycle_event(&mut self, _event: &constraint_solver_core::LnsLifecycleEvent) {}
}

#[derive(Default)]
struct FailingCapacitySelector {
    selected: bool,
}

impl NeighborhoodSelector<MultiRepairProblem> for FailingCapacitySelector {
    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        self.selected = true;
        None
    }
}

impl DecisionEvidenceBoundedSelector<MultiRepairProblem> for FailingCapacitySelector {
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        Err(ProposalRealizationBoundError::EmptyPortfolio)
    }
}

#[derive(Default)]
struct CapturingObserver {
    events: Vec<LnsDecisionEvent>,
    trace: Option<Rc<RefCell<Vec<&'static str>>>>,
}

impl LnsLifecycleObserver for CapturingObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}

    fn on_canonical_decision_event(&mut self, event: &LnsDecisionEvent) {
        if let Some(trace) = &self.trace
            && let LnsDecisionEvent::Predecision(record) = event
        {
            let label = match record.as_ref() {
                LnsPredecisionEvent::RunStart(_) => "event:run-start",
                LnsPredecisionEvent::ConfigurationSelected(_) => "event:configuration",
                LnsPredecisionEvent::OperatorDomain(_) => "event:operator",
                LnsPredecisionEvent::NeighborhoodDomain(_) => "event:neighborhood",
                LnsPredecisionEvent::RepairDomain(_) => "event:repair",
                LnsPredecisionEvent::ProposalPool(_) => "event:proposal",
            };
            trace.borrow_mut().push(label);
        }
        self.events.push(event.clone());
    }
}

struct SentinelSelector {
    id: &'static str,
    neighborhood: Option<Neighborhood>,
    trace: Rc<RefCell<Vec<&'static str>>>,
}

impl NeighborhoodSelector<SentinelProblem> for SentinelSelector {
    fn selector_id(&self) -> &str {
        self.id
    }

    fn select(
        &mut self,
        _problem: &SentinelProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        self.trace.borrow_mut().push(self.id);
        self.neighborhood.clone()
    }
}

struct SentinelBackend {
    inner: BatchBackend,
    trace: Rc<RefCell<Vec<&'static str>>>,
}

impl RepairBatchBackend for SentinelBackend {
    fn batch_backend_name(&self) -> &'static str {
        self.inner.batch_backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.inner.batch_capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        self.trace.borrow_mut().push("backend");
        self.inner.repair_batch(subproblem)
    }
}

struct SentinelProblem {
    inner: MultiRepairProblem,
    trace: Rc<RefCell<Vec<&'static str>>>,
}

impl LnsProblem for SentinelProblem {
    type RepairUndo = i64;
    type StateSnapshot = i64;

    fn fixture_name(&self) -> &str {
        self.inner.fixture_name()
    }

    fn current_score(&self) -> EvaluatedScore {
        self.inner.current_score()
    }

    fn build_repair_subproblem(
        &self,
        neighborhood: &Neighborhood,
    ) -> Result<RepairSubproblem, LnsRepairBuildFailure> {
        self.inner.build_repair_subproblem(neighborhood)
    }

    fn apply_repair_assignment(
        &mut self,
        context: ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        self.trace.borrow_mut().push("application");
        self.inner.apply_repair_assignment(context)
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.inner.undo_repair_assignment(undo);
    }

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        self.inner.snapshot_state()
    }

    fn restore_state(&mut self, snapshot: Self::StateSnapshot) -> Result<(), LnsStateRestoreError> {
        self.inner.restore_state(snapshot)
    }

    fn state_fingerprint(&self) -> Option<StateFingerprint> {
        self.inner.state_fingerprint()
    }

    fn retained_snapshot_bytes(&self, snapshot: &Self::StateSnapshot) -> Option<u64> {
        self.inner.retained_snapshot_bytes(snapshot)
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    clippy::wildcard_enum_match_arm,
    reason = "one end-to-end seam test retains the complete trace and mutation checks"
)]
fn ordinary_run_emits_every_prechoice_seam_before_exact_runtime_joins() {
    let trace = Rc::new(RefCell::new(Vec::new()));
    let config = LnsSearchConfig::synthetic(97, 1)
        .validate()
        .expect("config");
    let context = LnsDecisionEvidenceContext::new("run:runtime-online", config.sha256_hex())
        .expect("context");
    let provider = AuthorityProvider::new(config.sha256_hex());
    let providers = PredecisionProviderBundle::new(
        &provider,
        &provider,
        &provider,
        &provider,
        &provider,
        "policy:runtime",
        "domain:runtime",
    )
    .expect("providers");
    let empty_action = action("operator:empty");
    let pool_action = action("operator:pool");
    let empty_slot = OperatorSelectionSlot::new(
        empty_action,
        SentinelSelector {
            id: "child:empty",
            neighborhood: None,
            trace: Rc::clone(&trace),
        },
    )
    .expect("slot");
    let pool_slot = OperatorSelectionSlot::new(
        pool_action,
        SentinelSelector {
            id: "child:pool",
            neighborhood: Some(Neighborhood::new("pool", vec![EntityId::from(FOCUS)])),
            trace: Rc::clone(&trace),
        },
    )
    .expect("slot");
    let mut selector = LnsOperatorSelector::round_robin("runtime-selector")
        .with_slot(empty_slot)
        .expect("first slot")
        .with_slot(pool_slot)
        .expect("second slot");
    let backend = SentinelBackend {
        inner: BatchBackend::new(vec![(
            "pool",
            vec![CandidateSpec::new("candidate:improvement", 1, 1)],
        )]),
        trace: Rc::clone(&trace),
    };
    let mut problem = SentinelProblem {
        inner: MultiRepairProblem::new(10).with_fingerprints(),
        trace: Rc::clone(&trace),
    };
    let mut observer = CapturingObserver {
        events: Vec::new(),
        trace: Some(Rc::clone(&trace)),
    };

    let report = run_lns_with_validated_config_and_predecision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        config,
        context,
        providers,
        &mut observer,
    )
    .unwrap_or_else(|error| panic!("{error:?}; calls={:?}", provider.calls()));
    let stream = report.decision_stream.expect("decision stream");
    stream.validate().expect("online joins validate");
    assert_eq!(observer.events, stream.events);
    assert_eq!(
        provider.into_calls(),
        vec![
            "state",
            "run-start",
            "state",
            "operator",
            "neighborhood",
            "neighborhood",
            "repair",
            "proposal",
        ]
    );
    let kinds = stream
        .events
        .iter()
        .filter_map(|event| match event {
            LnsDecisionEvent::Predecision(record) => Some(match record.as_ref() {
                LnsPredecisionEvent::RunStart(_) => "run-start",
                LnsPredecisionEvent::ConfigurationSelected(_) => "configuration",
                LnsPredecisionEvent::OperatorDomain(_) => "operator",
                LnsPredecisionEvent::NeighborhoodDomain(_) => "neighborhood",
                LnsPredecisionEvent::RepairDomain(_) => "repair",
                LnsPredecisionEvent::ProposalPool(_) => "proposal",
            }),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        vec![
            "run-start",
            "configuration",
            "operator",
            "neighborhood",
            "neighborhood",
            "repair",
            "proposal",
        ]
    );
    assert_eq!(
        *trace.borrow(),
        [
            "event:run-start",
            "event:configuration",
            "event:operator",
            "event:neighborhood",
            "child:empty",
            "event:neighborhood",
            "child:pool",
            "event:repair",
            "backend",
            "event:proposal",
            "application",
            "application",
        ]
    );

    let mut duplicate_occurrence = stream.clone();
    let first_occurrence = duplicate_occurrence
        .events
        .iter()
        .find_map(|event| match event {
            LnsDecisionEvent::Predecision(record) => match record.as_ref() {
                LnsPredecisionEvent::NeighborhoodDomain(entry) => Some(entry.occurrence.clone()),
                _ => None,
            },
            _ => None,
        })
        .expect("first occurrence");
    let mut seen = 0_u8;
    for event in &mut duplicate_occurrence.events {
        if let LnsDecisionEvent::Predecision(record) = event
            && let LnsPredecisionEvent::NeighborhoodDomain(entry) = record.as_mut()
        {
            seen = seen.saturating_add(1);
            if seen == 2 {
                entry.occurrence = first_occurrence.clone();
            }
        }
    }
    assert!(duplicate_occurrence.validate().is_err());

    let mut wrong_selected_attempt = stream.clone();
    let mut visit_index = 0_u8;
    for event in &mut wrong_selected_attempt.events {
        if let LnsDecisionEvent::OperatorVisit(record) = event
            && let OperatorVisitParent::Neighborhood {
                selection_record, ..
            } = &mut record.parent
        {
            selection_record.selected = visit_index == 0;
            visit_index = visit_index.saturating_add(1);
        }
    }
    assert_eq!(visit_index, 2);
    assert!(wrong_selected_attempt.validate().is_err());
}

#[test]
fn ordinary_frontdoor_rejects_config_mismatch_before_provider_bootstrap() {
    let config = LnsSearchConfig::synthetic(97, 1)
        .validate()
        .expect("config");
    let context =
        LnsDecisionEvidenceContext::new("run:predecision", "foreign-config").expect("context");
    let mut problem = MultiRepairProblem::new(0);
    let mut selector = LnsOperatorSelector::round_robin("predecision-selector");
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![CandidateSpec::new("candidate:base", 1, 1)],
    )]);
    let unsupported = UnsupportedPredecisionProvider;
    let providers = PredecisionProviderBundle::new(
        &unsupported,
        &unsupported,
        &unsupported,
        &unsupported,
        &unsupported,
        "policy:test",
        "domain:test",
    )
    .expect("provider bundle");

    let error = run_lns_with_validated_config_and_predecision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        config,
        context,
        providers,
        &mut TestObserver,
    )
    .expect_err("foreign config must fail before provider bootstrap");
    assert!(matches!(
        error,
        constraint_solver_core::LnsRunError::DecisionContextConfigMismatch { .. }
    ));
}

#[test]
fn capacity_failure_precedes_every_provider_callback() {
    let config = LnsSearchConfig::synthetic(97, 1)
        .validate()
        .expect("config");
    let context = LnsDecisionEvidenceContext::new("run:capacity-first", config.sha256_hex())
        .expect("context");
    let provider = AuthorityProvider::new(config.sha256_hex());
    let providers = PredecisionProviderBundle::new(
        &provider,
        &provider,
        &provider,
        &provider,
        &provider,
        "policy:test",
        "domain:test",
    )
    .expect("providers");
    let mut problem = MultiRepairProblem::new(0);
    let mut selector = FailingCapacitySelector::default();
    let backend = BatchBackend::new(Vec::new());

    let error = run_lns_with_validated_config_and_predecision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        config,
        context,
        providers,
        &mut TestObserver,
    )
    .expect_err("capacity must fail before providers");

    assert!(matches!(error, LnsRunError::DecisionEvidenceCapacity(_)));
    assert!(provider.calls().is_empty());
    assert!(!selector.selected);
}

#[test]
fn exploration_is_rejected_before_provider_or_selector_mutation() {
    let mut raw = LnsSearchConfig::synthetic(97, 1);
    raw.neighborhood.phase_exploration = LnsExplorationConfig::disabled()
        .with_startup_iterations(1)
        .with_max_sequence_depth(1)
        .with_operator_repeat_attempts(1);
    let config = raw.validate().expect("exploration config");
    let context =
        LnsDecisionEvidenceContext::new("run:predecision", config.sha256_hex()).expect("context");
    let mut problem = MultiRepairProblem::new(0);
    let mut selector = LnsOperatorSelector::round_robin("predecision-selector");
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![CandidateSpec::new("candidate:base", 1, 1)],
    )]);
    let unsupported = UnsupportedPredecisionProvider;
    let providers = PredecisionProviderBundle::new(
        &unsupported,
        &unsupported,
        &unsupported,
        &unsupported,
        &unsupported,
        "policy:test",
        "domain:test",
    )
    .expect("provider bundle");

    let error = run_lns_with_validated_config_and_predecision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        config,
        context,
        providers,
        &mut TestObserver,
    )
    .expect_err("exploration must fail before ordinary provider callbacks");
    assert!(matches!(
        error,
        constraint_solver_core::LnsRunError::PredecisionExplorationUnsupported
    ));
}
