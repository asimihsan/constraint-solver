// SPDX-License-Identifier: MPL-2.0

use std::cmp::Reverse;

use super::{ExhaustedBudget, Search};

/// Heap entries for assigned variables may keep their previous score. They
/// are either skipped at the root or repaired before becoming eligible.
pub(super) struct DecisionHeap {
    entries: Vec<Key>,
    positions: Vec<Option<usize>>,
}

type Key = (u64, Reverse<usize>);

impl DecisionHeap {
    pub(super) fn new(activity: &[u64], search: &mut Search<'_>) -> Result<Self, ExhaustedBudget> {
        let mut heap = Self {
            entries: Vec::with_capacity(activity.len()),
            positions: vec![None; activity.len()],
        };
        for (variable, &score) in activity.iter().enumerate() {
            heap.restore(variable, score, search)?;
        }
        Ok(heap)
    }

    pub(super) fn restore(
        &mut self,
        variable: usize,
        score: u64,
        search: &mut Search<'_>,
    ) -> Result<(), ExhaustedBudget> {
        search.charge()?;
        if score == 0 {
            return Ok(());
        }
        let key = (score, Reverse(variable));
        let mut index = if let Some(index) = self.positions[variable] {
            debug_assert!(key >= self.entries[index]);
            if key == self.entries[index] {
                return Ok(());
            }
            search.charge()?;
            self.entries[index] = key;
            index
        } else {
            search.charge()?;
            let index = self.entries.len();
            self.entries.push(key);
            self.positions[variable] = Some(index);
            index
        };
        while index > 0 {
            let parent = (index - 1) / 2;
            search.charge()?;
            if self.entries[parent] >= key {
                break;
            }
            self.swap(index, parent, search)?;
            index = parent;
        }
        Ok(())
    }

    pub(super) fn choose(
        &mut self,
        search: &mut Search<'_>,
    ) -> Result<Option<usize>, ExhaustedBudget> {
        loop {
            search.charge()?;
            let Some(&(_, Reverse(variable))) = self.entries.first() else {
                return Ok(None);
            };
            if search.values[variable].is_none() {
                return Ok(Some(variable));
            }
            search.charge()?;
            self.entries.swap_remove(0);
            self.positions[variable] = None;
            if let Some(&(_, Reverse(new_root))) = self.entries.first() {
                self.positions[new_root] = Some(0);
                self.sift_down(search)?;
            }
        }
    }

    fn sift_down(&mut self, search: &mut Search<'_>) -> Result<(), ExhaustedBudget> {
        let mut index = 0;
        while 2 * index + 1 < self.entries.len() {
            let mut child = 2 * index + 1;
            if child + 1 < self.entries.len() {
                search.charge()?;
                if self.entries[child + 1] > self.entries[child] {
                    child += 1;
                }
            }
            search.charge()?;
            if self.entries[index] >= self.entries[child] {
                break;
            }
            self.swap(index, child, search)?;
            index = child;
        }
        Ok(())
    }

    fn swap(
        &mut self,
        left: usize,
        right: usize,
        search: &mut Search<'_>,
    ) -> Result<(), ExhaustedBudget> {
        search.charge()?;
        self.entries.swap(left, right);
        self.positions[self.entries[left].1.0] = Some(left);
        self.positions[self.entries[right].1.0] = Some(right);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use proptest::prelude::*;

    use super::{DecisionHeap, Reverse, Search};
    use crate::boolean_clauses::{BooleanFormula, ClauseLimits};

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn restores_order_after_generated_assignments_bumps_and_undo(
            initial in prop::array::uniform8(0_u64..=3),
            operations in prop::collection::vec((0_usize..8, 0_u8..4, any::<bool>()), 1..128),
        ) {
            let formula = BooleanFormula::new(8, &[], ClauseLimits {
                variables: 8, clauses: 0, literal_occurrences: 0, clause_width: 0,
            }).unwrap();
            let mut search = Search::new(&formula, NonZeroU64::new(100_000).unwrap());
            let mut activity = initial;
            let mut heap = DecisionHeap::new(&activity, &mut search).unwrap();
            for (variable, operation, large_bump) in operations {
                match operation {
                    0 => search.values[variable] = Some(true),
                    1 => {
                        let bump = if large_bump { u64::MAX } else { 1 };
                        activity[variable] = activity[variable].saturating_add(bump);
                        if search.values[variable].is_none() {
                            heap.restore(variable, activity[variable], &mut search).unwrap();
                        }
                    }
                    2 => {
                        search.values[variable] = None;
                        heap.restore(variable, activity[variable], &mut search).unwrap();
                    }
                    _ => {}
                }

                let expected = (0..8)
                    .filter(|&index| search.values[index].is_none() && activity[index] != 0)
                    .max_by_key(|&index| (activity[index], Reverse(index)));
                prop_assert_eq!(heap.choose(&mut search).unwrap(), expected);
                prop_assert!(heap.entries.len() <= activity.len());
                for (position, &(_, Reverse(index))) in heap.entries.iter().enumerate() {
                    prop_assert_eq!(heap.positions[index], Some(position));
                }
                for (index, position) in heap.positions.iter().enumerate() {
                    if let Some(position) = position {
                        let (_, Reverse(stored)) = heap.entries[*position];
                        prop_assert_eq!(index, stored);
                    }
                }
            }
        }
    }
}
