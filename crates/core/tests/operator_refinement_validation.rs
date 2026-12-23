// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Mutation contracts for proposal-refinement lineage and child-specific evidence.

#![expect(
    clippy::expect_used,
    clippy::wildcard_enum_match_arm,
    reason = "mutation fixtures require known rich canonical records"
)]

use constraint_solver_core::{
    LnsDecisionEvent, LnsDecisionStream, OperatorVisitParent, ProposalRefinementLineageEvent,
};

#[expect(dead_code, reason = "mutation tests use only the ordinary producer")]
#[path = "support/operator_refinement_parity.rs"]
mod fixture;
#[expect(dead_code, reason = "shared support exposes broader LNS fixtures")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;

#[test]
fn lineage_rejects_stale_missing_duplicate_and_reordered_nodes() {
    let mut stale = fixture::ordinary_stream();
    lineage_mut(&mut stale).schema_version -= 1;
    assert_invalid(stale, "stale lineage schema");

    let mut missing = fixture::ordinary_stream();
    lineage_mut(&mut missing).nodes.remove(0);
    assert_invalid(missing, "missing node");

    let mut duplicate = fixture::ordinary_stream();
    let node = lineage_mut(&mut duplicate).nodes[0].clone();
    lineage_mut(&mut duplicate).nodes.insert(1, node);
    assert_invalid(duplicate, "duplicate node");

    let mut reordered = fixture::ordinary_stream();
    lineage_mut(&mut reordered).nodes.swap(0, 1);
    assert_invalid(reordered, "reordered nodes");
}

#[test]
fn lineage_rejects_alias_schema_shape_and_target_mutations() {
    let mut stale = fixture::ordinary_stream();
    lineage_mut(&mut stale).aliases[0].schema_version -= 1;
    assert_invalid(stale, "stale alias schema");

    let mut missing = fixture::ordinary_stream();
    lineage_mut(&mut missing).aliases.clear();
    assert_invalid(missing, "missing alias");

    let mut duplicate = fixture::ordinary_stream();
    let alias = lineage_mut(&mut duplicate).aliases[0].clone();
    lineage_mut(&mut duplicate).aliases.push(alias);
    assert_invalid(duplicate, "duplicate alias");

    let mut self_alias = fixture::ordinary_stream();
    let retained = lineage_mut(&mut self_alias).aliases[0]
        .retained_path
        .clone();
    lineage_mut(&mut self_alias).aliases[0].discarded_path = retained;
    assert_invalid(self_alias, "self alias");

    let mut wrong_fingerprint = fixture::ordinary_stream();
    lineage_mut(&mut wrong_fingerprint).aliases[0].assignment_fingerprint =
        "assignment:wrong".into();
    assert_invalid(wrong_fingerprint, "wrong alias fingerprint");

    let mut nonretained_target = fixture::ordinary_stream();
    let discarded = lineage_mut(&mut nonretained_target).aliases[0]
        .discarded_path
        .clone();
    lineage_mut(&mut nonretained_target).aliases[0].retained_path = discarded;
    assert_invalid(nonretained_target, "nonretained alias target");

    let mut target_is_generic_discard = fixture::ordinary_stream();
    let target = lineage_mut(&mut target_is_generic_discard).aliases[0]
        .retained_path
        .clone();
    let lineage = lineage_mut(&mut target_is_generic_discard);
    lineage.discarded_paths.push(target);
    lineage.discarded_paths.sort();
    assert_invalid(
        target_is_generic_discard,
        "alias target is also a generic discard",
    );
}

#[test]
fn lineage_rejects_out_of_bounds_paths_and_swapped_child_evidence() {
    let mut out_of_bounds = fixture::ordinary_stream();
    lineage_mut(&mut out_of_bounds).nodes[0].path.steps[0].child_ordinal = u64::MAX;
    assert_invalid(out_of_bounds, "out-of-bounds child ordinal");

    let mut missing_path = fixture::ordinary_stream();
    lineage_mut(&mut missing_path).retained[0]
        .path
        .steps
        .clear();
    assert_invalid(missing_path, "missing retained path");

    let mut swapped = fixture::ordinary_stream();
    let lineage = lineage_mut(&mut swapped);
    let first = lineage.nodes[0].domain_evidence.clone();
    lineage.nodes[0].domain_evidence = lineage.nodes[1].domain_evidence.clone();
    lineage.nodes[1].domain_evidence = first;
    assert_invalid(swapped, "swapped child evidence");
}

