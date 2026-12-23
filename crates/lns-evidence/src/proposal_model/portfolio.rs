// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![expect(missing_docs, reason = "wire fields mirror typed kernel operands")]

use constraint_solver_lns::RngEvidence;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectedOperatorEvidence {
    pub ordinal: u32,
    pub operator: String,
    pub portfolio: Vec<String>,
    pub selection_rng: Option<RngEvidence>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum OperatorSelectionErrorEvidence {
    RunBindingMismatch {
        expected: u64,
        observed: u64,
    },
    PortfolioBindingMismatch {
        expected: Vec<String>,
        observed: Vec<String>,
    },
    MenuBindingMismatch {
        expected: u64,
        observed: u64,
        private_binding: DistinctPrivateBindingEvidence,
    },
    TransactionMismatch {
        expected: u64,
        observed: u64,
    },
    TransactionScopeMismatch {
        expected: u64,
        observed: u64,
        private_binding: DistinctPrivateBindingEvidence,
    },
    DescriptorMismatch {
        ordinal: u32,
        expected: Option<String>,
        observed: String,
    },
    CapabilityNotIssued {
        ordinal: u32,
        issued_count: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DistinctPrivateBindingEvidence {
    Distinct,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionCompositionEvidence<A, M, C> {
    pub arbitration: A,
    pub member: M,
    pub cause: C,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperatorSelectionRejectionEvidence<A, C> {
    pub arbitration: A,
    pub cause: C,
    pub selected: SelectedOperatorEvidence,
}
