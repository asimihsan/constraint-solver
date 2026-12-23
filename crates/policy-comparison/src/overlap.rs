// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Tier-A node-overlap removal fixture (random rectangles, Dwyer-2005 style).
//!
//! Rectangles start densely packed; the score minimizes total pairwise overlap
//! area first and total displacement from the generated layout second. Entity
//! slots alternate x/y per rectangle (`slot 2i` = x, `slot 2i + 1` = y).

use constraint_solver_core::{DeterministicRng, EvaluatedScore, ReproducibleRng as _, ScoreSchema};

use crate::archetype::OperatorArchetype;
use crate::harness::{ComparisonDomain, OperatorSpec};
use crate::scoring::{comparison_schema, comparison_score};

const RECT_MIN_EXTENT: u64 = 8;
const RECT_EXTENT_RANGE: u64 = 17;
const REPAIR_STEP: i64 = 8;
const REPAIR_RADIUS_STEPS: i64 = 3;

/// Generated node-overlap removal instance.
#[derive(Clone)]
pub struct OverlapDomain {
    fixture: String,
    widths: Vec<i64>,
    heights: Vec<i64>,
    initial_positions: Vec<i64>,
    schema: ScoreSchema,
}

/// Generates a seeded instance with `size` rectangles.
pub fn generate(instance_seed: u64, size: usize) -> OverlapDomain {
    let mut rng = DeterministicRng::with_stream(instance_seed, "tier-a:node-overlap");
    let count = size.max(2);
    let span = span_for(count);
    let mut widths = Vec::with_capacity(count);
    let mut heights = Vec::with_capacity(count);
    let mut initial_positions = Vec::with_capacity(count.saturating_mul(2));
    for _rect in 0..count {
        widths.push(bounded(&mut rng, RECT_MIN_EXTENT, RECT_EXTENT_RANGE));
        heights.push(bounded(&mut rng, RECT_MIN_EXTENT, RECT_EXTENT_RANGE));
        initial_positions.push(bounded(&mut rng, 0, span));
        initial_positions.push(bounded(&mut rng, 0, span));
    }
    OverlapDomain {
        fixture: format!("tier-a:node-overlap:n{count}"),
        widths,
        heights,
        initial_positions,
        schema: comparison_schema("node-overlap"),
    }
}

fn span_for(count: usize) -> u64 {
    // Half the area needed for non-overlapping average rectangles, so the
    // generated layout is reliably dense with overlaps.
    let average_extent = RECT_MIN_EXTENT.saturating_add(RECT_EXTENT_RANGE.wrapping_shr(1));
    let wide_count = u64::try_from(count).unwrap_or(u64::MAX);
    let packed_area = wide_count.saturating_mul(average_extent.saturating_mul(average_extent));
    packed_area.wrapping_shr(1).isqrt().max(RECT_MIN_EXTENT)
}

fn bounded(rng: &mut DeterministicRng, minimum: u64, range: u64) -> i64 {
    let offset = rng.choose_u64_below(range.max(1)).unwrap_or(0);
    i64::try_from(minimum.saturating_add(offset)).unwrap_or(i64::MAX)
}

impl OverlapDomain {
    const fn rect_count(&self) -> usize {
        self.widths.len()
    }

    fn overlap_area(&self, values: &[i64], left: usize, right: usize) -> i64 {
        let (Some(&left_x), Some(&left_y), Some(&right_x), Some(&right_y)) = (
            values.get(left.saturating_mul(2)),
            values.get(left.saturating_mul(2).saturating_add(1)),
            values.get(right.saturating_mul(2)),
            values.get(right.saturating_mul(2).saturating_add(1)),
        ) else {
            return 0;
        };
        let (Some(&left_w), Some(&left_h), Some(&right_w), Some(&right_h)) = (
            self.widths.get(left),
            self.heights.get(left),
            self.widths.get(right),
            self.heights.get(right),
        ) else {
            return 0;
        };
        let overlap_w = (left_x.saturating_add(left_w))
            .min(right_x.saturating_add(right_w))
            .saturating_sub(left_x.max(right_x))
            .max(0);
        let overlap_h = (left_y.saturating_add(left_h))
            .min(right_y.saturating_add(right_h))
            .saturating_sub(left_y.max(right_y))
            .max(0);
        overlap_w.saturating_mul(overlap_h)
    }

