// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Model-only controls for the visit and operator-selection wire contract.

#![cfg(not(target_arch = "wasm32"))]

use constraint_solver_model::{
    OperatorIneligibilityReason, OperatorSelectionPolicyKind, SearchStateVisitId,
    SearchStateVisitIdentity,
};
use proptest::prelude::*;

#[test]
fn operator_labels_match_their_wire_for_every_variant() {
    use OperatorIneligibilityReason as Reason;
    use OperatorSelectionPolicyKind as Policy;

    for (reason, label) in [
        (
            Reason::SelectorReturnedNoNeighborhood,
            "selector-returned-no-neighborhood",
        ),
        (
            Reason::PreconditionsUnsatisfied,
            "preconditions-unsatisfied",
        ),
        (Reason::CapabilityUnavailable, "capability-unavailable"),
        (Reason::Disabled, "disabled"),
    ] {
        let wire = serde_json::to_string(&reason).expect("operator reason serializes");
        assert_eq!(reason.label(), label);
        assert_eq!(wire, format!("\"{label}\""));
        assert_eq!(
            serde_json::from_str::<Reason>(&wire).expect("operator reason round-trips"),
            reason
        );
    }

    for (policy, label) in [
        (Policy::UniformRandom, "uniform-random"),
        (Policy::RoundRobin, "round-robin"),
        (Policy::PortfolioSweep, "portfolio-sweep"),
        (Policy::StaticWeighted, "static-weighted"),
        (Policy::SegmentedRoulette, "segmented-roulette"),
        (Policy::Ucb, "ucb"),
        (Policy::DirichletTs, "dirichlet-ts"),
    ] {
        let wire = serde_json::to_string(&policy).expect("operator policy serializes");
        assert_eq!(policy.label(), label);
        assert_eq!(wire, format!("\"{label}\""));
        assert_eq!(
            serde_json::from_str::<Policy>(&wire).expect("operator policy round-trips"),
            policy
        );
    }
}

#[test]
fn visit_ordinals_preserve_zero_and_never_wrap() {
    for (ordinal, successor) in [
        (SearchStateVisitId::RUN_START, Some(SearchStateVisitId(1))),
        (SearchStateVisitId(u64::MAX), None),
    ] {
        let identity = SearchStateVisitIdentity {
            run_id: "checked".into(),
            ordinal,
        };
        let wire = serde_json::to_string(&identity).expect("boundary visit serializes");
        assert_eq!(
            wire,
            format!(r#"{{"run_id":"checked","ordinal":{}}}"#, ordinal.0),
        );
        assert_eq!(
            serde_json::from_str::<SearchStateVisitIdentity>(&wire)
                .expect("boundary visit round-trips"),
            identity
        );
        assert_eq!(ordinal.checked_next(), successor);
    }
}

proptest! {
    #[test]
    fn visit_wire_preserves_run_and_full_ordinal(
        run_id in "[A-Za-z0-9_-]{1,32}",
        ordinal in any::<u64>(),
    ) {
        let identity = SearchStateVisitIdentity {
            run_id: run_id.clone(),
            ordinal: SearchStateVisitId(ordinal),
        };
        let wire = serde_json::to_value(&identity)?;
        prop_assert_eq!(&wire, &serde_json::json!({
            "run_id": run_id,
            "ordinal": ordinal,
        }));
        let decoded = serde_json::from_value::<SearchStateVisitIdentity>(wire)?;
        let other_run = SearchStateVisitIdentity {
            run_id: format!("other:{}", identity.run_id),
            ordinal: identity.ordinal,
        };
        prop_assert_ne!(&decoded, &other_run);
        prop_assert_eq!(decoded, identity);
    }
}
