// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent BFS and admission-arithmetic laws, with no huge allocations.

use std::collections::VecDeque;

use proptest::{collection::vec, prelude::any, proptest};

use super::{
    DenseComponentBuffer, DenseComponentError, DenseComponents, DenseJoin, DensePartition,
    check_buffer, portable_count, preflight,
};

fn bfs(count: u32, edges: &[(u32, u32)]) -> Vec<Vec<u32>> {
    let vertex_count = usize::try_from(count).expect("bounded graph");
    let mut adjacency = vec![Vec::new(); vertex_count];
    for &(left, right) in edges {
        let left_index = usize::try_from(left).expect("bounded left");
        let right_index = usize::try_from(right).expect("bounded right");
        adjacency[left_index].push(right_index);
        adjacency[right_index].push(left_index);
    }
    let mut visited = vec![false; vertex_count];
    let mut components = Vec::new();
    for seed in 0..vertex_count {
        if visited[seed] {
            continue;
        }
        visited[seed] = true;
        let mut queue = VecDeque::from([seed]);
        let mut members = Vec::new();
        while let Some(vertex) = queue.pop_front() {
            members.push(u32::try_from(vertex).expect("bounded vertex"));
            for &neighbor in &adjacency[vertex] {
                if !visited[neighbor] {
                    visited[neighbor] = true;
                    queue.push_back(neighbor);
                }
            }
        }
        members.sort_unstable();
        components.push(members);
    }
    components
}

fn assert_partition(partition: &DensePartition, expected: &[Vec<u32>]) {
    let actual = partition
        .components()
        .map(<[u32]>::to_vec)
        .collect::<Vec<_>>();
    assert_eq!(
        actual, expected,
        "canonical members must equal independent BFS"
    );
    let count = expected.iter().map(Vec::len).sum::<usize>();
    assert_eq!(
        partition.vertex_count(),
        portable_count(count),
        "coverage includes every vertex once"
    );
    assert_eq!(
        partition.component_count(),
        portable_count(expected.len()),
        "all isolates are components"
    );
    assert_eq!(
        partition.component_sizes().collect::<Vec<_>>(),
        expected
            .iter()
            .map(|members| portable_count(members.len()))
            .collect::<Vec<_>>(),
        "sizes follow canonical order"
    );
    for (component, members) in expected.iter().enumerate() {
        for &vertex in members {
            assert_eq!(
                partition.component_of(vertex),
                Ok(u32::try_from(component).expect("bounded ordinal")),
                "dense component index must agree with membership"
            );
            for &other in expected.iter().flatten() {
                assert_eq!(
                    partition.component_of(vertex) == partition.component_of(other),
                    members.contains(&other),
                    "pairwise connectivity must agree with BFS"
                );
            }
        }
    }
    let invalid = u32::try_from(count).expect("bounded invalid vertex");
    assert_eq!(
        partition.component_of(invalid),
        Err(DenseComponentError::InvalidVertex {
            vertex_count: portable_count(count),
            vertex: invalid
        }),
        "out-of-range lookup is diagnosed"
    );
}

fn assert_graph(count: u32, edges: &[(u32, u32)]) {
    let expected = bfs(count, edges);
    let mut permuted = edges.to_vec();
    permuted.reverse();
    let mut rotated = edges.to_vec();
    if !rotated.is_empty() {
        rotated.rotate_left(
            edges
                .len()
                .checked_div(2)
                .expect("fixed nonzero permutation divisor"),
        );
    }
    for order in [edges, permuted.as_slice(), rotated.as_slice()] {
        let mut components = DenseComponents::try_new(u64::from(count)).expect("bounded universe");
        for &(left, right) in order {
            for join in [
                DenseJoin::new(left, right),
                DenseJoin::new(right, left),
                DenseJoin::new(left, right),
                DenseJoin::new(left, left),
            ] {
                components.join(join).expect("valid edge");
            }
        }
        let partition = components.partition();
        assert_partition(&partition, &expected);
        for _ in 0_u8..3 {
            assert_eq!(
                components.partition(),
                partition,
                "queries preserve canonical state"
            );
        }
        for join in [
            DenseJoin::new(0, count),
            DenseJoin::new(count, 0),
            DenseJoin::new(count, count),
        ] {
            let before_parent = components.parent.clone();
            let before_rank = components.rank.clone();
            assert_eq!(
                components.join(join),
                Err(DenseComponentError::InvalidJoin {
                    vertex_count: u64::from(count),
                    join
                }),
                "both endpoints must be admitted before mutation"
            );
            assert_eq!(
                &components.parent, &before_parent,
                "refusal must not compress the valid endpoint"
            );
            assert_eq!(
                &components.rank, &before_rank,
                "refusal must not change rank"
            );
            assert_eq!(
                components.partition(),
                partition,
                "refusal preserves all partition facts"
            );
        }
    }
}

