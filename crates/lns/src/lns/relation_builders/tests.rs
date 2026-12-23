// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::error::Error as _;
use std::num::NonZeroUsize;

use proptest::prelude::*;

use crate::{
    ChangedValue, CspProblem, DeclaredAction, DestroySize, OrderedValues, RelationEdge,
    RelationEdgesError, VariableId,
};

use super::{bind_complete_realization, build_complete_realization_with, relate_changes};

type FixtureProblem = CspProblem<u8>;

fn unique(raw: Vec<u8>) -> Vec<u8> {
    raw.into_iter().fold(Vec::new(), |mut values, value| {
        if !values.contains(&value) {
            values.push(value);
        }
        values
    })
}

fn requested(values: &[u8]) -> OrderedValues<DeclaredAction> {
    OrderedValues::try_new(
        values
            .iter()
            .map(|value| DeclaredAction {
                destroy: DestroySize::new(
                    NonZeroUsize::new(usize::from(*value) + 1).expect("offset is non-zero"),
                ),
            })
            .collect(),
    )
    .expect("deduplicated request sizes remain unique")
}

fn realized(values: &[u8]) -> OrderedValues<VariableId> {
    OrderedValues::try_new(
        values
            .iter()
            .map(|value| VariableId(u32::from(*value)))
            .collect(),
    )
    .expect("deduplicated variable identifiers remain unique")
}

proptest! {
    #[test]
    fn complete_realization_preserves_requested_major_order_and_coverage(
        raw_requested in prop::collection::vec(any::<u8>(), 0..8),
        raw_realized in prop::collection::vec(any::<u8>(), 0..8),
    ) {
        let request_values = unique(raw_requested);
        let realized_values = unique(raw_realized);
        let requested = requested(&request_values);
        let facts = bind_complete_realization::<FixtureProblem>(
            &requested,
            realized(&realized_values),
        ).expect("complete edges use exact domain members");
        let actual: Vec<_> = facts.requested_to_realized
            .iter()
            .map(|edge| (edge.left().destroy.get(), edge.right().0))
            .collect();
        let expected: Vec<_> = request_values
            .iter()
            .flat_map(|request| {
                realized_values
                    .iter()
                    .map(move |realized| (usize::from(*request) + 1, u32::from(*realized)))
            })
            .collect();
        prop_assert_eq!(actual.as_slice(), expected.as_slice());
        let expected_realized = realized(&realized_values);
        prop_assert_eq!(facts.realized.as_slice(), expected_realized.as_slice());
    }

    #[test]
    fn changed_mapping_preserves_order_and_covers_every_change(
        raw_decisions in prop::collection::vec(0_u8..64, 0..12),
    ) {
        let decisions = unique(raw_decisions);
        let changed = OrderedValues::try_new(
            decisions
                .iter()
                .map(|decision| {
                    ChangedValue::try_new(u32::from(*decision), 0_u8, decision.saturating_add(1))
                        .expect("generated values differ")
                })
                .collect(),
        ).expect("decisions are unique");
        let realized = OrderedValues::try_new(
            decisions.iter().map(|decision| VariableId(u32::from(*decision))).collect(),
        ).expect("realized decisions are unique");
        let (retained, edges) = relate_changes(changed, &realized, |change| {
            VariableId(*change.decision())
        }).expect("every mapped decision is realized");
        let actual: Vec<_> = edges
            .iter()
            .map(|edge| (*edge.left().decision(), edge.right().0))
            .collect();
        let expected: Vec<_> = decisions
            .iter()
            .map(|decision| (u32::from(*decision), u32::from(*decision)))
            .collect();
        prop_assert_eq!(actual.as_slice(), expected.as_slice());
        prop_assert_eq!(retained.len(), decisions.len());
    }
}