    fn rect_overlap_totals(&self, values: &[i64]) -> Vec<i64> {
        let count = self.rect_count();
        let mut totals = vec![0_i64; count];
        for left in 0..count {
            for right in left.saturating_add(1)..count {
                let area = self.overlap_area(values, left, right);
                if area > 0 {
                    if let Some(total) = totals.get_mut(left) {
                        *total = total.saturating_add(area);
                    }
                    if let Some(total) = totals.get_mut(right) {
                        *total = total.saturating_add(area);
                    }
                }
            }
        }
        totals
    }

    fn worst_pair(&self, values: &[i64]) -> Option<(usize, usize, i64)> {
        let count = self.rect_count();
        let mut worst: Option<(usize, usize, i64)> = None;
        for left in 0..count {
            for right in left.saturating_add(1)..count {
                let area = self.overlap_area(values, left, right);
                if area > 0 && worst.is_none_or(|(_, _, best)| area > best) {
                    worst = Some((left, right, area));
                }
            }
        }
        worst
    }

    fn rect_slots(rect: usize) -> Vec<usize> {
        vec![
            rect.saturating_mul(2),
            rect.saturating_mul(2).saturating_add(1),
        ]
    }

    fn displacement(&self, values: &[i64]) -> i64 {
        values
            .iter()
            .zip(&self.initial_positions)
            .map(|(value, initial)| value.abs_diff(*initial))
            .fold(0_i64, |total, delta| {
                total.saturating_add(i64::try_from(delta).unwrap_or(i64::MAX))
            })
    }

    /// Places one rectangle at the candidate position minimizing local
    /// overlap, breaking ties toward the smallest displacement.
    fn place_rect(&self, rect: usize, values: &mut [i64]) {
        let x_slot = rect.saturating_mul(2);
        let y_slot = x_slot.saturating_add(1);
        let (Some(&current_x), Some(&current_y)) = (values.get(x_slot), values.get(y_slot)) else {
            return;
        };
        let mut candidates = Vec::new();
        for x_step in -REPAIR_RADIUS_STEPS..=REPAIR_RADIUS_STEPS {
            for y_step in -REPAIR_RADIUS_STEPS..=REPAIR_RADIUS_STEPS {
                candidates.push((
                    current_x.saturating_add(x_step.saturating_mul(REPAIR_STEP)),
                    current_y.saturating_add(y_step.saturating_mul(REPAIR_STEP)),
                ));
            }
        }
        candidates.extend(self.escape_positions(rect, values));
        let mut best: Option<(i64, i64, i64, i64)> = None;
        for (candidate_x, candidate_y) in candidates {
            if let Some(slot) = values.get_mut(x_slot) {
                *slot = candidate_x;
            }
            if let Some(slot) = values.get_mut(y_slot) {
                *slot = candidate_y;
            }
            let local_overlap = (0..self.rect_count()).filter(|other| *other != rect).fold(
                0_i64,
                |total, other| {
                    total.saturating_add(self.overlap_area(
                        values,
                        rect.min(other),
                        rect.max(other),
                    ))
                },
            );
            let (Some(&initial_x), Some(&initial_y)) = (
                self.initial_positions.get(x_slot),
                self.initial_positions.get(y_slot),
            ) else {
                continue;
            };
            let displacement = i64::try_from(
                candidate_x
                    .abs_diff(initial_x)
                    .saturating_add(candidate_y.abs_diff(initial_y)),
            )
            .unwrap_or(i64::MAX);
            if best.is_none_or(|(overlap, distance, _, _)| {
                (local_overlap, displacement) < (overlap, distance)
            }) {
                best = Some((local_overlap, displacement, candidate_x, candidate_y));
            }
        }
        if let Some((_, _, best_x, best_y)) = best {
            if let Some(slot) = values.get_mut(x_slot) {
                *slot = best_x;
            }
            if let Some(slot) = values.get_mut(y_slot) {
                *slot = best_y;
            }
        }
    }

    /// Positions immediately clear of every currently overlapping partner.
    fn escape_positions(&self, rect: usize, values: &[i64]) -> Vec<(i64, i64)> {
        let x_slot = rect.saturating_mul(2);
        let y_slot = x_slot.saturating_add(1);
        let (Some(&rect_x), Some(&rect_y), Some(&rect_w), Some(&rect_h)) = (
            values.get(x_slot),
            values.get(y_slot),
            self.widths.get(rect),
            self.heights.get(rect),
        ) else {
            return Vec::new();
        };
        let mut positions = Vec::new();
        for other in (0..self.rect_count()).filter(|other| *other != rect) {
            if self.overlap_area(values, rect.min(other), rect.max(other)) == 0 {
                continue;
            }
            let other_x_slot = other.saturating_mul(2);
            let (Some(&other_x), Some(&other_y), Some(&other_w), Some(&other_h)) = (
                values.get(other_x_slot),
                values.get(other_x_slot.saturating_add(1)),
                self.widths.get(other),
                self.heights.get(other),
            ) else {
                continue;
            };
            positions.push((other_x.saturating_add(other_w), rect_y));
            positions.push((other_x.saturating_sub(rect_w), rect_y));
            positions.push((rect_x, other_y.saturating_add(other_h)));
            positions.push((rect_x, other_y.saturating_sub(rect_h)));
        }
        positions
    }
}

