// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn consumes_into_exact_completed_relations() {
    let (requested, realized) = domains();
    let requested_edges = RelationEdges::try_new(
        vec![
            RelationEdge::new(
                requested.as_slice()[1].clone(),
                realized.as_slice()[0].clone(),
            ),
            RelationEdge::new(
                requested.as_slice()[0].clone(),
                realized.as_slice()[1].clone(),
            ),
        ],
        &requested,
        &realized,
    )
    .expect("fixture request relation is valid");
    let prefix = CandidateRelationsPrefix::try_new(requested, realized, requested_edges)
        .expect("fixture relation prefix is valid");
    assert_eq!(
        prefix.requested_to_realized().as_slice()[0].left().label,
        "request-second"
    );

    let changed_value = ChangedValue::try_new(
        OpaqueAtom {
            family: 5,
            label: "prefix-decision",
        },
        OpaqueValue {
            kind: 1,
            payload: [5, 6],
        },
        OpaqueValue {
            kind: 2,
            payload: [7, 8],
        },
    )
    .expect("fixture changed value is actual");
    let changed = OrderedValues::try_new(vec![changed_value.clone()])
        .expect("fixture changed domain is unique");
    let realized_domain = prefix.realized();
    let changed_edges = RelationEdges::try_new(
        vec![RelationEdge::new(
            changed_value.clone(),
            realized_domain.as_slice()[1].clone(),
        )],
        &changed,
        realized_domain,
    )
    .expect("fixture changed relation is valid");
    let relations = prefix
        .complete(changed, changed_edges)
        .expect("fixture prefix completes once");

    assert_eq!(relations.requested().as_slice()[0].label, "request-first");
    assert_eq!(relations.realized().as_slice()[1].label, "realized-second");
    assert_eq!(relations.changed().as_slice(), &[changed_value]);
    assert_eq!(relations.requested_to_realized().len(), 2);
    assert_eq!(relations.changed_to_realized().len(), 1);
    assert_eq!(
        relations.requested_to_realized().as_slice()[1]
            .right()
            .label,
        "realized-second"
    );
}

