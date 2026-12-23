// Copyright 2025 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn search_cycle_limit_is_non_zero_and_serde_stable() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct RootConfig {
        repair: RepairConfig,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct RepairConfig {
        budget: CpSolveBudget,
    }

    assert!(NonZeroU64::new(0).is_none(), "zero must be typed-invalid");
    let limit = NonZeroU64::new(17).expect("seventeen is non-zero");
    let budget = CpSolveBudget::search_cycle_limit(limit);
    assert_eq!(budget.search_cycle_count(), Some(limit));
    assert_eq!(budget.label(), "search-cycle-limit:17");
    assert_eq!(budget.scope(), SolveBudgetScope::PerSubsolve);
    assert_eq!(
        budget.value(),
        CpSolveBudgetValue::SearchCycles(SearchCycleLimits::Total(limit))
    );
    let root = RootConfig {
        repair: RepairConfig { budget },
    };
    let root_json = serde_json::to_string(&root).expect("root config should serialize");
    assert_eq!(
        serde_json::from_str::<RootConfig>(&root_json).expect("root config should deserialize"),
        root
    );
    let json = serde_json::to_string(&budget).expect("budget should serialize");
    assert_eq!(
        serde_json::from_str::<CpSolveBudget>(&json).expect("budget should deserialize"),
        budget
    );
}

/// A split budget has no single total, and asking for one must not get an
/// invented answer: a caller that reads a number here would be reading a
/// limit no counter is measured against.
#[test]
fn a_split_budget_reports_no_single_total() {
    let branching = NonZeroU64::new(11).expect("eleven is non-zero");
    let propagation = NonZeroU64::new(97).expect("ninety-seven is non-zero");
    let budget = CpSolveBudget::split_search_cycle_limit(branching, propagation);
    assert_eq!(budget.search_cycle_count(), None);
    assert_eq!(
        budget.search_cycle_limits(),
        Some(SearchCycleLimits::Split {
            branching,
            propagation
        })
    );
    assert_eq!(
        budget.label(),
        "search-cycle-limit:branching=11:propagation=97"
    );
    // The split is its own capability family: a backend whose termination
    // hook is one counter can support the total and not the split, and a
    // single family would let preflight accept a request the solve refuses.
    assert_eq!(budget.kind(), crate::BudgetKind::SplitSearchCycleLimit);
    let json = serde_json::to_string(&budget).expect("split budget should serialize");
    assert_eq!(
        serde_json::from_str::<CpSolveBudget>(&json).expect("split budget should deserialize"),
        budget
    );
}

/// Records written before the split say `{"SearchCycleLimit": 20000}`.
/// They decode only through the explicitly versioned migration reader.
#[test]
fn the_pre_split_scalar_encoding_requires_the_legacy_reader() {
    let limit = NonZeroU64::new(20_000).expect("twenty thousand is non-zero");
    let expected = CpSolveBudget::search_cycle_limit(limit);
    let legacy = r#"{"SearchCycleLimit":20000}"#;
    assert_eq!(
        serde_json::from_str::<CpSolveBudgetLegacyV1>(legacy)
            .expect("the explicitly requested legacy form decodes")
            .into_current(),
        expected
    );
    serde_json::from_str::<CpSolveBudget>(legacy)
        .expect_err("ordinary current budget decoding must reject the legacy form");
    // And is never written back out in that form.
    assert_eq!(
        serde_json::to_string(&expected).expect("budget serializes"),
        r#"{"SearchCycleLimit":{"Total":20000}}"#
    );
}

/// The single-number constructor still means one bound over both kinds.
/// A caller that supplies 20,000 must not silently receive 20,000 of each.
#[test]
fn the_single_number_constructor_still_bounds_the_total() {
    let limit = NonZeroU64::new(20_000).expect("twenty thousand is non-zero");
    assert_eq!(
        CpSolveBudget::search_cycle_limit(limit).search_cycle_limits(),
        Some(SearchCycleLimits::Total(limit))
    );
}