#[test]
fn operator_visit_work_structural_mutations_are_rejected() {
    let mutations: [fn(&mut constraint_solver_core::OperatorWorkEvidence); 5] = [
        |work| work.rng.stream_id = "rng:wrong".into(),
        |work| work.draft_attempts.requested = 0,
        |work| work.draft_attempts.reserved += 1,
        |work| work.draft_attempts.returned += 1,
        |work| work.draft_attempts.reset_identity.push_str(":wrong"),
    ];
    for (index, mutate) in mutations.into_iter().enumerate() {
        let mut stream = fixture::ordinary_stream();
        let work = stream
            .events
            .iter_mut()
            .find_map(|event| match event {
                LnsDecisionEvent::OperatorVisit(visit) => visit.refinement_work.as_mut(),
                _ => None,
            })
            .expect("refinement work");
        mutate(work);
        assert!(stream.validate().is_err(), "mutation {index} must fail");
    }
}

#[test]
fn refined_proposal_rejects_a_forged_root_neighborhood_action() {
    let mut stream = fixture::ordinary_stream();
    let root_action = stream
        .events
        .iter()
        .find_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(visit) => match &visit.parent {
                OperatorVisitParent::Neighborhood { action, .. } => Some(action.as_ref().clone()),
                OperatorVisitParent::PreLns { .. }
                | OperatorVisitParent::ProposalRefinement { .. } => None,
            },
            _ => None,
        })
        .expect("root neighborhood action");
    let refined_proposal = stream
        .events
        .iter_mut()
        .find_map(|event| match event {
            LnsDecisionEvent::ProposalDecision(proposal)
                if proposal
                    .identity
                    .producing_operator_visit
                    .as_ref()
                    .is_some_and(|visit| {
                        matches!(
                            visit.parent,
                            constraint_solver_core::OperatorVisitParentId::ProposalRefinement { .. }
                        )
                    }) =>
            {
                Some(proposal.as_mut())
            }
            _ => None,
        })
        .expect("refined proposal");
    refined_proposal.operator_action = Some(root_action);
    assert_eq!(
        stream.validate(),
        Err(constraint_solver_core::LnsDecisionStreamError::MismatchedProducingOperatorVisit),
        "a locally consistent root action must still fail the exact refinement-producer join"
    );
}

#[test]
fn operator_visit_rng_draw_count_is_canonical_audit_data() {
    let stream = fixture::ordinary_stream();
    let original = serde_json::to_vec(&stream).expect("stream serializes");
    let mut mutated = stream;
    let work = mutated
        .events
        .iter_mut()
        .find_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(visit) => visit.refinement_work.as_mut(),
            _ => None,
        })
        .expect("refinement work");
    work.rng_draws += 1;
    mutated.validate().expect("draw count remains audit data");
    assert_ne!(
        serde_json::to_vec(&mutated).expect("mutated stream serializes"),
        original
    );
}

#[test]
fn visit_evidence_rejects_leading_trailing_duplicate_and_reordered_refs() {
    let mut leading = fixture::ordinary_stream();
    let leading_reference = refinement_visit_mut(&mut leading).domain_evidence[0].clone();
    refinement_visit_mut(&mut leading)
        .domain_evidence
        .insert(0, leading_reference);
    assert_invalid(leading, "leading valid reference");

    let mut trailing = fixture::ordinary_stream();
    let trailing_reference = refinement_visit_mut(&mut trailing).domain_evidence[0].clone();
    refinement_visit_mut(&mut trailing)
        .domain_evidence
        .push(trailing_reference);
    assert_invalid(trailing, "trailing valid reference");

    let mut duplicate = fixture::ordinary_stream();
    let duplicate_reference = refinement_visit_mut(&mut duplicate).domain_evidence[1].clone();
    refinement_visit_mut(&mut duplicate)
        .domain_evidence
        .insert(1, duplicate_reference);
    assert_invalid(duplicate, "duplicate valid child reference");

    let mut reordered = fixture::ordinary_stream();
    refinement_visit_mut(&mut reordered)
        .domain_evidence
        .swap(0, 1);
    assert_invalid(reordered, "reordered child references");
}

fn lineage_mut(stream: &mut LnsDecisionStream) -> &mut ProposalRefinementLineageEvent {
    stream
        .events
        .iter_mut()
        .find_map(|event| match event {
            LnsDecisionEvent::ProposalRefinementLineage(lineage) => Some(lineage.as_mut()),
            _ => None,
        })
        .expect("rich lineage")
}

fn refinement_visit_mut(
    stream: &mut LnsDecisionStream,
) -> &mut constraint_solver_core::OperatorVisitEvent {
    stream
        .events
        .iter_mut()
        .find_map(|event| match event {
            LnsDecisionEvent::OperatorVisit(visit) if visit.refinement_work.is_some() => {
                Some(visit.as_mut())
            }
            _ => None,
        })
        .expect("refinement visit")
}

fn assert_invalid(stream: LnsDecisionStream, case: &str) {
    assert!(stream.validate().is_err(), "{case} must be rejected");
}
