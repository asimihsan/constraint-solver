// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Request-bound replay mechanics for candidate-selection contradiction facts.

use super::super::backend_index::{CandidateKey, CandidateSelectionIndex, ItemKey};
use super::{
    CandidateRef, CandidateSelectionContradictionReplayError, CandidateSelectionLogicalTransition,
};

pub(super) struct ContradictionReplay<'index> {
    index: &'index CandidateSelectionIndex,
    domains: Vec<Vec<bool>>,
    decisions: Vec<Option<CandidateKey>>,
    wiped_item: Option<CandidateKey>,
}

impl<'index> ContradictionReplay<'index> {
    pub(super) fn new(
        index: &'index CandidateSelectionIndex,
    ) -> Result<Self, CandidateSelectionContradictionReplayError> {
        let mut domains = (0..index.item_count())
            .map(|ordinal| {
                let key = index.item_key_at(ordinal).ok_or(
                    CandidateSelectionContradictionReplayError::MissingDenseItem { ordinal },
                )?;
                Ok(vec![true; index.candidate_count_for_item(key)])
            })
            .collect::<Result<Vec<_>, _>>()?;
        for conflict in index.conflicts() {
            if conflict.left() == conflict.right() {
                domains[conflict.left().item().index()][conflict.left().index()] = false;
            }
        }
        let wiped_item = domains.iter().enumerate().find_map(|(item, domain)| {
            if domain.iter().any(|present| *present) {
                return None;
            }
            let item_key = index.item_key_at(item)?;
            index.candidate_keys_for_item(item_key).first().copied()
        });
        Ok(Self {
            domains,
            decisions: vec![None; index.item_count()],
            wiped_item,
            index,
        })
    }

    fn key(
        &self,
        candidate: &CandidateRef,
    ) -> Result<CandidateKey, CandidateSelectionContradictionReplayError> {
        self.index.candidate_key(candidate).ok_or_else(|| {
            CandidateSelectionContradictionReplayError::MissingCandidate {
                candidate: candidate.clone(),
            }
        })
    }

    fn remove(
        &mut self,
        key: CandidateKey,
        candidate: &CandidateRef,
    ) -> Result<(), CandidateSelectionContradictionReplayError> {
        let ordinal = key.index();
        let present = &mut self.domains[key.item().index()][ordinal];
        if !*present {
            return Err(
                CandidateSelectionContradictionReplayError::CandidateAlreadyRemoved {
                    candidate: candidate.clone(),
                },
            );
        }
        *present = false;
        if self.domains[key.item().index()]
            .iter()
            .all(|candidate_present| !candidate_present)
        {
            self.wiped_item = Some(key);
        }
        Ok(())
    }

    fn is_active(&self, key: CandidateKey) -> bool {
        let domain = &self.domains[key.item().index()];
        domain[key.index()]
            && (self.decisions[key.item().index()] == Some(key)
                || domain
                    .iter()
                    .enumerate()
                    .all(|(ordinal, present)| *present == (ordinal == key.index())))
    }

    fn has_support(&self, candidate: CandidateKey, support_item: ItemKey) -> bool {
        self.domains[support_item.index()]
            .iter()
            .enumerate()
            .filter(|(_, present)| **present)
            .any(|(ordinal, _)| {
                let Some(support) = self.index.candidate_key_at(support_item, ordinal) else {
                    return false;
                };
                !self.index.conflicts().iter().any(|conflict| {
                    (conflict.left() == candidate && conflict.right() == support)
                        || (conflict.right() == candidate && conflict.left() == support)
                })
            })
    }

    pub(super) fn item_has_active_candidates(&self, item: usize) -> bool {
        self.domains[item].iter().any(|present| *present)
    }

    pub(super) const fn wiped_item(&self) -> Option<CandidateKey> {
        self.wiped_item
    }
}

impl CandidateSelectionLogicalTransition {
    pub(super) fn replay(
        &self,
        replay: &mut ContradictionReplay<'_>,
    ) -> Result<(), CandidateSelectionContradictionReplayError> {
        if let Some(wiped) = replay.wiped_item() {
            return Err(
                CandidateSelectionContradictionReplayError::UnexpectedTransitionAfterWipeout {
                    item: replay.index.item_id(wiped.item()).clone(),
                },
            );
        }
        match self {
            Self::Decision { selected } => {
                let selected_key = replay.key(selected)?;
                if !replay.domains[selected_key.item().index()][selected_key.index()] {
                    return Err(
                        CandidateSelectionContradictionReplayError::DecisionCandidateAbsent {
                            candidate: selected.clone(),
                        },
                    );
                }
                let decision = &mut replay.decisions[selected_key.item().index()];
                if let Some(previous) = decision {
                    return Err(
                        CandidateSelectionContradictionReplayError::ItemAlreadyDecided {
                            selected: replay.index.candidate_ref(*previous),
                            attempted: replay.index.candidate_ref(selected_key),
                        },
                    );
                }
                *decision = Some(selected_key);
                Ok(())
            }
            Self::ExactOneElimination { selected, removed } => {
                let selected_key = replay.key(selected)?;
                let removed_key = replay.key(removed)?;
                if selected_key.item() != removed_key.item()
                    || selected_key == removed_key
                    || !replay.is_active(selected_key)
                {
                    return Err(
                        CandidateSelectionContradictionReplayError::InvalidAntecedent {
                            selected: selected.clone(),
                            removed: removed.clone(),
                        },
                    );
                }
                replay.remove(removed_key, removed)
            }
            Self::PairConflictElimination { selected, removed } => {
                let selected_key = replay.key(selected)?;
                let removed_key = replay.key(removed)?;
                let declared = replay.index.conflicts().iter().any(|conflict| {
                    (conflict.left() == selected_key && conflict.right() == removed_key)
                        || (conflict.right() == selected_key && conflict.left() == removed_key)
                });
                if !replay.is_active(selected_key) || !declared {
                    return Err(
                        CandidateSelectionContradictionReplayError::InvalidAntecedent {
                            selected: selected.clone(),
                            removed: removed.clone(),
                        },
                    );
                }
                replay.remove(removed_key, removed)
            }
            Self::NoSupportElimination {
                removed,
                support_item,
            } => {
                let removed_key = replay.key(removed)?;
                let support_key = replay.index.item_key_by_str(support_item).ok_or_else(|| {
                    CandidateSelectionContradictionReplayError::MissingItem {
                        item: support_item.clone(),
                    }
                })?;
                if removed_key.item() == support_key || replay.has_support(removed_key, support_key)
                {
                    return Err(
                        CandidateSelectionContradictionReplayError::NoSupportAntecedent {
                            removed: removed.clone(),
                            support_item: support_item.clone(),
                        },
                    );
                }
                replay.remove(removed_key, removed)
            }
        }
    }
}