#[test]
fn named_empty_isolate_chain_star_disconnected_and_transitive_graphs() {
    assert_graph(0, &[]);
    assert_graph(8, &[]);
    assert_graph(
        8,
        &(0..7)
            .map(|vertex| (vertex, vertex + 1))
            .collect::<Vec<_>>(),
    );
    assert_graph(8, &(1..8).map(|vertex| (7, vertex - 1)).collect::<Vec<_>>());
    assert_graph(9, &[(4, 6), (1, 3), (6, 8), (3, 5), (1, 5), (4, 8)]);
}

proptest! {
    #[test]
    fn generated_dense_components_agree_with_bfs(
        count in 0_u32..17,
        operands in vec((any::<u16>(), any::<u16>()), 0..80),
    ) {
        let edges = if count == 0 { Vec::new() } else {
            operands.into_iter().map(|(left, right)| (u32::from(left).checked_rem(count).expect("nonempty generated vertex universe"), u32::from(right).checked_rem(count).expect("nonempty generated vertex universe"))).collect::<Vec<_>>()
        };
        assert_graph(count, &edges);
    }
}

#[test]
fn refused_second_endpoint_does_not_even_compress_an_existing_path() {
    let mut components = DenseComponents::try_new(4).expect("four vertices");
    for (left, right) in [(0, 1), (2, 3), (0, 2)] {
        components
            .join(DenseJoin::new(left, right))
            .expect("valid join");
    }
    // Vertex 3 still reaches 0 through 2; compression would be observable.
    assert_eq!(
        components.parent,
        [0, 0, 0, 2],
        "fixture must retain a nontrivial path"
    );
    let before = components.parent.clone();
    assert!(
        components.join(DenseJoin::new(3, 4)).is_err(),
        "invalid second endpoint is refused"
    );
    assert_eq!(
        components.parent, before,
        "validation precedes compression of the valid first operand"
    );
    components
        .join(DenseJoin::new(3, 3))
        .expect("valid self join");
    assert_eq!(
        components.parent,
        [0, 0, 0, 0],
        "successful find compresses iteratively"
    );
}

#[test]
fn rank_is_bounded_by_the_logarithm_of_component_cardinality() {
    let mut components = DenseComponents::try_new(256).expect("bounded balanced tree");
    for power in 0_u32..8 {
        let stride = 1_u32 << power;
        for vertex in (0..256_u32).step_by(usize::try_from(stride * 2).expect("bounded stride")) {
            components
                .join(DenseJoin::new(vertex, vertex + stride))
                .expect("balanced join");
        }
    }
    assert_eq!(
        components.rank[0], 8,
        "rank grows once per minimum-size doubling"
    );
    assert!(
        components.rank.iter().all(|&rank| rank <= 8),
        "rank never exceeds log2 of this admitted universe"
    );
    assert_eq!(
        components.partition().component_sizes().collect::<Vec<_>>(),
        [256],
        "balanced tree remains connected"
    );
}

