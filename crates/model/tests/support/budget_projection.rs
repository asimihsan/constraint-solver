// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![expect(clippy::expect_used, reason = "proof failures name the operands")]

use std::{num::NonZeroU64, time::Duration};

use constraint_solver_model::{CpSolveBudget, CpSolveBudgetProjection, SearchCycleLimits};
use deterministic_rng::{DeterministicRng, Rng as _};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
#[serde(tag = "record")]
enum Buffered {
    Budget { budget: CpSolveBudgetProjection },
}

fn round_trip(budget: CpSolveBudget) -> Value {
    let projection = budget.projection();
    assert_eq!(
        projection.kind(),
        budget.kind(),
        "the solver owns the recorded kind"
    );
    assert_eq!(
        projection.value(),
        budget.value(),
        "the solver owns the recorded value"
    );
    assert_eq!(
        projection.scope(),
        budget.scope(),
        "the solver owns the recorded scope"
    );
    let wire = serde_json::to_string(&projection).expect("projection encodes");
    assert_eq!(
        serde_json::from_str::<CpSolveBudgetProjection>(&wire).expect("projection decodes"),
        projection,
        "direct read preserves the whole budget",
    );
    let enclosed = format!(r#"{{"record":"Budget","budget":{wire}}}"#);
    let Buffered::Budget { budget: actual } =
        serde_json::from_str(&enclosed).expect("buffered projection decodes");
    assert_eq!(
        actual, projection,
        "buffered read preserves the whole budget"
    );
    serde_json::from_str(&wire).expect("wire has a JSON object")
}

fn nonzero(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap_or(NonZeroU64::MIN)
}

/// Checks that canonical budgets retain their operands in both reader contexts.
pub fn round_trips_canonical_budgets() {
    assert_eq!(
        round_trip(CpSolveBudget::Unbounded),
        json!({"kind":"Unbounded", "value":"Unbounded", "scope":"whole-request"}),
        "unbounded retains its string value and scope"
    );
    let mut rng = DeterministicRng::with_stream(0x5e41_0bed, "budget-projection");
    for index in 0_u32..128 {
        let first = if index == 0 { u64::MAX } else { rng.next_u64() };
        let second = rng.next_u64();
        let nanos = if index == 0 {
            999_999_999
        } else {
            u32::try_from(second.rem_euclid(1_000_000_000)).expect("nanoseconds fit u32")
        };
        assert_eq!(
            round_trip(CpSolveBudget::AssignmentLimit(nonzero(first))),
            json!({"kind":"AssignmentLimit", "value":{"Assignments":nonzero(first)}, "scope":"whole-request"}),
            "wire retains the canonical assignment count",
        );
        assert_eq!(
            round_trip(CpSolveBudget::SearchCycleLimit(SearchCycleLimits::Total(
                nonzero(first)
            ))),
            json!({"kind":"SearchCycleLimit", "value":{"SearchCycles":{"Total":nonzero(first)}}, "scope":"per-subsolve"}),
            "wire retains the canonical total search cycles",
        );
        assert_eq!(
            round_trip(CpSolveBudget::SearchCycleLimit(SearchCycleLimits::Split {
                branching: nonzero(first),
                propagation: nonzero(second),
            })),
            json!({"kind":"SplitSearchCycleLimit", "value":{"SearchCycles":{"Split":{"branching":nonzero(first), "propagation":nonzero(second)}}}, "scope":"per-subsolve"}),
            "wire retains the canonical both split search counts",
        );
        assert_eq!(
            round_trip(CpSolveBudget::TimeLimit(Duration::new(first, nanos))),
            json!({"kind":"TimeLimit", "value":{"Time":{"secs":first, "nanos":nanos}}, "scope":"whole-request"}),
            "wire retains the canonical wall-time operands",
        );
    }
}

/// Checks that direct and buffered readers reject the same invalid budgets.
pub fn rejects_contradictions_and_malformed_operands() {
    const INVALID: &[&str] = &[
        r#"["Unbounded","Unbounded","whole-request"]"#,
        r#"{"kind":"AssignmentLimit","value":"Unbounded","scope":"whole-request"}"#,
        r#"{"kind":"Unbounded","value":"Unbounded","scope":"per-subsolve"}"#,
        r#"{"kind":0,"value":"Unbounded","scope":"whole-request"}"#,
        r#"{"kind":"Unbounded","kind":"Unbounded","value":"Unbounded","scope":"whole-request"}"#,
        r#"{"kind":"Unbounded","value":{"Unbounded":null},"scope":"whole-request"}"#,
        r#"{"kind":"Unbounded","value":"Unbounded","scope":0}"#,
        r#"{"kind":"Unbounded","value":"Unbounded","scope":"whole-request","extra":0}"#,
        r#"{"kind":"Unbounded","value":"Unbounded"}"#,
        r#"{"kind":"AssignmentLimit","value":{"Assignments":0},"scope":"whole-request"}"#,
        r#"{"kind":"AssignmentLimit","value":{"Assignments":7,"Assignments":7},"scope":"whole-request"}"#,
        r#"{"kind":"AssignmentLimit","value":{"Assignments":18446744073709551616},"scope":"whole-request"}"#,
        r#"{"kind":"SearchCycleLimit","value":{"SearchCycles":7},"scope":"per-subsolve"}"#,
        r#"{"kind":"SearchCycleLimit","value":{"SearchCycles":{"Split":{"branching":1,"propagation":2}}},"scope":"per-subsolve"}"#,
        r#"{"kind":"SplitSearchCycleLimit","value":{"SearchCycles":{"Split":[1,2]}},"scope":"per-subsolve"}"#,
        r#"{"kind":"SplitSearchCycleLimit","value":{"SearchCycles":{"Split":{"branching":1,"propagation":2,"extra":3}}},"scope":"per-subsolve"}"#,
        r#"{"kind":"TimeLimit","value":{"Time":[1,2]},"scope":"whole-request"}"#,
        r#"{"kind":"TimeLimit","value":{"Time":{"secs":7,"nanos":1000000000}},"scope":"whole-request"}"#,
        r#"{"kind":"TimeLimit","value":{"Time":{"secs":7,"nanos":0,"extra":1}},"scope":"whole-request"}"#,
    ];
    for wire in INVALID {
        assert!(
            serde_json::from_str::<CpSolveBudgetProjection>(wire).is_err(),
            "accepted invalid direct projection: {wire}"
        );
        let enclosed = format!(r#"{{"record":"Budget","budget":{wire}}}"#);
        assert!(
            serde_json::from_str::<Buffered>(&enclosed).is_err(),
            "accepted invalid buffered projection: {wire}"
        );
    }

    for (count, nanos) in [(7, 0), (8, 1)] {
        round_trip(CpSolveBudget::AssignmentLimit(nonzero(count)));
        round_trip(CpSolveBudget::TimeLimit(Duration::new(0, nanos)));
    }
}
