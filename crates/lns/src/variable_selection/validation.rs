// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Private validation strategies for state-bound variable selection.

use crate::{DestroySize, VariableId};

use super::{LegalMembership, LegalVariables};

const INDEXED_VALIDATION_MINIMUM: usize = 33;
const INDEXED_VALIDATION_MAX_DENSITY_RATIO: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DomainSlot {
    Illegal,
    Legal(usize),
    Selected(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DomainPosition {
    variable: VariableId,
    position: usize,
}

impl DomainPosition {
    pub(super) const fn variable(self) -> VariableId {
        self.variable
    }

    pub(super) const fn position(self) -> usize {
        self.position
    }
}

pub(super) enum DomainValidation<'workspace> {
    Scan,
    Indexed(&'workspace mut [DomainSlot]),
    Sorted(&'workspace [DomainPosition]),
}

impl DomainValidation<'_> {
    pub(super) fn legal_variables<'view>(
        &'view self,
        ids: &'view [VariableId],
    ) -> LegalVariables<'view> {
        let membership = match self {
            Self::Scan => LegalMembership::Scan,
            Self::Indexed(slots) => LegalMembership::Indexed(slots),
            Self::Sorted(sorted) => LegalMembership::Sorted(sorted),
        };
        LegalVariables { ids, membership }
    }
}

pub(super) fn validate_domain<'workspace>(
    legal: &[VariableId],
    bound: usize,
    domain_slots: &'workspace mut Vec<DomainSlot>,
    sorted_legal: &'workspace mut Vec<DomainPosition>,
) -> DomainValidation<'workspace> {
    let maximum_indexed_bound = legal
        .len()
        .saturating_mul(INDEXED_VALIDATION_MAX_DENSITY_RATIO);
    if legal.len() < INDEXED_VALIDATION_MINIMUM {
        for (position, variable) in legal.iter().enumerate() {
            assert_in_bound(*variable, position, bound, "legal-variable domain");
            assert!(
                !legal[..position].contains(variable),
                "legal-variable domain repeats variable id {} at position {}",
                variable.0,
                position
            );
        }
        return DomainValidation::Scan;
    }
    if bound > maximum_indexed_bound {
        for (position, variable) in legal.iter().enumerate() {
            assert_in_bound(*variable, position, bound, "legal-variable domain");
        }
        sorted_legal.extend(
            legal
                .iter()
                .copied()
                .enumerate()
                .map(|(position, variable)| DomainPosition { variable, position }),
        );
        sorted_legal.sort_unstable_by_key(|entry| entry.variable);
        for pair in sorted_legal.array_windows::<2>() {
            assert!(
                pair[0].variable != pair[1].variable,
                "legal-variable domain repeats variable id {}",
                pair[0].variable.0
            );
        }
        return DomainValidation::Sorted(sorted_legal);
    }
    domain_slots.resize(bound, DomainSlot::Illegal);
    for (position, variable) in legal.iter().enumerate() {
        let maybe_slot = variable.slot_within(bound);
        assert!(
            maybe_slot.is_some(),
            "legal-variable domain at position {} has variable id {} outside state length {}",
            position,
            variable.0,
            bound
        );
        if let Some(slot) = maybe_slot {
            assert!(
                domain_slots[slot] == DomainSlot::Illegal,
                "legal-variable domain repeats variable id {} at position {}",
                variable.0,
                position
            );
            domain_slots[slot] = DomainSlot::Legal(position);
        }
    }
    DomainValidation::Indexed(domain_slots)
}

pub(super) fn validate_selected(
    selected: &[VariableId],
    legal: &[VariableId],
    validation: &mut DomainValidation<'_>,
    sorted_selected: &mut Vec<VariableId>,
    bound: usize,
    destroy: DestroySize,
) {
    let maximum = destroy.get().min(legal.len());
    assert!(
        selected.len() <= maximum,
        "selector selected {} variables, maximum is {} for destroy {} and state length {}",
        selected.len(),
        maximum,
        destroy.get(),
        bound
    );
    if matches!(validation, DomainValidation::Sorted(_)) {
        sorted_selected.extend_from_slice(selected);
        sorted_selected.sort_unstable();
        for pair in sorted_selected.array_windows::<2>() {
            assert!(
                pair[0] != pair[1],
                "selector output repeats variable id {}",
                pair[0].0
            );
        }
    }
    for (position, variable) in selected.iter().enumerate() {
        let maybe_slot = assert_in_bound(*variable, position, bound, "selector output");
        if let Some(slot) = maybe_slot {
            match validation {
                DomainValidation::Indexed(domain_slots) => {
                    assert!(
                        !matches!(domain_slots[slot], DomainSlot::Illegal),
                        "selector output at position {} has variable id {} outside the legal-variable domain",
                        position,
                        variable.0
                    );
                    assert!(
                        !matches!(domain_slots[slot], DomainSlot::Selected(_)),
                        "selector output repeats variable id {} at position {}",
                        variable.0,
                        position
                    );
                    if let DomainSlot::Legal(legal_position) = domain_slots[slot] {
                        domain_slots[slot] = DomainSlot::Selected(legal_position);
                    }
                }
                DomainValidation::Scan => {
                    let legal_view = validation.legal_variables(legal);
                    assert!(
                        legal_view.contains(variable),
                        "selector output at position {} has variable id {} outside the legal-variable domain",
                        position,
                        variable.0
                    );
                    assert!(
                        !selected[..position].contains(variable),
                        "selector output repeats variable id {} at position {}",
                        variable.0,
                        position
                    );
                }
                DomainValidation::Sorted(_) => {
                    let legal_view = validation.legal_variables(legal);
                    assert!(
                        legal_view.contains(variable),
                        "selector output at position {} has variable id {} outside the legal-variable domain",
                        position,
                        variable.0
                    );
                }
            }
        }
    }
}

fn assert_in_bound(
    variable: VariableId,
    position: usize,
    bound: usize,
    source: &str,
) -> Option<usize> {
    let maybe_slot = variable.slot_within(bound);
    assert!(
        maybe_slot.is_some(),
        "{} at position {} has variable id {} outside state length {}",
        source,
        position,
        variable.0,
        bound
    );
    maybe_slot
}
