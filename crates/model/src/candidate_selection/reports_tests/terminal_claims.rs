// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use crate::{
    CandidateSelectionBackend as _, CandidateSelectionPoolPolicy, CandidateSelectionPoolReport,
    CandidateSelectionReport, CandidateSelectionSearchTermination, CandidateSelectionSolveRequest,
    CandidateSelectionStatus, CandidateSelectionTerminationDisposition, CpSolveBudget,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
};

use super::{completed_problem, completed_single_report, evidence_index, pool_request};

fn pool_wire(budget: CpSolveBudget) -> serde_json::Value {
    let problem = completed_problem();
    let report = SmallCandidateSelectionBackend
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(&problem).expect("valid fixture model"))
                .budget(budget)
                .pool(pool_request(
                    2,
                    CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                ))
                .build(),
        )
        .into_pool_report();
    serde_json::to_value(report).expect("pool serializes")
}

fn replace_stop(wire: &mut serde_json::Value, stop: CandidateSelectionSearchTermination) {
    let index = evidence_index(wire, "CandidateSelectionSearchTermination");
    let disposition = CandidateSelectionTerminationDisposition::Terminated(stop);
    wire["evidence"][index]["CandidateSelectionSearchTermination"]["disposition"] =
        serde_json::to_value(disposition).expect("stop serializes");
}

#[test]
fn optimal_wire_cannot_claim_a_budget_stop() {
    let mut wire = pool_wire(CpSolveBudget::Unbounded);
    replace_stop(
        &mut wire,
        CandidateSelectionSearchTermination::AssignmentBudgetExhausted {
            limit: std::num::NonZeroU64::MIN,
        },
    );
    let error = serde_json::from_value::<CandidateSelectionPoolReport>(wire)
        .expect_err("a budget stop cannot justify optimality");
    assert!(
        error
            .to_string()
            .contains("status Optimal is incompatible with stop")
    );
}

#[test]
fn a_budget_stop_must_match_the_requested_limit() {
    let mut wire = pool_wire(CpSolveBudget::assignment_limit(1));
    let baseline: CandidateSelectionPoolReport =
        serde_json::from_value(wire.clone()).expect("valid assignment budget stop");
    assert_eq!(baseline.status(), CandidateSelectionStatus::Feasible);
    replace_stop(
        &mut wire,
        CandidateSelectionSearchTermination::AssignmentBudgetExhausted {
            limit: std::num::NonZeroU64::new(2).expect("nonzero limit"),
        },
    );
    let error = serde_json::from_value::<CandidateSelectionPoolReport>(wire)
        .expect_err("budget stops must carry the original limit");
    assert!(
        error
            .to_string()
            .contains("is incompatible with budget AssignmentLimit(1)")
    );
}

#[test]
fn a_full_pool_goal_needs_the_omission_witness_but_a_single_view_does_not_carry_it() {
    let mut full = pool_wire(CpSolveBudget::Unbounded);
    replace_stop(
        &mut full,
        CandidateSelectionSearchTermination::GoalSatisfied,
    );
    let proved = serde_json::from_value::<CandidateSelectionPoolReport>(full.clone())
        .expect("observing more than capacity justifies omission");
    assert_eq!(proved.observed_count(), 4);
    full["pool_status"] = serde_json::json!("exhausted");
    full["observed_solutions"] = serde_json::json!(2_u64);
    let error = serde_json::from_value::<CandidateSelectionPoolReport>(full)
        .expect_err("the asserted goal lacks a distinct omitted solution");
    assert!(error.to_string().contains("no omission witness"));

    let mut single = serde_json::to_value(completed_single_report(pool_request(
        2,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    )))
    .expect("single view serializes");
    replace_stop(
        &mut single,
        CandidateSelectionSearchTermination::GoalSatisfied,
    );
    let accepted = serde_json::from_value::<CandidateSelectionReport>(single)
        .expect("single view does not encode full-pool cardinality");
    assert_eq!(accepted.status(), CandidateSelectionStatus::Optimal);
}

#[test]
fn distinct_retained_ranks_cannot_obscure_a_duplicate_assignment() {
    let mut wire = pool_wire(CpSolveBudget::Unbounded);
    wire["solutions"][1]["assignment"] = wire["solutions"][0]["assignment"].clone();
    let error = serde_json::from_value::<CandidateSelectionPoolReport>(wire)
        .expect_err("a duplicated assignment is not a distinct solution");
    assert!(
        error
            .to_string()
            .contains("assignment at rank 1 repeats rank 0")
    );
}

#[test]
fn feasible_wire_must_retain_an_assignment() {
    let mut wire = pool_wire(CpSolveBudget::assignment_limit(1));
    wire["solutions"] = serde_json::json!([]);
    wire["returned_count"] = serde_json::json!(0_u64);
    let error = serde_json::from_value::<CandidateSelectionPoolReport>(wire)
        .expect_err("a feasible result must make a witness available");
    assert!(
        error
            .to_string()
            .contains("feasible result retained no assignment")
    );
}

#[test]
fn omission_claim_cannot_exceed_the_visits() {
    let mut wire = pool_wire(CpSolveBudget::Unbounded);
    replace_stop(
        &mut wire,
        CandidateSelectionSearchTermination::GoalSatisfied,
    );
    wire["observed_solutions"] = serde_json::json!(5_u64);
    let error = serde_json::from_value::<CandidateSelectionPoolReport>(wire)
        .expect_err("five distinct assignments require at least five visits");
    assert!(
        error
            .to_string()
            .contains("observed 5 assignments after visiting 4")
    );
}

#[test]
fn explicit_visit_counts_must_agree_with_completed_work() {
    let mut wire = pool_wire(CpSolveBudget::Unbounded);
    replace_stop(
        &mut wire,
        CandidateSelectionSearchTermination::GoalSatisfied,
    );
    let index = evidence_index(&wire, "AssignmentsVisited");
    wire["evidence"][index]["AssignmentsVisited"]["count"] = serde_json::json!(5_u64);
    wire["assignments_visited"] = serde_json::json!(5_u64);
    wire["observed_solutions"] = serde_json::json!(5_u64);
    let error = serde_json::from_value::<CandidateSelectionPoolReport>(wire)
        .expect_err("two inflated visit projections cannot override the source work");
    assert!(
        error
            .to_string()
            .contains("work counted 4 assignments but report declared Some(5)")
    );
}

#[test]
fn a_consistent_assignment_limit_cannot_claim_exhaustion_before_it_was_reached() {
    let mut wire = pool_wire(CpSolveBudget::assignment_limit(1));
    let index = evidence_index(&wire, "SolveBudget");
    wire["evidence"][index]["SolveBudget"]["budget"] =
        serde_json::to_value(CpSolveBudget::assignment_limit(2)).expect("budget serializes");
    replace_stop(
        &mut wire,
        CandidateSelectionSearchTermination::AssignmentBudgetExhausted {
            limit: std::num::NonZeroU64::new(2).expect("nonzero limit"),
        },
    );
    let error = serde_json::from_value::<CandidateSelectionPoolReport>(wire)
        .expect_err("a budget matching the stop must still agree with recorded work");
    assert!(
        error
            .to_string()
            .contains("assignment limit 2 stopped after 1 visits")
    );
}
