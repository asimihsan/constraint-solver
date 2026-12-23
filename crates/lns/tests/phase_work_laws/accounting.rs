// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Laws for the shared exact phase-accounting helper.

use constraint_solver_lns::work::{PhaseAllowanceExceeded, checked_phase_allowance};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Allowance {
    first: u64,
    later: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Used {
    first: u64,
    later: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Remaining {
    first: u64,
    later: u64,
}

#[test]
fn checks_every_named_component_and_retains_originals() {
    let allowance = Allowance {
        first: 17,
        later: 3,
    };
    let used = Used {
        first: 5,
        later: 11,
    };
    let error = checked_phase_allowance(&allowance, &used, || {
        Some(Remaining {
            first: allowance.first.checked_sub(used.first)?,
            later: allowance.later.checked_sub(used.later)?,
        })
    })
    .expect_err("the later component must reject independently");

    assert_eq!(
        error,
        PhaseAllowanceExceeded {
            allowance: Allowance {
                first: 17,
                later: 3,
            },
            used: Used {
                first: 5,
                later: 11
            },
        }
    );
}

#[test]
fn failed_mapping_invokes_once_and_retains_exact_operands() {
    let allowance = Allowance {
        first: 17,
        later: 3,
    };
    let used = Used {
        first: 5,
        later: 11,
    };
    let calls = Cell::new(0_usize);
    let error = checked_phase_allowance(&allowance, &used, || {
        calls.set(calls.get() + 1_usize);
        None::<Remaining>
    })
    .expect_err("the builder deliberately reports a failed subtraction");

    assert_eq!(calls.get(), 1_usize);
    assert_eq!(error.allowance, allowance);
    assert_eq!(error.used, used);
}

#[test]
fn successful_mapping_returns_the_explicit_remaining_shape() {
    let allowance = Allowance {
        first: 17,
        later: 13,
    };
    let used = Used {
        first: 5,
        later: 11,
    };
    let remaining = checked_phase_allowance(&allowance, &used, || {
        Some(Remaining {
            first: allowance.first.checked_sub(used.first)?,
            later: allowance.later.checked_sub(used.later)?,
        })
    })
    .expect("both explicitly named components fit");

    assert_eq!(
        remaining,
        Remaining {
            first: 12,
            later: 2
        }
    );
}

#[derive(Debug)]
struct CloneTracked(Rc<Cell<usize>>);

impl Clone for CloneTracked {
    fn clone(&self) -> Self {
        self.0.set(self.0.get() + 1);
        Self(Rc::clone(&self.0))
    }
}

#[test]
fn successful_mapping_does_not_clone_operands() {
    let allowance_clones = Rc::new(Cell::new(0));
    let used_clones = Rc::new(Cell::new(0));
    let allowance = CloneTracked(Rc::clone(&allowance_clones));
    let used = CloneTracked(Rc::clone(&used_clones));

    checked_phase_allowance(&allowance, &used, || Some(()))
        .expect("the explicit remaining value succeeds");

    assert_eq!(allowance_clones.get(), 0);
    assert_eq!(used_clones.get(), 0);
}