#[test]
fn count_and_csr_capacity_admission_never_allocates_huge_valid_buffers() {
    let max_count = u64::from(u32::MAX) + 1;
    for requested_count in [max_count + 1, u64::MAX] {
        assert_eq!(
            DenseComponents::try_new(requested_count).expect_err("outside slot universe"),
            DenseComponentError::CountOutsideSlotDomain {
                requested_count,
                max_count
            },
            "invalid huge count fails before allocation"
        );
    }
    // Pure admission, not try_new: this must never allocate a valid huge Vec.
    let full = preflight(max_count, portable_count(isize::MAX.unsigned_abs()));
    #[cfg(target_pointer_width = "64")]
    assert_eq!(
        full,
        Ok(usize::try_from(max_count).expect("64-bit extent")),
        "full u32 slot universe is admitted without a policy cap"
    );
    #[cfg(target_pointer_width = "32")]
    assert!(
        matches!(
            full,
            Err(DenseComponentError::UnaddressableBuffer {
                buffer: DenseComponentBuffer::Parents,
                ..
            })
        ),
        "wasm32 refuses a physically unaddressable full universe"
    );

    let limit = 2_u64.pow(31) - 1;
    let count = limit
        .checked_div(8)
        .expect("fixed nonzero CSR element width");
    let error = preflight(count, limit).expect_err("CSR n+1 exceeds 32-bit byte extent");
    assert_eq!(
        error,
        DenseComponentError::UnaddressableBuffer {
            vertex_count: count,
            buffer: DenseComponentBuffer::Offsets,
            entries: count + 1,
            element_bytes: 8,
            addressable_bytes: limit
        },
        "CSR preflight must include the final extent before allocation"
    );
    assert!(
        preflight(count - 1, limit).is_ok(),
        "adjacent addressable arithmetic passes without allocation"
    );
}

fn assert_buffer<T>(buffer: DenseComponentBuffer) {
    let element_bytes = portable_count(std::mem::size_of::<T>());
    let addressable_bytes = element_bytes * 4;
    assert_eq!(
        check_buffer::<T>(4, buffer, 4, addressable_bytes),
        Ok(()),
        "exact layout extent is admitted"
    );
    let error =
        check_buffer::<T>(4, buffer, 5, addressable_bytes).expect_err("one element exceeds extent");
    assert_eq!(
        error,
        DenseComponentError::UnaddressableBuffer {
            vertex_count: 4,
            buffer,
            entries: 5,
            element_bytes,
            addressable_bytes
        },
        "every concrete buffer retains its actual element size and bounds"
    );
}

#[test]
fn every_concrete_buffer_checks_its_actual_layout() {
    assert_buffer::<u32>(DenseComponentBuffer::Parents);
    assert_buffer::<u8>(DenseComponentBuffer::Ranks);
    assert_buffer::<Option<u32>>(DenseComponentBuffer::RootComponents);
    assert_buffer::<u32>(DenseComponentBuffer::ComponentIndex);
    assert_buffer::<u64>(DenseComponentBuffer::Offsets);
    assert_buffer::<u32>(DenseComponentBuffer::Members);
    assert_buffer::<u64>(DenseComponentBuffer::Counts);
    assert_buffer::<u64>(DenseComponentBuffer::Cursors);
}

#[test]
fn whole_typed_causes_round_trip_through_the_existing_validation_hierarchy() {
    let causes = [
        DenseComponentError::CountOutsideSlotDomain {
            requested_count: u64::MAX,
            max_count: u64::from(u32::MAX) + 1,
        },
        DenseComponentError::UnaddressableBuffer {
            vertex_count: 17,
            buffer: DenseComponentBuffer::Offsets,
            entries: 18,
            element_bytes: 8,
            addressable_bytes: 127,
        },
        DenseComponentError::InvalidJoin {
            vertex_count: 3,
            join: DenseJoin::new(2, 3),
        },
        DenseComponentError::InvalidVertex {
            vertex_count: 3,
            vertex: u32::MAX,
        },
    ];
    for cause in causes {
        let encoded = serde_json::to_value(&cause).expect("whole cause serialization");
        assert_eq!(
            serde_json::from_value::<DenseComponentError>(encoded.clone())
                .expect("whole cause decode"),
            cause,
            "all cause operands round trip"
        );
        let wrapped: crate::CandidateSelectionValidationError =
            serde_json::from_value(serde_json::json!({"cause": {"DenseComponents": encoded}}))
                .expect("existing validation wrapper decodes the whole cause");
        let wire = serde_json::to_value(&wrapped).expect("existing validation wrapper");
        assert_eq!(
            wire,
            serde_json::json!({"cause": {"DenseComponents": encoded}}),
            "hierarchy serializes the whole cause without projection"
        );
        assert_eq!(
            serde_json::from_value::<crate::CandidateSelectionValidationError>(wire)
                .expect("validation wrapper decode"),
            wrapped,
            "typed hierarchy round trips every nested operand"
        );
        assert_eq!(
            wrapped.validation_cause(),
            &crate::CandidateSelectionValidationCause::DenseComponents(cause),
            "reader receives the same cause"
        );
    }
}
