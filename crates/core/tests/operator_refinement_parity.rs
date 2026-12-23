// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Native canonical production-path proposal-refinement parity contract.

#[path = "support/operator_refinement_parity.rs"]
mod fixture;
#[expect(dead_code, reason = "shared support exposes broader LNS fixtures")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

#[test]
fn native_operator_refinement_bytes_match_the_cross_platform_golden() {
    insta::assert_snapshot!(
        "operator_refinement",
        snapshot_parity_support::pretty_json(&fixture::canonical_bytes())
    );
    assert_ne!(fixture::canonical_bytes(), Vec::<u8>::new());
    assert!(fixture::production_paths_are_present());
}

#[test]
fn passive_model_deserializes_a_produced_refinement_archive_origin() {
    let stream = fixture::ordinary_stream();
    let origin = stream
        .archive_actions()
        .find_map(|event| {
            event.action.entry_originating_proposal.as_ref().filter(|origin| {
                !origin.domain_evidence.is_empty()
                    && origin.producing_operator_visit.as_ref().is_some_and(|visit| {
                        matches!(
                            visit.parent,
                            constraint_solver_model::OperatorVisitParentId::ProposalRefinement { .. }
                        )
                    })
            })
        })
        .expect("an archived proposal carries a refinement parent and domain evidence");
    let wire = serde_json::to_vec(origin).expect("the producer's origin serializes");
    let decoded: constraint_solver_model::LnsProposalOriginToken =
        serde_json::from_slice(&wire).expect("the passive model reads the producer's bytes");
    assert_eq!(
        &decoded, origin,
        "the model and core paths name the same complete typed origin"
    );
}

#[test]
fn native_decodes_portable_origin_indices_and_applies_the_runtime_limit() {
    fixture::assert_portable_origins();
}
