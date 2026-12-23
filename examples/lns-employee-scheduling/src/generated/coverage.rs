// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Feasible per-shift coverage generation.

use crate::{Shift, WORKING_SHIFTS};

use super::{Bounds, Stream};

pub(super) fn coverage(bounds: Bounds, rng: &mut Stream, can_work: &mut [Vec<Shift>]) -> [u32; 3] {
    let staff = u32::try_from(can_work.len()).unwrap_or(u32::MAX);
    let cap = bounds.max.min(staff.checked_div(3).unwrap_or(0));
    let mut result = [0; 3];
    for (index, shift) in WORKING_SHIFTS.into_iter().enumerate() {
        result[index] = bounds.min.min(cap);
        if cap > result[index] {
            result[index] += rng.bounded(cap - result[index] + 1);
        }
        make_staff_available(result[index], shift, rng, can_work);
    }
    result
}

fn make_staff_available(needed: u32, shift: Shift, rng: &mut Stream, can_work: &mut [Vec<Shift>]) {
    let needed_count = usize::try_from(needed).unwrap_or(usize::MAX);
    let mut able = can_work
        .iter()
        .filter(|shifts| shifts.contains(&shift))
        .count();
    for shifts in can_work.iter_mut() {
        if able >= needed_count || !rng.below_per_mille(500) {
            continue;
        }
        if !shifts.contains(&shift) {
            shifts.push(shift);
            able += 1;
        }
    }
    while able < needed_count {
        let Some(shifts) = can_work.iter_mut().find(|shifts| !shifts.contains(&shift)) else {
            break;
        };
        shifts.push(shift);
        able += 1;
    }
}