impl ComparisonDomain for OverlapDomain {
    fn fixture_name(&self) -> &str {
        &self.fixture
    }

    fn entity_prefix(&self) -> &'static str {
        "rect-slot"
    }

    fn entity_count(&self) -> usize {
        self.initial_positions.len()
    }

    fn initial_values(&self) -> Vec<i64> {
        self.initial_positions.clone()
    }

    fn score(&self, values: &[i64]) -> EvaluatedScore {
        let overlap_total = self
            .rect_overlap_totals(values)
            .iter()
            .fold(0_i64, |total, rect_total| total.saturating_add(*rect_total));
        // Pair areas were credited to both rectangles; halve back to pairs.
        comparison_score(
            &self.schema,
            overlap_total.wrapping_shr(1),
            self.displacement(values),
        )
    }

    fn operators(&self) -> Vec<OperatorSpec> {
        vec![
            OperatorSpec {
                id: "max-overlap-rect",
                static_weight: 2,
                archetype: OperatorArchetype::Targeted,
            },
            OperatorSpec {
                id: "worst-pair",
                static_weight: 3,
                archetype: OperatorArchetype::Related,
            },
            OperatorSpec {
                id: "random-rect",
                static_weight: 1,
                archetype: OperatorArchetype::Random,
            },
        ]
    }

    fn destroy(
        &self,
        operator_index: usize,
        values: &[i64],
        iteration: u64,
        seed: u64,
    ) -> Option<Vec<usize>> {
        match operator_index {
            0 => {
                let totals = self.rect_overlap_totals(values);
                let (rect, total) = totals
                    .iter()
                    .enumerate()
                    .max_by_key(|(index, total)| (**total, usize::MAX.saturating_sub(*index)))?;
                (*total > 0).then(|| Self::rect_slots(rect))
            }
            1 => {
                let (left, right, _area) = self.worst_pair(values)?;
                let mut slots = Self::rect_slots(left);
                slots.extend(Self::rect_slots(right));
                Some(slots)
            }
            2 => {
                let mut rng = DeterministicRng::with_stream(
                    seed,
                    format!("{}:random-rect:{iteration}", self.fixture),
                );
                let totals = self.rect_overlap_totals(values);
                let overlapping: Vec<usize> = totals
                    .iter()
                    .enumerate()
                    .filter_map(|(index, total)| (*total > 0).then_some(index))
                    .collect();
                let pool = if overlapping.is_empty() {
                    (0..self.rect_count()).collect()
                } else {
                    overlapping
                };
                let chosen = rng.choose_index(pool.len())?;
                pool.get(chosen).map(|rect| Self::rect_slots(*rect))
            }
            _other => None,
        }
    }

    fn repair(&self, free: &[usize], values: &mut [i64]) {
        let mut rects: Vec<usize> = free.iter().map(|slot| slot.wrapping_shr(1)).collect();
        rects.sort_unstable();
        rects.dedup();
        for rect in rects {
            self.place_rect(rect, values);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic_and_dense() {
        let first = generate(11, 24);
        let second = generate(11, 24);
        assert_eq!(first.initial_positions, second.initial_positions);
        assert_eq!(first.widths, second.widths);
        let seed_score = first.score(&first.initial_values());
        assert!(
            seed_score.score.values().first().copied().unwrap_or(0) > 0,
            "generated layout must start with overlap"
        );
    }

    #[test]
    fn repair_never_worsens_the_freed_rectangle_overlap() {
        let domain = generate(11, 24);
        let mut values = domain.initial_values();
        let before = domain.score(&values);
        let free = domain
            .destroy(0, &values, 0, 7)
            .unwrap_or_else(|| vec![0, 1]);
        domain.repair(&free, &mut values);
        let after = domain.score(&values);
        assert!(
            after.score.values().first() <= before.score.values().first(),
            "targeted repair must not increase total overlap"
        );
    }
}
