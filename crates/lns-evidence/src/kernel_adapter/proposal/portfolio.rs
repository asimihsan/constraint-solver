// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_lns as kernel;

use crate::{
    DistinctPrivateBindingEvidence, EvidenceValue, OperatorSelectionErrorEvidence,
    OperatorSelectionRejectionEvidence, SelectedOperatorEvidence,
};

use super::{Arbitration, OperatorWire, ProjectedProblem};

pub(super) fn operator_rejection<P: ProjectedProblem>(
    value: &kernel::OperatorSelectionRejectionEvidence<Arbitration<P>>,
) -> OperatorWire<P>
where
    Arbitration<P>: EvidenceValue,
{
    OperatorSelectionRejectionEvidence {
        arbitration: value.arbitration.to_evidence(),
        cause: match &value.cause {
            kernel::OperatorSelectionError::RunBindingMismatch { expected, observed } => {
                OperatorSelectionErrorEvidence::RunBindingMismatch {
                    expected: expected.get(),
                    observed: observed.get(),
                }
            }
            kernel::OperatorSelectionError::PortfolioBindingMismatch { expected, observed } => {
                OperatorSelectionErrorEvidence::PortfolioBindingMismatch {
                    expected: expected
                        .iter()
                        .map(|name| name.as_str().to_owned())
                        .collect(),
                    observed: observed
                        .iter()
                        .map(|name| name.as_str().to_owned())
                        .collect(),
                }
            }
            kernel::OperatorSelectionError::MenuBindingMismatch {
                expected, observed, ..
            } => OperatorSelectionErrorEvidence::MenuBindingMismatch {
                expected: expected.get(),
                observed: observed.get(),
                private_binding: DistinctPrivateBindingEvidence::Distinct,
            },
            kernel::OperatorSelectionError::TransactionMismatch { expected, observed } => {
                OperatorSelectionErrorEvidence::TransactionMismatch {
                    expected: expected.get(),
                    observed: observed.get(),
                }
            }
            kernel::OperatorSelectionError::TransactionScopeMismatch {
                expected, observed, ..
            } => OperatorSelectionErrorEvidence::TransactionScopeMismatch {
                expected: expected.get(),
                observed: observed.get(),
                private_binding: DistinctPrivateBindingEvidence::Distinct,
            },
            kernel::OperatorSelectionError::DescriptorMismatch {
                ordinal,
                expected,
                observed,
            } => OperatorSelectionErrorEvidence::DescriptorMismatch {
                ordinal: ordinal.get(),
                expected: expected.as_ref().map(|name| name.as_str().to_owned()),
                observed: observed.as_str().to_owned(),
            },
            kernel::OperatorSelectionError::CapabilityNotIssued {
                ordinal,
                issued_count,
            } => OperatorSelectionErrorEvidence::CapabilityNotIssued {
                ordinal: ordinal.get(),
                issued_count: *issued_count,
            },
        },
        selected: SelectedOperatorEvidence {
            ordinal: value.selected.ordinal().get(),
            operator: value.selected.operator().as_str().to_owned(),
            portfolio: value
                .selected
                .portfolio()
                .iter()
                .map(|name| name.as_str().to_owned())
                .collect(),
            selection_rng: value.selected.selection_rng().cloned(),
        },
    }
}