#[test]
fn empty_domains_produce_empty_exact_relations() {
    let empty_requested = requested(&[]);
    let empty_request_facts =
        bind_complete_realization::<FixtureProblem>(&empty_requested, realized(&[3]))
            .expect("empty requested side has an empty complete relation");
    let expected_realized = realized(&[3]);
    assert_eq!(
        empty_request_facts.realized.as_slice(),
        expected_realized.as_slice()
    );
    assert!(empty_request_facts.requested_to_realized.is_empty());

    let nonempty_requested = requested(&[2]);
    let empty_realized_facts =
        bind_complete_realization::<FixtureProblem>(&nonempty_requested, realized(&[]))
            .expect("empty realized side has an empty complete relation");
    assert!(empty_realized_facts.realized.is_empty());
    assert!(empty_realized_facts.requested_to_realized.is_empty());

    let both_empty_requested = requested(&[]);
    let empty_facts =
        bind_complete_realization::<FixtureProblem>(&both_empty_requested, realized(&[]))
            .expect("empty complete relation is structurally exact");
    assert!(empty_facts.realized.is_empty());
    assert!(empty_facts.requested_to_realized.is_empty());

    let submitted_changes = OrderedValues::try_new(Vec::<ChangedValue<u8, u8>>::new())
        .expect("empty changed domain is unique");
    let realized =
        OrderedValues::try_new(vec![VariableId(1)]).expect("singleton realized domain is unique");
    let (retained_changes, edges) =
        relate_changes(submitted_changes, &realized, |_change| VariableId(1))
            .expect("empty changed relation is exact");
    assert!(retained_changes.is_empty());
    assert!(edges.is_empty());
}

#[test]
fn outside_realized_mutant_retains_complete_builder_operands() {
    let requested = requested(&[1]);
    let realized = realized(&[4, 7]);
    let expected_realized = realized.clone();
    let result = build_complete_realization_with::<FixtureProblem>(
        &requested,
        realized,
        |requested_domain, _realized| {
            vec![RelationEdge::new(
                requested_domain.get(0).copied().expect("one request"),
                VariableId(99),
            )]
        },
    );
    let Err(error) = result else {
        panic!("outside-realized mutant must fail");
    };
    assert_eq!(error.realized(), &expected_realized);
    assert_eq!(
        error.source().and_then(
            |source| source.downcast_ref::<RelationEdgesError<DeclaredAction, VariableId>>()
        ),
        Some(error.relation_error()),
    );
    assert_eq!(
        error.relation_error(),
        &RelationEdgesError::RightOutsideDomain {
            edge_position: 0,
            endpoint: VariableId(99),
        }
    );
    let (retained, cause) = error.into_parts();
    assert_eq!(retained, expected_realized);
    assert_eq!(
        cause,
        RelationEdgesError::RightOutsideDomain {
            edge_position: 0,
            endpoint: VariableId(99),
        }
    );
}

#[test]
fn outside_realized_change_mutant_retains_exact_changed_operands() {
    let change = ChangedValue::try_new(3_u8, 8_u8, 9_u8).expect("values differ");
    let changed = OrderedValues::singleton(change.clone());
    let realized = OrderedValues::singleton(4_u8);
    let error = relate_changes(changed, &realized, |_change| 99_u8)
        .expect_err("outside-realized change must fail");
    assert_eq!(error.changed().as_slice(), std::slice::from_ref(&change));
    assert_eq!(
        error.source().and_then(|source| {
            source.downcast_ref::<RelationEdgesError<ChangedValue<u8, u8>, u8>>()
        }),
        Some(error.relation_error()),
    );
    assert_eq!(
        error.relation_error(),
        &RelationEdgesError::RightOutsideDomain {
            edge_position: 0,
            endpoint: 99,
        }
    );
    let (retained, cause) = error.into_parts();
    assert_eq!(retained.as_slice(), &[change]);
    assert_eq!(
        cause,
        RelationEdgesError::RightOutsideDomain {
            edge_position: 0,
            endpoint: 99,
        }
    );
}

#[test]
fn order_and_coverage_mutants_differ_from_complete_relation() {
    let requested = requested(&[1, 2]);
    let realized = realized(&[5, 3]);
    let facts = bind_complete_realization::<FixtureProblem>(&requested, realized)
        .expect("complete relation validates");
    let actual: Vec<_> = facts
        .requested_to_realized
        .iter()
        .map(|edge| (edge.left().destroy.get(), edge.right().0))
        .collect();
    let reversed_order_mutant = vec![(2, 3), (3, 3), (2, 5), (3, 5)];
    let dropped_coverage_mutant = vec![(2, 5), (2, 3), (3, 5)];
    assert_ne!(actual, reversed_order_mutant, "realized-major order is red");
    assert_ne!(actual, dropped_coverage_mutant, "a dropped edge is red");
    assert_eq!(actual, vec![(2, 5), (2, 3), (3, 5), (3, 3)]);
}
