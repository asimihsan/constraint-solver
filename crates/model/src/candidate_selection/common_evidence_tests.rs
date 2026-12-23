// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Lifecycle laws for the common candidate-selection evidence envelope.

use proptest::prelude::*;

use super::CandidateSelectionCommonEvidence;
use crate::{
    BackendSlot, CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest,
    CandidateSelectionProblemShape, CpSolveBudget,
};

fn pool_request(
    capacity: usize,
    policy: CandidateSelectionPoolPolicy,
) -> CandidateSelectionPoolRequest {
    CandidateSelectionPoolRequest::new(
        std::num::NonZeroUsize::new(capacity).expect("test capacities are non-zero"),
        policy,
    )
}

fn not_started() -> CandidateSelectionCommonEvidence {
    CandidateSelectionCommonEvidence::not_started()
        .backend(BackendSlot::new(2))
        .problem_shape(CandidateSelectionProblemShape::empty())
        .pool_request(pool_request(
            1,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .budget(CpSolveBudget::Unbounded)
        .call()
}

fn terminated_with_prunes(prunes: u64) -> CandidateSelectionCommonEvidence {
    CandidateSelectionCommonEvidence::terminated_with_work()
        .backend(BackendSlot::new(2))
        .problem_shape(CandidateSelectionProblemShape::empty())
        .pool_request(pool_request(
            1,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .budget(CpSolveBudget::Unbounded)
        .termination(crate::CandidateSelectionSearchTermination::FrontierExhausted)
        .work(
            crate::CandidateSelectionSearchWork::builder()
                .empty_domain_prunes(prunes)
                .build(),
        )
        .call()
}

/// A terminal that retained no chain names the reason from its counters,
/// so an observed contradiction is never published as unobserved.
#[test]
fn an_observed_contradiction_is_never_reported_as_unobserved() {
    assert_eq!(
        *terminated_with_prunes(1).retained_contradiction(),
        crate::CandidateSelectionRetainedContradiction::Absent(
            crate::CandidateSelectionContradictionAbsence::InferenceNotRetained
        )
    );
}

/// Negative control: the same constructor over zero prunes still reports
/// `NotObserved`, so the reason reads the state rather than replacing one
/// constant with another.
#[test]
fn a_traversal_without_a_prune_still_reports_nothing_observed() {
    assert_eq!(
        *terminated_with_prunes(0).retained_contradiction(),
        crate::CandidateSelectionRetainedContradiction::Absent(
            crate::CandidateSelectionContradictionAbsence::NotObserved
        )
    );
}

/// A backend without portable counters cannot make either claim, so it
/// says that rather than borrowing the stronger one.
#[test]
fn a_counterless_traversal_names_its_counters_unavailable() {
    let evidence = CandidateSelectionCommonEvidence::terminated_without_work()
        .backend(BackendSlot::new(2))
        .problem_shape(CandidateSelectionProblemShape::empty())
        .pool_request(pool_request(
            1,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .budget(CpSolveBudget::Unbounded)
        .termination(crate::CandidateSelectionSearchTermination::FrontierExhausted)
        .assignments(super::CandidateSelectionAssignmentsDisposition::Unavailable)
        .call();
    assert_eq!(
        *evidence.retained_contradiction(),
        crate::CandidateSelectionRetainedContradiction::Absent(
            crate::CandidateSelectionContradictionAbsence::CountersUnavailable
        )
    );
}

/// The decoder is the only path that names an absence reason directly, so
/// it re-derives the same correspondence and rejects a disagreement.
#[test]
fn direct_wire_rejects_not_observed_beside_a_non_zero_prune_count() {
    let mut encoded =
        serde_json::to_value(terminated_with_prunes(1)).expect("serialize common evidence");
    encoded["retained_contradiction"] = serde_json::json!({ "Absent": "NotObserved" });
    assert!(
        serde_json::from_value::<CandidateSelectionCommonEvidence>(encoded).is_err(),
        "a decoded report must not claim nothing was observed after a prune"
    );
}

/// Negative control for the decoder law: the honest reason still decodes,
/// so the rejection above is the disagreement and not the field's shape.
#[test]
fn direct_wire_accepts_the_derived_reason_beside_the_same_counters() {
    let evidence = terminated_with_prunes(1);
    let encoded = serde_json::to_value(&evidence).expect("serialize common evidence");
    let decoded: CandidateSelectionCommonEvidence =
        serde_json::from_value(encoded).expect("the derived reason round trips");
    assert_eq!(decoded, evidence);
}

#[test]
fn direct_wire_round_trip_uses_the_shared_lifecycle_validator() {
    let evidence = not_started();
    let encoded = serde_json::to_value(&evidence).expect("serialize common evidence");
    let decoded: CandidateSelectionCommonEvidence =
        serde_json::from_value(encoded).expect("valid lifecycle round trips");
    assert_eq!(decoded, evidence);
}

#[test]
fn direct_wire_rejects_terminated_work_not_started() {
    let mut encoded = serde_json::to_value(not_started()).expect("serialize common evidence");
    encoded["termination"] = serde_json::json!({
        "Terminated": "FrontierExhausted"
    });
    assert!(
        serde_json::from_value::<CandidateSelectionCommonEvidence>(encoded).is_err(),
        "direct decoding must enforce the same lifecycle as flattened report evidence"
    );
}

#[derive(Clone, Copy)]
enum LifecycleConstructor {
    NotStarted,
    BackendFailedBeforeSearch,
    TerminatedWithWork,
    TerminatedWithoutWork,
}

impl LifecycleConstructor {
    const ALL: [Self; 4] = [
        Self::NotStarted,
        Self::BackendFailedBeforeSearch,
        Self::TerminatedWithWork,
        Self::TerminatedWithoutWork,
    ];
}

fn lifecycle_evidence(
    constructor: LifecycleConstructor,
    request: CandidateSelectionPoolRequest,
) -> CandidateSelectionCommonEvidence {
    let backend = BackendSlot::new(2);
    let shape = CandidateSelectionProblemShape::empty();
    let budget = CpSolveBudget::Unbounded;
    match constructor {
        LifecycleConstructor::NotStarted => CandidateSelectionCommonEvidence::not_started()
            .backend(backend)
            .problem_shape(shape)
            .pool_request(request)
            .budget(budget)
            .call(),
        LifecycleConstructor::BackendFailedBeforeSearch => {
            CandidateSelectionCommonEvidence::backend_failed_before_search()
                .backend(backend)
                .problem_shape(shape)
                .pool_request(request)
                .budget(budget)
                .call()
        }
        LifecycleConstructor::TerminatedWithWork => {
            CandidateSelectionCommonEvidence::terminated_with_work()
                .backend(backend)
                .problem_shape(shape)
                .pool_request(request)
                .budget(budget)
                .termination(crate::CandidateSelectionSearchTermination::FrontierExhausted)
                .work(
                    crate::CandidateSelectionSearchWork::builder()
                        .empty_domain_prunes(0)
                        .build(),
                )
                .call()
        }
        LifecycleConstructor::TerminatedWithoutWork => {
            CandidateSelectionCommonEvidence::terminated_without_work()
                .backend(backend)
                .problem_shape(shape)
                .pool_request(request)
                .budget(budget)
                .termination(crate::CandidateSelectionSearchTermination::FrontierExhausted)
                .assignments(super::CandidateSelectionAssignmentsDisposition::Unavailable)
                .call()
        }
    }
}

/// Every public common-evidence lifecycle constructor preserves the complete
/// capacity-plus-policy request at the direct serde boundary.
#[test]
fn every_lifecycle_constructor_round_trips_pool_request_matrix() {
    for capacity in [1, 8, 32] {
        for policy in [
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ] {
            let request = pool_request(capacity, policy);
            for constructor in LifecycleConstructor::ALL {
                let evidence = lifecycle_evidence(constructor, request);
                let encoded = serde_json::to_value(&evidence).expect("common evidence serializes");
                let decoded: CandidateSelectionCommonEvidence =
                    serde_json::from_value(encoded).expect("common evidence round trips");
                assert_eq!(decoded, evidence);
                assert_eq!(decoded.pool_request(), request);
            }
        }
    }
}

// The common envelope's request law holds for arbitrary valid capacities and
// either policy, not only for the three fixed retention capacities.
proptest::proptest! {
    #[test]
    fn generated_lifecycle_round_trip_preserves_pool_request(
        capacity in 1_usize..=256,
        policy in prop::sample::select(&[
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ]),
    ) {
        let request = pool_request(capacity, policy);
        for constructor in LifecycleConstructor::ALL {
            let evidence = lifecycle_evidence(constructor, request);
            let encoded = serde_json::to_value(&evidence).expect("common evidence serializes");
            let decoded: CandidateSelectionCommonEvidence =
                serde_json::from_value(encoded).expect("common evidence round trips");
            prop_assert_eq!(decoded.pool_request(), request);
        }
    }
}
