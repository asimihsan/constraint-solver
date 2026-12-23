// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::super::menu::test_support::{Corruption, reject};
use super::*;

fn declaration(names: &[&str]) -> DeclaredPortfolio<TestProblem> {
    DeclaredPortfolio::new(names.iter().map(|name| OperatorDescriptor::new(*name)))
        .expect("test declaration is valid")
}

#[test]
fn every_private_binding_mismatch_branch_fails_closed() {
    let declared = declaration(&["first", "second"]);
    let alternative = declaration(&["first", "foreign"]);

    assert!(matches!(
        reject(&declared, &alternative, Corruption::Run),
        OperatorSelectionError::RunBindingMismatch { expected, observed }
            if expected == crate::RunOrdinal::new(4)
                && observed == crate::RunOrdinal::new(5)
    ));
    assert!(matches!(
        reject(&declared, &alternative, Corruption::Portfolio),
        OperatorSelectionError::PortfolioBindingMismatch { .. }
    ));
    assert!(matches!(
        reject(&declared, &alternative, Corruption::Menu),
        OperatorSelectionError::MenuBindingMismatch {
            private_binding: DistinctPrivateBinding,
            ..
        }
    ));
    assert!(matches!(
        reject(&declared, &alternative, Corruption::Transaction),
        OperatorSelectionError::TransactionMismatch { expected, observed }
            if expected == crate::TransactionOrdinal::new(7)
                && observed == crate::TransactionOrdinal::new(8)
    ));
    assert!(matches!(
        reject(&declared, &alternative, Corruption::TransactionScope),
        OperatorSelectionError::TransactionScopeMismatch {
            private_binding: DistinctPrivateBinding,
            ..
        }
    ));
    assert!(matches!(
        reject(&declared, &alternative, Corruption::Descriptor),
        OperatorSelectionError::DescriptorMismatch { .. }
    ));
    assert!(matches!(
        reject(&declared, &alternative, Corruption::CapabilityNotIssued),
        OperatorSelectionError::CapabilityNotIssued {
            ordinal: OperatorOrdinal(0),
            issued_count: 0,
        }
    ));
}

#[test]
fn distinct_private_binding_fact_survives_equal_readable_ordinals() {
    let declared = declaration(&["first"]);
    let alternative = declaration(&["foreign"]);
    let cause = reject(&declared, &alternative, Corruption::Menu);
    assert_eq!(
        cause,
        OperatorSelectionError::MenuBindingMismatch {
            expected: crate::TransactionOrdinal::new(7),
            observed: crate::TransactionOrdinal::new(7),
            private_binding: DistinctPrivateBinding,
        }
    );
}
