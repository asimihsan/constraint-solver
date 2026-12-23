// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Provider eligibility is executable authority, not post-hoc telemetry.

#![expect(
    clippy::wildcard_enum_match_arm,
    dead_code,
    reason = "the integration fixture fails loudly and selects one record from the full stream"
)]

#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/predecision_online.rs"]
mod predecision_online_support;

use std::{cell::Cell, rc::Rc};

use constraint_solver_core::*;
use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};
use predecision_online_support::{AuthorityProvider, action};

struct InvocationSentinel {
    invoked: Rc<Cell<bool>>,
}

impl NeighborhoodSelector<MultiRepairProblem> for InvocationSentinel {
    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        self.invoked.set(true);
        None
    }
}

struct TestObserver;

impl LnsLifecycleObserver for TestObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

#[test]
fn provider_ineligible_action_is_recorded_without_invoking_its_child() {
    let invoked = Rc::new(Cell::new(false));
    let config = LnsSearchConfig::synthetic(97, 1)
        .validate()
        .expect("config");
    let context =
        LnsDecisionEvidenceContext::new("run:ineligible", config.sha256_hex()).expect("context");
    let provider =
        AuthorityProvider::new(config.sha256_hex()).with_ineligible_action("operator:blocked");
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
    let mut selector = LnsOperatorSelector::round_robin("runtime-ineligible-selector")
        .with_slot(
            OperatorSelectionSlot::new(
                action("operator:blocked"),
                InvocationSentinel {
                    invoked: Rc::clone(&invoked),
                },
            )
            .expect("blocked slot"),
        )
        .expect("register blocked")
        .with_slot(
            OperatorSelectionSlot::new(action("operator:pool"), NamedSelector::new(vec!["pool"]))
                .expect("pool slot"),
        )
        .expect("register pool");
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![CandidateSpec::new("candidate:improvement", 1, 1)],
    )]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();

    let report = run_lns_with_validated_config_and_predecision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        config,
        context,
        providers,
        &mut TestObserver,
    )
    .expect("eligible successor runs");
    let stream = report.decision_stream.expect("decision stream");
    let domain = stream
        .events
        .iter()
        .find_map(|event| match event {
            LnsDecisionEvent::Predecision(record) => match record.as_ref() {
                LnsPredecisionEvent::OperatorDomain(entry) => Some(&entry.domain),
                _ => None,
            },
            _ => None,
        })
        .expect("operator domain");

    assert!(!invoked.get());
    assert!(matches!(
        domain.entries()[0].eligibility,
        PredecisionOperatorEligibility::Ineligible {
            reason: PredecisionOperatorIneligibilityReason::PreconditionsUnsatisfied
        }
    ));
}
