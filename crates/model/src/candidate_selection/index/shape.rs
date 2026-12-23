// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic candidate-selection problem-shape evidence.

use serde::{Deserialize, Serialize};

use super::CandidateSelectionIndex;

/// Structural shape of the validated candidate-selection problem sent to a
/// backend.
///
/// Counts describe the raw validated input. Conflict component sizes are
/// computed from the normalized cross-item conflict relation and include
/// isolated items, so the field is useful even when the problem has no hard
/// conflicts. `cartesian_product` is checked against `u128`; `None` means the
/// product could not be represented exactly.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateSelectionProblemShape {
    /// Number of items.
    pub item_count: usize,
    /// Number of candidates across all item domains.
    pub candidate_count: usize,
    /// Number of unary candidate costs.
    pub cost_count: usize,
    /// Number of tuple costs.
    pub tuple_cost_count: usize,
    /// Number of raw hard conflicts.
    pub conflict_count: usize,
    /// Number of candidates in each domain width. Index zero is unused.
    pub domain_histogram: Vec<usize>,
    /// Smallest domain width, or zero for an empty valid problem.
    pub min_domain_width: usize,
    /// Largest domain width, or zero for an empty valid problem.
    pub max_domain_width: usize,
    /// Checked pre-propagation Cartesian product of domain widths.
    #[serde(with = "option_u128_decimal")]
    pub cartesian_product: Option<u128>,
    /// Raw self-conflicts where both references name the same candidate.
    pub self_conflict_count: usize,
    /// Raw same-item conflicts between distinct candidates. Exact-one
    /// semantics make these redundant rather than unary restrictions.
    pub same_item_redundant_conflict_count: usize,
    /// Raw cross-item conflicts.
    pub cross_item_conflict_count: usize,
    /// Normalized cross-item connected-component sizes, descending. Isolated
    /// items are present as components of size one.
    pub cross_item_component_sizes: Vec<usize>,
}

impl CandidateSelectionProblemShape {
    /// Returns the shape of the empty candidate-selection problem.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            item_count: 0,
            candidate_count: 0,
            cost_count: 0,
            tuple_cost_count: 0,
            conflict_count: 0,
            domain_histogram: Vec::new(),
            min_domain_width: 0,
            max_domain_width: 0,
            cartesian_product: Some(1),
            self_conflict_count: 0,
            same_item_redundant_conflict_count: 0,
            cross_item_conflict_count: 0,
            cross_item_component_sizes: Vec::new(),
        }
    }

    pub(super) fn from_index(index: &CandidateSelectionIndex) -> Self {
        let mut domain_histogram: Vec<usize> = if index.item_count() == 0 {
            Vec::new()
        } else {
            vec![0; index.max_domain_width().saturating_add(1)]
        };
        for item in index.item_keys() {
            let width = index.candidate_count_for_item(item);
            domain_histogram[width] += 1;
        }
        let mut self_conflict_count: usize = 0;
        let mut same_item_redundant_conflict_count: usize = 0;
        let mut cross_item_conflict_count: usize = 0;
        for conflict in index.conflicts() {
            let left = conflict.left();
            let right = conflict.right();
            match left.item().cmp(&right.item()) {
                std::cmp::Ordering::Equal if left == right => {
                    self_conflict_count += 1;
                }
                std::cmp::Ordering::Equal => {
                    same_item_redundant_conflict_count += 1;
                }
                std::cmp::Ordering::Less | std::cmp::Ordering::Greater => {
                    cross_item_conflict_count += 1;
                }
            }
        }

        let partition = index.component_partition();
        let mut cross_item_component_sizes =
            partition.components().map(<[u32]>::len).collect::<Vec<_>>();
        cross_item_component_sizes.sort_unstable_by(|left, right| right.cmp(left));

        assert_eq!(
            self_conflict_count + same_item_redundant_conflict_count + cross_item_conflict_count,
            index.stats().conflict_count,
            "raw conflict classes must partition indexed conflicts"
        );

        Self {
            item_count: index.item_count(),
            candidate_count: index.stats().candidate_count,
            cost_count: index.stats().cost_count,
            tuple_cost_count: index.stats().tuple_cost_count,
            conflict_count: index.stats().conflict_count,
            domain_histogram,
            min_domain_width: index.min_domain_width(),
            max_domain_width: index.max_domain_width(),
            cartesian_product: index.cartesian_product(),
            self_conflict_count,
            same_item_redundant_conflict_count,
            cross_item_conflict_count,
            cross_item_component_sizes,
        }
    }
}

