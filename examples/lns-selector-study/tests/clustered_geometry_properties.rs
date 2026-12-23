// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated exhaustive laws for the clustered rectangle hard-factor graph.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated values into bounded fixtures"
)]

use bolero::generator::gen_arbitrary;
use constraint_solver_example_lns_selector_study::fixtures::rectangles::{
    ClusteredRectangles, Position,
};
use constraint_solver_lns::{RelatedVariables as _, VariableId};
use proptest::prelude::{ProptestConfig, any, proptest};

#[derive(Clone, Copy, Debug)]
struct GeometryCase {
    width: i32,
    height: i32,
    gap: i32,
    first_cluster: usize,
    second_cluster: usize,
}

impl GeometryCase {
    fn from_raw(width: u8, height: u8, gap: u8, first: u8, second: u8) -> Self {
        Self {
            width: i32::from(width.rem_euclid(12).saturating_add(1)),
            height: i32::from(height.rem_euclid(12).saturating_add(1)),
            gap: i32::from(gap.rem_euclid(8).saturating_add(1)),
            first_cluster: usize::from(first.rem_euclid(7).saturating_add(2)),
            second_cluster: usize::from(second.rem_euclid(7).saturating_add(2)),
        }
    }

    fn fixture(self) -> ClusteredRectangles {
        ClusteredRectangles::two_clusters(
            self.width,
            self.height,
            self.gap,
            self.first_cluster,
            self.second_cluster,
        )
    }
}

#[derive(Clone, Debug)]
struct RelationshipMatrix(Vec<Vec<(usize, u32)>>);

impl RelationshipMatrix {
    fn emitted(fixture: &ClusteredRectangles) -> Self {
        let mut rows = Vec::with_capacity(fixture.domains().len());
        for source in 0..fixture.domains().len() {
            let mut related = Vec::new();
            fixture.related(variable(source), &mut related);
            rows.push(
                related
                    .into_iter()
                    .map(|(candidate, arity)| {
                        (
                            candidate
                                .slot_within(fixture.domains().len())
                                .expect("fixture relationships stay in range"),
                            arity,
                        )
                    })
                    .collect(),
            );
        }
        Self(rows)
    }

    fn omission_mutant(&self) -> Self {
        let mut mutated = self.clone();
        mutated.0[0].retain(|(candidate, _arity)| *candidate != 1);
        Self(mutated.0)
    }

    fn spurious_relation_mutant(&self, first_cluster: usize) -> Self {
        let mut mutated = self.clone();
        mutated.0[0].push((first_cluster, 2));
        Self(mutated.0)
    }
}

fn variable(slot: usize) -> VariableId {
    VariableId(u32::try_from(slot).expect("generated fixture slots fit u32"))
}

/// Independent separation oracle. It deliberately does not call the fixture's
/// production geometry predicate.
fn oracle_too_close(first: Position, second: Position, size: (i32, i32), gap: i32) -> bool {
    let (width, height) = (i64::from(size.0), i64::from(size.1));
    let required_gap = i64::from(gap);
    let (first_x, first_y) = (i64::from(first.0), i64::from(first.1));
    let (second_x, second_y) = (i64::from(second.0), i64::from(second.1));
    let separated_x =
        first_x + width + required_gap <= second_x || second_x + width + required_gap <= first_x;
    let separated_y =
        first_y + height + required_gap <= second_y || second_y + height + required_gap <= first_y;
    !(separated_x || separated_y)
}

fn pair_can_interact(fixture: &ClusteredRectangles, first: usize, second: usize) -> bool {
    fixture.domains()[first].iter().any(|first_position| {
        fixture.domains()[second].iter().any(|second_position| {
            oracle_too_close(
                *first_position,
                *second_position,
                fixture.rectangle_size(),
                fixture.gap(),
            )
        })
    })
}

fn assert_relationships_equal_geometry(
    case: GeometryCase,
    fixture: &ClusteredRectangles,
    relationships: &RelationshipMatrix,
) {
    let variable_count = fixture.domains().len();
    for first in 0..variable_count {
        for second in (first + 1)..variable_count {
            let potential = pair_can_interact(fixture, first, second);
            let forward: Vec<u32> = relationships.0[first]
                .iter()
                .filter_map(|(candidate, arity)| (*candidate == second).then_some(*arity))
                .collect();
            let reverse: Vec<u32> = relationships.0[second]
                .iter()
                .filter_map(|(candidate, arity)| (*candidate == first).then_some(*arity))
                .collect();
            let expected = if potential { vec![2] } else { Vec::new() };
            assert_eq!(
                forward, expected,
                "forward relationship disagrees with exhaustive geometry for case {case:?}, pair {first}-{second}"
            );
            assert_eq!(
                reverse, expected,
                "reverse relationship disagrees with exhaustive geometry for case {case:?}, pair {first}-{second}"
            );
        }
    }
}

/// The law: exhaustive domain products and an independent geometry oracle say
/// that emitted relationships are exactly the pairs that can violate the gap.
fn clustered_geometry_invariant(case: GeometryCase) {
    let fixture = case.fixture();
    let emitted = RelationshipMatrix::emitted(&fixture);
    assert_relationships_equal_geometry(case, &fixture, &emitted);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn generated_cluster_relationships_equal_exhaustive_geometry(
        width in any::<u8>(), height in any::<u8>(), gap in any::<u8>(),
        first in any::<u8>(), second in any::<u8>(),
    ) {
        clustered_geometry_invariant(GeometryCase::from_raw(
            width, height, gap, first, second,
        ));
    }
}

#[test]
fn clustered_geometry_invariant_is_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, u8, u8, u8, u8)>())
        .for_each(|(width, height, gap, first, second)| {
            clustered_geometry_invariant(GeometryCase::from_raw(
                *width, *height, *gap, *first, *second,
            ));
        });
}

#[test]
fn omission_mutant_is_rejected_by_the_same_geometry_invariant() {
    let case = GeometryCase::from_raw(4, 4, 2, 2, 2);
    let fixture = case.fixture();
    let mutant = RelationshipMatrix::emitted(&fixture).omission_mutant();
    let result = std::panic::catch_unwind(|| {
        assert_relationships_equal_geometry(case, &fixture, &mutant);
    });
    assert!(
        result.is_err(),
        "omitting a potential hard edge must make the law red"
    );
}

#[test]
fn spurious_relation_mutant_is_rejected_by_the_same_geometry_invariant() {
    let case = GeometryCase::from_raw(4, 4, 2, 2, 2);
    let fixture = case.fixture();
    let mutant = RelationshipMatrix::emitted(&fixture).spurious_relation_mutant(case.first_cluster);
    let result = std::panic::catch_unwind(|| {
        assert_relationships_equal_geometry(case, &fixture, &mutant);
    });
    assert!(
        result.is_err(),
        "adding an impossible cross-cluster edge must make the law red"
    );
}
