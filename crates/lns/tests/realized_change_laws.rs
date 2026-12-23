// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent laws for the requested/realized/changed relation boundary.
//!
//! The fixtures intentionally use opaque composite domain objects.  Their
//! fields are not solver ordinals, so these tests exercise exact endpoint
//! equality and semantic order rather than an accidental integer mapping.

#![allow(
    clippy::expect_used,
    reason = "law fixtures fail loudly when their own construction is malformed"
)]
use constraint_solver_lns::{
    CandidateRelations, CandidateRelationsCompletionError, CandidateRelationsError,
    CandidateRelationsPrefix, CandidateRelationsPrefixError, ChangedValue, ChangedValueError,
    OrderedValues, OrderedValuesError, RelationEdge, RelationEdges, RelationEdgesError,
};
use proptest::prelude::*;

#[path = "realized_change_laws/prefix.rs"]
mod prefix;

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpaqueAtom {
    family: u8,
    label: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpaqueValue {
    kind: u8,
    payload: [u8; 2],
}

fn domains() -> (OrderedValues<OpaqueAtom>, OrderedValues<OpaqueAtom>) {
    let requested = OrderedValues::try_new(vec![
        OpaqueAtom {
            family: 7,
            label: "request-first",
        },
        OpaqueAtom {
            family: 3,
            label: "request-second",
        },
    ])
    .expect("fixture request domain is unique");
    let realized = OrderedValues::try_new(vec![
        OpaqueAtom {
            family: 9,
            label: "realized-first",
        },
        OpaqueAtom {
            family: 4,
            label: "realized-second",
        },
    ])
    .expect("fixture realized domain is unique");
    (requested, realized)
}

#[test]
fn domains_and_edges_retain_semantic_order() {
    let (requested, realized) = domains();
    assert_eq!(requested.as_slice()[0].label, "request-first");
    assert_eq!(realized.as_slice()[1].label, "realized-second");
    assert!(!requested.is_empty());
    assert_eq!(requested.get(1), Some(&requested.as_slice()[1]));
    assert_eq!((&requested).into_iter().count(), requested.len());

    let edges = RelationEdges::try_new(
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
    .expect("fixture edges are valid");
    assert_eq!(edges.as_slice()[0].left(), &requested.as_slice()[1]);
    assert_eq!(edges.as_slice()[1].right(), &realized.as_slice()[1]);
    assert!(!edges.is_empty());
    assert_eq!((&edges).into_iter().count(), edges.len());
    let (left, right) = RelationEdge::new(7_u8, 9_u8).into_parts();
    assert_eq!((left, right), (7, 9));
}

#[test]
fn duplicate_domains_and_edges_are_rejected_with_operands() {
    let duplicate = OpaqueAtom {
        family: 2,
        label: "duplicate",
    };
    let first_duplicate = duplicate.clone();
    let second_duplicate = duplicate.clone();
    assert_eq!(
        OrderedValues::try_new(vec![first_duplicate, second_duplicate]),
        Err(OrderedValuesError::Duplicate {
            value: duplicate,
            first_position: 0,
            duplicate_position: 1,
        })
    );

    let (requested, realized) = domains();
    let edge = RelationEdge::new(
        requested.as_slice()[0].clone(),
        realized.as_slice()[0].clone(),
    );
    let first_edge = RelationEdge::new(
        requested.as_slice()[0].clone(),
        realized.as_slice()[0].clone(),
    );
    assert_eq!(
        RelationEdges::try_new(vec![edge, first_edge], &requested, &realized,),
        Err(RelationEdgesError::Duplicate {
            left: requested.as_slice()[0].clone(),
            right: realized.as_slice()[0].clone(),
            first_position: 0,
            duplicate_position: 1,
        })
    );
}

#[test]
fn outside_endpoints_are_rejected_with_the_exact_operand() {
    let (requested, realized) = domains();
    let outside = OpaqueAtom {
        family: 99,
        label: "outside",
    };
    assert_eq!(
        RelationEdges::try_new(
            vec![RelationEdge::new(
                outside.clone(),
                realized.as_slice()[0].clone()
            )],
            &requested,
            &realized,
        ),
        Err(RelationEdgesError::LeftOutsideDomain {
            edge_position: 0,
            endpoint: outside,
        })
    );
}

#[test]
fn aggregate_revalidates_edges_against_its_own_domains() {
    let (requested, realized) = domains();
    let alternate_requested = OrderedValues::try_new(vec![OpaqueAtom {
        family: 8,
        label: "other-request",
    }])
    .expect("fixture alternate domain is unique");
    let requested_edges = RelationEdges::try_new(
        vec![RelationEdge::new(
            alternate_requested.as_slice()[0].clone(),
            realized.as_slice()[0].clone(),
        )],
        &alternate_requested,
        &realized,
    )
    .expect("edge is valid for the alternate domain");
    let changed = OrderedValues::try_new(vec![
        ChangedValue::try_new(
            OpaqueAtom {
                family: 1,
                label: "decision",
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
        .expect("fixture changed value is actual"),
    ])
    .expect("fixture changed domain is unique");
    let changed_edges = RelationEdges::try_new(Vec::new(), &changed, &realized)
        .expect("empty changed relation is valid");

    let error =
        CandidateRelations::try_new(requested, realized, changed, requested_edges, changed_edges)
            .expect_err("the requested relation uses an outside endpoint");
    assert!(
        std::error::Error::source(&error)
            .and_then(|source| source.downcast_ref::<RelationEdgesError<OpaqueAtom, OpaqueAtom>>())
            .is_some(),
        "the aggregate error exposes its typed structural cause",
    );
    assert!(matches!(
        error,
        CandidateRelationsError::RequestedRelation(RelationEdgesError::LeftOutsideDomain { .. })
    ));
}

#[test]
fn aggregate_retains_each_domain_once_and_exposes_both_relations() {
    let (requested, realized) = domains();
    let changed_value = ChangedValue::try_new(
        OpaqueAtom {
            family: 5,
            label: "decision",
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
    let requested_edges = RelationEdges::try_new(
        vec![RelationEdge::new(
            requested.as_slice()[0].clone(),
            realized.as_slice()[0].clone(),
        )],
        &requested,
        &realized,
    )
    .expect("fixture request relation is valid");
    let changed_edges = RelationEdges::try_new(
        vec![RelationEdge::new(
            changed_value.clone(),
            realized.as_slice()[1].clone(),
        )],
        &changed,
        &realized,
    )
    .expect("fixture changed relation is valid");
    let relations =
        CandidateRelations::try_new(requested, realized, changed, requested_edges, changed_edges)
            .expect("fixture aggregate is valid");

    assert_eq!(relations.requested().len(), 2);
    assert_eq!(relations.realized().len(), 2);
    assert_eq!(relations.changed().as_slice()[0], changed_value);
    assert_eq!(
        relations.changed().as_slice()[0].decision().label,
        "decision"
    );
    assert_eq!(relations.changed().as_slice()[0].before().kind, 1);
    assert_eq!(relations.changed().as_slice()[0].before().payload, [5, 6]);
    assert_eq!(relations.changed().as_slice()[0].after().payload, [7, 8]);
    assert_eq!(relations.requested_to_realized().len(), 1);
    assert_eq!(relations.changed_to_realized().len(), 1);
}

#[test]
fn unchanged_value_mutant_is_rejected_with_exact_operands() {
    let decision = OpaqueAtom {
        family: 6,
        label: "unchanged-decision",
    };
    let value = OpaqueValue {
        kind: 3,
        payload: [8, 9],
    };
    assert_eq!(
        ChangedValue::try_new(decision.clone(), value.clone(), value.clone()),
        Err(ChangedValueError::Unchanged {
            decision,
            before: value.clone(),
            after: value,
        })
    );
}

proptest! {
    #[test]
    fn generated_unique_domains_retain_order(raw_requested in prop::collection::vec(0_u8..=31, 1..=8)) {
        let mut requested = Vec::new();
        for value in raw_requested {
            if !requested.contains(&value) {
                requested.push(value);
            }
        }
        let atoms = requested
            .iter()
            .map(|family| OpaqueAtom { family: *family, label: "generated" })
            .collect::<Vec<_>>();
        let domain = OrderedValues::try_new(atoms.clone())
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        prop_assert_eq!(domain.as_slice(), atoms.as_slice());
    }

    #[test]
    fn generated_outside_edges_never_validate(
        raw_requested in prop::collection::vec(0_u8..=31, 1..=8),
        raw_realized in prop::collection::vec(0_u8..=31, 1..=8),
    ) {
        let requested_families = raw_requested
            .into_iter()
            .fold(Vec::new(), |mut unique, family| {
                if !unique.contains(&family) {
                    unique.push(family);
                }
                unique
            });
        let realized_families = raw_realized
            .into_iter()
            .fold(Vec::new(), |mut unique, family| {
                if !unique.contains(&family) {
                    unique.push(family);
                }
                unique
            });
        let requested = OrderedValues::try_new(
            requested_families
                .iter()
                .map(|family| OpaqueAtom { family: *family, label: "requested" })
                .collect(),
        )
        .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let realized = OrderedValues::try_new(
            realized_families
                .iter()
                .map(|family| OpaqueAtom { family: *family, label: "realized" })
                .collect(),
        )
        .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let outside = OpaqueAtom { family: 255, label: "outside" };
        prop_assume!(!requested.as_slice().contains(&outside));
        if let Some(realized_endpoint) = realized.as_slice().first() {
            let error = RelationEdges::try_new(
                vec![RelationEdge::new(outside, realized_endpoint.clone())],
                &requested,
                &realized,
            );
            prop_assert!(
                matches!(error, Err(RelationEdgesError::LeftOutsideDomain { .. })),
                "outside endpoint must be rejected"
            );
        }
    }
}