mod option_u128_decimal {
    use serde::{Deserialize as _, Deserializer, Serializer, de::Error as _};

    #[expect(
        clippy::ref_option,
        reason = "serde with adapters receive a reference to the wrapped field"
    )]
    pub(super) fn serialize<S>(wrapped: &Option<u128>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match wrapped {
            Some(number) => serializer.serialize_some(&number.to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<Option<u128>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let encoded = Option::<String>::deserialize(deserializer)?;
        encoded
            .map(|decimal| {
                decimal
                    .parse()
                    .map_err(|error| D::Error::custom(format!("invalid u128 decimal: {error}")))
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
        CandidateSelectionProblem,
    };

    use super::{CandidateSelectionIndex, CandidateSelectionProblemShape};

    #[test]
    fn canonical_order_is_owned_by_the_index() {
        let problem = CandidateSelectionProblem::new("canonical")
            .with_item(CandidateSelectionItem::new(
                "item-z",
                vec![
                    CandidateSelectionCandidate::new("candidate-b"),
                    CandidateSelectionCandidate::new("candidate-a"),
                ],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-a",
                vec![CandidateSelectionCandidate::new("candidate-z")],
            ));
        let index = CandidateSelectionIndex::new(&problem).expect("valid index");
        let items = index
            .canonical_item_keys()
            .map(|item| index.item_id(item).as_str().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(items, ["item-a", "item-z"]);
        let item_z = index.item_key_by_str("item-z").expect("item-z");
        let candidates = index
            .canonical_candidate_keys_for_item(item_z)
            .iter()
            .map(|candidate| index.candidate_id(*candidate).as_str().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(candidates, ["candidate-a", "candidate-b"]);
    }

    #[test]
    fn shape_counts_raw_conflicts_and_normalizes_components() {
        let candidate_a = CandidateRef::new("item-a", "candidate-a");
        let candidate_b = CandidateRef::new("item-a", "candidate-b");
        let candidate_c = CandidateRef::new("item-b", "candidate-a");
        let problem = CandidateSelectionProblem::new("shape")
            .with_item(CandidateSelectionItem::new(
                "item-a",
                vec![
                    CandidateSelectionCandidate::new("candidate-a"),
                    CandidateSelectionCandidate::new("candidate-b"),
                ],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-b",
                vec![CandidateSelectionCandidate::new("candidate-a")],
            ))
            .with_conflicts([
                CandidateConflict::new(candidate_a.clone(), candidate_a.clone()),
                CandidateConflict::new(candidate_a.clone(), candidate_b),
                CandidateConflict::new(candidate_a.clone(), candidate_c.clone()),
                CandidateConflict::new(candidate_c, candidate_a),
            ]);
        let index = CandidateSelectionIndex::new(&problem).expect("valid index");
        let shape = index.problem_shape();
        assert_eq!(shape.domain_histogram, [0, 1, 1]);
        assert_eq!(shape.min_domain_width, 1);
        assert_eq!(shape.max_domain_width, 2);
        assert_eq!(shape.cartesian_product, Some(2));
        assert_eq!(shape.self_conflict_count, 1);
        assert_eq!(shape.same_item_redundant_conflict_count, 1);
        assert_eq!(shape.cross_item_conflict_count, 2);
        assert_eq!(shape.cross_item_component_sizes, [2]);
    }

    #[test]
    fn empty_shape_uses_zero_widths_and_unit_product() {
        let problem = CandidateSelectionProblem::new("empty");
        let index = CandidateSelectionIndex::new(&problem).expect("empty is valid");
        let shape = index.problem_shape();
        assert_eq!(shape.min_domain_width, 0);
        assert_eq!(shape.max_domain_width, 0);
        assert_eq!(shape.cartesian_product, Some(1));
        assert_eq!(shape.domain_histogram, Vec::<usize>::new());
        assert_eq!(shape.cross_item_component_sizes, Vec::<usize>::new());
    }

    #[test]
    fn canonical_order_and_shape_ignore_source_permutations() {
        let first = CandidateSelectionProblem::new("permutations")
            .with_item(CandidateSelectionItem::new(
                "item-z",
                vec![
                    CandidateSelectionCandidate::new("candidate-b"),
                    CandidateSelectionCandidate::new("candidate-a"),
                ],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-a",
                vec![CandidateSelectionCandidate::new("candidate-z")],
            ));
        let permuted = CandidateSelectionProblem::new("permutations")
            .with_item(CandidateSelectionItem::new(
                "item-a",
                vec![CandidateSelectionCandidate::new("candidate-z")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-z",
                vec![
                    CandidateSelectionCandidate::new("candidate-a"),
                    CandidateSelectionCandidate::new("candidate-b"),
                ],
            ));
        let first_index = CandidateSelectionIndex::new(&first).expect("valid first index");
        let permuted_index = CandidateSelectionIndex::new(&permuted).expect("valid permuted index");
        let canonical_ids = |index: &CandidateSelectionIndex| {
            index
                .canonical_item_keys()
                .flat_map(|item| {
                    index
                        .canonical_candidate_keys_for_item(item)
                        .iter()
                        .map(move |candidate| {
                            (
                                index.item_id(item).as_str().to_owned(),
                                index.candidate_id(*candidate).as_str().to_owned(),
                            )
                        })
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(canonical_ids(&first_index), canonical_ids(&permuted_index));
        assert_eq!(first_index.problem_shape(), permuted_index.problem_shape());
    }

    #[test]
    fn components_include_isolates_and_normalize_reversed_duplicate_edges() {
        let edge = |left: &str, right: &str| {
            CandidateConflict::new(
                CandidateRef::new(left, "candidate"),
                CandidateRef::new(right, "candidate"),
            )
        };
        let base = CandidateSelectionProblem::new("components")
            .with_item(CandidateSelectionItem::new(
                "item-a",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-b",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-c",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-d",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-isolated",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_conflicts([edge("item-a", "item-b"), edge("item-c", "item-d")]);
        let duplicated = CandidateSelectionProblem::new("components")
            .with_item(CandidateSelectionItem::new(
                "item-isolated",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-d",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-c",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-b",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_item(CandidateSelectionItem::new(
                "item-a",
                vec![CandidateSelectionCandidate::new("candidate")],
            ))
            .with_conflicts([
                edge("item-b", "item-a"),
                edge("item-a", "item-b"),
                edge("item-d", "item-c"),
                edge("item-c", "item-d"),
            ]);
        let base_index = CandidateSelectionIndex::new(&base).expect("valid base index");
        let duplicated_index =
            CandidateSelectionIndex::new(&duplicated).expect("valid duplicate index");
        let base_shape = base_index.problem_shape();
        let duplicate_shape = duplicated_index.problem_shape();
        assert_eq!(base_shape.cross_item_component_sizes, [2, 2, 1]);
        assert_eq!(duplicate_shape.cross_item_component_sizes, [2, 2, 1]);
        assert_eq!(base_shape.cross_item_conflict_count, 2);
        assert_eq!(duplicate_shape.cross_item_conflict_count, 4);
        assert_eq!(base_shape.item_count, duplicate_shape.item_count);
    }

    #[test]
    fn cartesian_product_uses_decimal_strings_and_preserves_u128_exactness() {
        let shape = |cartesian_product| CandidateSelectionProblemShape {
            item_count: 1,
            candidate_count: 1,
            cost_count: 0,
            tuple_cost_count: 0,
            conflict_count: 0,
            domain_histogram: vec![0, 1],
            min_domain_width: 1,
            max_domain_width: 1,
            cartesian_product,
            self_conflict_count: 0,
            same_item_redundant_conflict_count: 0,
            cross_item_conflict_count: 0,
            cross_item_component_sizes: vec![1],
        };
        for expected in [1_u128 << 64_u32, u128::MAX] {
            let json = serde_json::to_value(shape(Some(expected))).expect("shape serializes");
            assert_eq!(json["cartesian_product"], expected.to_string());
            let decoded: CandidateSelectionProblemShape =
                serde_json::from_value(json).expect("shape deserializes");
            assert_eq!(decoded.cartesian_product, Some(expected));
        }
        let null = serde_json::to_value(shape(None)).expect("overflow shape serializes");
        assert!(null["cartesian_product"].is_null());
    }

    #[test]
    fn checked_cartesian_product_overflow_is_constructible() {
        let mut problem = CandidateSelectionProblem::new("overflow");
        for item_index in 0_usize..128_usize {
            problem = problem.with_item(CandidateSelectionItem::new(
                format!("item:{item_index:03}"),
                vec![
                    CandidateSelectionCandidate::new("candidate:a"),
                    CandidateSelectionCandidate::new("candidate:b"),
                ],
            ));
        }
        let index = CandidateSelectionIndex::new(&problem).expect("128 two-candidate domains");
        assert_eq!(index.problem_shape().cartesian_product, None);
    }
}
