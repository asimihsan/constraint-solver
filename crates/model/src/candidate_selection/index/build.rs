// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Construction helpers for the validated candidate-selection index.

use std::collections::BTreeSet;

use crate::DenseJoin;

use super::super::{
    CandidateRef, CandidateSelectionReferenceUse, CandidateSelectionValidationCause,
    CandidateSelectionValidationError,
};
use super::types::{CandidateKey, ItemKey};
use super::{CandidateSelectionIndex, IndexedItem};

impl CandidateSelectionIndex {
    pub(super) fn add_items(&mut self) -> Result<(), CandidateSelectionValidationError> {
        for (item_index, item) in self.problem.items.iter().enumerate() {
            let item_key = ItemKey::new(item_index)?;
            if self
                .item_by_id
                .insert(item.id.to_string(), item_key)
                .is_some()
            {
                return Err(CandidateSelectionValidationError::from_cause(
                    CandidateSelectionValidationCause::DuplicateItem {
                        item: item.id.clone(),
                    },
                ));
            }
            if item.candidates.is_empty() {
                return Err(CandidateSelectionValidationError::from_cause(
                    CandidateSelectionValidationCause::EmptyCandidates {
                        item: item.id.clone(),
                    },
                ));
            }
            let mut scoped_ids = BTreeSet::new();
            let mut candidate_keys = Vec::with_capacity(item.candidates.len());
            for (candidate_index, candidate) in item.candidates.iter().enumerate() {
                if !scoped_ids.insert(candidate.id.as_str()) {
                    return Err(CandidateSelectionValidationError::from_cause(
                        CandidateSelectionValidationCause::DuplicateCandidate {
                            item: item.id.clone(),
                            candidate: candidate.id.clone(),
                        },
                    ));
                }
                let global_candidate_index = self.candidate_by_ref.len();
                let candidate_key =
                    CandidateKey::new(item_key, candidate_index, global_candidate_index)?;
                self.candidate_by_ref.insert(
                    (item.id.to_string(), candidate.id.to_string()),
                    candidate_key,
                );
                self.unary_contributions.push(0);
                candidate_keys.push(candidate_key);
            }
            self.items.push(IndexedItem {
                key: item_key,
                canonical_candidates: {
                    let mut canonical = candidate_keys.clone();
                    canonical.sort_by(|left, right| {
                        self.candidate_id(*left).cmp(self.candidate_id(*right))
                    });
                    canonical
                },
                candidates: candidate_keys,
            });
        }
        Ok(())
    }

    pub(super) fn add_conflicts(&mut self) -> Result<(), CandidateSelectionValidationError> {
        for conflict in &self.problem.conflicts {
            let left = self.checked_candidate_key(&conflict.left, |missing| {
                (CandidateSelectionReferenceUse::Conflict, missing)
            })?;
            let right = self.checked_candidate_key(&conflict.right, |missing| {
                (CandidateSelectionReferenceUse::Conflict, missing)
            })?;
            if left.item() != right.item() {
                self.components
                    .join(DenseJoin::new(
                        left.item().ordinal(),
                        right.item().ordinal(),
                    ))
                    .map_err(|cause| {
                        CandidateSelectionValidationError::from_cause(
                            CandidateSelectionValidationCause::DenseComponents(cause),
                        )
                    })?;
            }
            self.conflicts
                .push(super::IndexedCandidateConflict::new(left, right));
        }
        Ok(())
    }

    pub(super) fn checked_candidate_key(
        &self,
        reference: &CandidateRef,
        message: impl FnOnce(CandidateRef) -> (CandidateSelectionReferenceUse, CandidateRef),
    ) -> Result<CandidateKey, CandidateSelectionValidationError> {
        self.candidate_key(reference).ok_or_else(|| {
            let (reference_use, missing) = message(reference.clone());
            CandidateSelectionValidationError::from_cause(
                CandidateSelectionValidationCause::MissingCandidate {
                    reference_use,
                    item: missing.item,
                    candidate: missing.candidate,
                },
            )
        })
    }
}