#[test]
fn failed_prefix_validation_retains_all_requested_inputs() {
    let (requested, realized) = domains();
    let alternate_requested = OrderedValues::try_new(vec![OpaqueAtom {
        family: 8,
        label: "alternate-request",
    }])
    .expect("fixture alternate domain is unique");
    let outside_edge = RelationEdges::try_new(
        vec![RelationEdge::new(
            alternate_requested.as_slice()[0].clone(),
            realized.as_slice()[0].clone(),
        )],
        &alternate_requested,
        &realized,
    )
    .expect("edge is valid for alternate domain");
    let prefix_error = CandidateRelationsPrefix::try_new(requested, realized, outside_edge)
        .expect_err("outside prefix edge must be rejected");
    assert!(
        std::error::Error::source(&prefix_error)
            .and_then(|source| source.downcast_ref::<RelationEdgesError<OpaqueAtom, OpaqueAtom>>())
            .is_some(),
        "the recoverable prefix error exposes its typed structural cause",
    );
    let CandidateRelationsPrefixError::RequestedRelation {
        requested: returned_requested,
        realized: returned_realized,
        requested_to_realized: returned_relation,
        cause,
    } = prefix_error;
    match cause {
        RelationEdgesError::LeftOutsideDomain {
            edge_position,
            endpoint,
        } => {
            assert_eq!(returned_requested.as_slice(), domains().0.as_slice());
            assert_eq!(returned_realized.as_slice(), domains().1.as_slice());
            assert_eq!(returned_relation.len(), 1);
            assert_eq!(returned_relation.as_slice()[0].left(), &endpoint);
            assert_eq!(edge_position, 0);
            assert_eq!(endpoint, alternate_requested.as_slice()[0]);
        }
        other @ (RelationEdgesError::RightOutsideDomain { .. }
        | RelationEdgesError::Duplicate { .. }) => {
            panic!("unexpected prefix relation cause: {other:?}")
        }
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the law asserts every moved prefix and completion operand in semantic order"
)]
fn failed_completion_retains_prefix_and_changed_inputs() {
    let (requested, realized) = domains();
    let requested_edges = RelationEdges::try_new(
        vec![
            RelationEdge::new(
                requested.as_slice()[1].clone(),
                realized.as_slice()[0].clone(),
            ),
            RelationEdge::new(
                requested.as_slice()[0].clone(),
                realized.as_slice()[1].clone(),
            ),
        ],
        &requested,
        &realized,
    )
    .expect("fixture request relation is valid");
    let prefix = CandidateRelationsPrefix::try_new(requested, realized, requested_edges)
        .expect("fixture relation prefix is valid");
    let changed_value = ChangedValue::try_new(
        OpaqueAtom {
            family: 11,
            label: "changed-decision",
        },
        OpaqueValue {
            kind: 0,
            payload: [1, 2],
        },
        OpaqueValue {
            kind: 1,
            payload: [3, 4],
        },
    )
    .expect("fixture changed value is actual");
    let changed = OrderedValues::try_new(vec![changed_value.clone()])
        .expect("fixture changed domain is unique");
    let alternate_changed_value = ChangedValue::try_new(
        OpaqueAtom {
            family: 13,
            label: "outside-changed-decision",
        },
        OpaqueValue {
            kind: 2,
            payload: [5, 6],
        },
        OpaqueValue {
            kind: 3,
            payload: [7, 8],
        },
    )
    .expect("fixture alternate changed value is actual");
    let alternate_changed =
        OrderedValues::try_new(vec![changed_value.clone(), alternate_changed_value.clone()])
            .expect("fixture alternate changed domain is unique");
    let realized_for_edge = prefix.realized();
    let submitted_changed_relation = RelationEdges::try_new(
        vec![
            RelationEdge::new(
                changed_value.clone(),
                realized_for_edge.as_slice()[0].clone(),
            ),
            RelationEdge::new(
                alternate_changed_value,
                realized_for_edge.as_slice()[1].clone(),
            ),
        ],
        &alternate_changed,
        realized_for_edge,
    )
    .expect("edge is valid for alternate changed domain");
    let completion_error = prefix
        .complete(changed.clone(), submitted_changed_relation)
        .expect_err("outside changed edge must be rejected");
    assert!(
        std::error::Error::source(completion_error.as_ref())
            .and_then(|source| {
                source.downcast_ref::<RelationEdgesError<ChangedValue<OpaqueAtom, OpaqueValue>, OpaqueAtom>>()
            })
            .is_some(),
        "the recoverable completion error exposes its typed structural cause",
    );
    let CandidateRelationsCompletionError::ChangedRelation {
        prefix: returned_prefix,
        changed: returned_changed,
        changed_to_realized: returned_changed_relation,
        cause,
    } = *completion_error;
    match cause {
        RelationEdgesError::LeftOutsideDomain {
            edge_position,
            endpoint,
        } => {
            assert_eq!(
                returned_prefix.requested().as_slice()[0].label,
                "request-first"
            );
            assert_eq!(
                returned_prefix.realized().as_slice()[0].label,
                "realized-first"
            );
            assert_eq!(returned_prefix.requested_to_realized().len(), 2);
            assert_eq!(
                returned_prefix.requested_to_realized().as_slice()[0]
                    .left()
                    .label,
                "request-second"
            );
            assert_eq!(returned_changed, changed);
            assert_eq!(returned_changed_relation.len(), 2);
            assert_eq!(
                returned_changed_relation.as_slice()[0].left(),
                &changed_value
            );
            assert_eq!(returned_changed_relation.as_slice()[1].left(), &endpoint);
            assert_eq!(edge_position, 1);
            assert_eq!(endpoint.decision().label, "outside-changed-decision");
        }
        other @ (RelationEdgesError::RightOutsideDomain { .. }
        | RelationEdgesError::Duplicate { .. }) => {
            panic!("unexpected changed relation cause: {other:?}")
        }
    }
}
