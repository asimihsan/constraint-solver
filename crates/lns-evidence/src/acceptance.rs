// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::num::NonZeroUsize;

use constraint_solver_lns::{AcceptancePolicy, acceptance::AcceptancePolicyView};
use serde::{Deserialize, Serialize};

/// Evidence-owned, resource-bounded acceptance policy representation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum AcceptancePolicyEvidence {
    /// Strict improvement only.
    #[default]
    Greedy,
    /// Late acceptance with a bounded history allocation.
    LateAcceptance {
        /// Fitness-array length.
        history: EvidenceHistoryLength,
    },
    /// Diversified late acceptance with a bounded history allocation.
    DiversifiedLateAcceptance {
        /// Fitness-array length.
        history: EvidenceHistoryLength,
    },
}

/// Nonzero evidence history length guarded before kernel conversion.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "usize", into = "usize")]
pub struct EvidenceHistoryLength(NonZeroUsize);

impl EvidenceHistoryLength {
    /// Maximum accepted fitness-array length.
    pub const MAX: usize = 1 << 20;

    /// Returns the validated kernel length.
    #[must_use]
    pub const fn get(self) -> NonZeroUsize {
        self.0
    }
}

/// Why an acceptance history length cannot enter the evidence model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidEvidenceHistoryLength {
    /// Acceptance history lengths are nonzero.
    Zero,
    /// The requested allocation exceeds the evidence resource guard.
    AboveMaximum {
        /// Rejected length.
        value: usize,
        /// Largest accepted length.
        maximum: usize,
    },
}

impl core::fmt::Display for InvalidEvidenceHistoryLength {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Zero => f.write_str("acceptance history must be nonzero"),
            Self::AboveMaximum { value, maximum } => write!(
                f,
                "acceptance history {value} exceeds resource guard {maximum}"
            ),
        }
    }
}

impl std::error::Error for InvalidEvidenceHistoryLength {}

impl TryFrom<usize> for EvidenceHistoryLength {
    type Error = InvalidEvidenceHistoryLength;

    fn try_from(value: usize) -> Result<Self, Self::Error> {
        if value > Self::MAX {
            return Err(InvalidEvidenceHistoryLength::AboveMaximum {
                value,
                maximum: Self::MAX,
            });
        }
        NonZeroUsize::new(value)
            .map(Self)
            .ok_or(InvalidEvidenceHistoryLength::Zero)
    }
}

impl From<EvidenceHistoryLength> for usize {
    fn from(value: EvidenceHistoryLength) -> Self {
        value.0.get()
    }
}

impl AcceptancePolicyEvidence {
    /// Converts validated evidence data into the allocation-bearing kernel policy.
    #[must_use]
    pub const fn to_kernel(self) -> AcceptancePolicy {
        match self {
            Self::Greedy => AcceptancePolicy::greedy(),
            Self::LateAcceptance { history } => AcceptancePolicy::late_acceptance(history.get()),
            Self::DiversifiedLateAcceptance { history } => {
                AcceptancePolicy::diversified_late_acceptance(history.get())
            }
        }
    }
}

impl TryFrom<&AcceptancePolicy> for AcceptancePolicyEvidence {
    type Error = InvalidEvidenceHistoryLength;

    fn try_from(value: &AcceptancePolicy) -> Result<Self, Self::Error> {
        match value.view() {
            AcceptancePolicyView::Greedy => Ok(Self::Greedy),
            AcceptancePolicyView::LateAcceptance { history } => Ok(Self::LateAcceptance {
                history: history.get().try_into()?,
            }),
            AcceptancePolicyView::DiversifiedLateAcceptance { history } => {
                Ok(Self::DiversifiedLateAcceptance {
                    history: history.get().try_into()?,
                })
            }
        }
    }
}
