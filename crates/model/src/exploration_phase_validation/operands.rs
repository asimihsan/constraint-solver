// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Operands that must establish a contradiction before becoming a cause.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::{LnsExplorationPhaseDecision, ProbePresence, wire};

/// Declares checked operands without a parallel cause or serialization schema.
macro_rules! checked_operands {
    (
        $(#[$doc:meta])*
        $checked:ident($raw:ident) { $($(#[$decode:meta])* $field:ident: $ty:ty),+ $(,)? }
        if $condition:expr;
        $display:literal $(, $display_field:ident)*;
    ) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct $raw {
            $($(#[$decode])* $field: $ty),+
        }

        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
        #[serde(transparent)]
        pub struct $checked($raw);

        impl fmt::Display for $checked {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, $display $(, self.0.$display_field)*)
            }
        }

        impl std::error::Error for $checked {}

        impl $checked {
            /// Returns checked operands when these values establish the cause.
            #[must_use]
            pub fn new($($field: $ty),+) -> Option<Self> {
                if $condition {
                    Some(Self($raw { $($field),+ }))
                } else {
                    None
                }
            }

            $(
                #[doc = concat!("Returns the retained `", stringify!($field), "` operand.")]
                #[must_use]
                pub const fn $field(&self) -> $ty {
                    self.0.$field
                }
            )+
        }

        impl<'de> Deserialize<'de> for $checked {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                let $raw { $($field),+ } = wire::map(deserializer)?;
                Self::new($($field),+).ok_or_else(|| {
                    serde::de::Error::custom(concat!(
                        "contradictory operands for ", stringify!($checked)
                    ))
                })
            }
        }
    };
}

checked_operands! {
    /// A required probe was absent for this decision.
    EmptyProbeDecision(EmptyProbeOperands) { #[serde(deserialize_with = "wire::decision")] decision: LnsExplorationPhaseDecision }
    if decision.probe_presence() == ProbePresence::Required;
    "phase decision {:?} requires at least one probe", decision;
}

checked_operands! {
    /// Probe evidence was present for a decision that forbids it.
    UnexpectedProbeDecision(UnexpectedProbeOperands) { #[serde(deserialize_with = "wire::decision")] decision: LnsExplorationPhaseDecision }
    if decision.probe_presence() == ProbePresence::Forbidden;
    "phase decision {:?} cannot carry probe evidence", decision;
}

checked_operands! {
    /// Actual and expected probe indices differ.
    ProbeIndexMismatch(ProbeIndexOperands) { expected: u64, actual: u64 }
    if actual != expected;
    "probe index {} is not canonical; expected {}", actual, expected;
}

checked_operands! {
    /// Actual and expected step indices differ within a probe.
    StepIndexMismatch(StepIndexOperands) { probe_index: u64, expected: u64, actual: u64 }
    if actual != expected;
    "probe {} step index {} is not canonical; expected {}", probe_index, actual, expected;
}

checked_operands! {
    /// The attempt index is at or beyond the configured attempt count.
    AttemptOutsideCoverage(AttemptOperands) {
        probe_index: u64, step_index: u64, attempt_index: u32, configured: u32,
    }
    if attempt_index >= configured;
    "probe {} step {} attempt {} is outside {} configured attempts",
    probe_index, step_index, attempt_index, configured;
}

checked_operands! {
    /// The recorded attempt count differs from the number of evaluations.
    CandidateCountMismatch(CandidateCountOperands) {
        probe_index: u64, step_index: u64, count: u64, evaluations: u64,
    }
    if count != evaluations;
    "probe {} step {} candidate count {} disagrees with evaluations {}",
    probe_index, step_index, count, evaluations;
}

checked_operands! {
    /// A candidate rank is invalid for its position in a step.
    ///
    /// The retained previous rank is zero for both a missing predecessor and
    /// an actual predecessor of rank zero. The operands can only rule out an
    /// increasing rank after a nonzero predecessor.
    InvalidCandidateRank(CandidateRankOperands) {
        probe_index: u64, step_index: u64, previous: u64, actual: u64,
    }
    if previous == 0 || invalid_rank(Some(previous), actual);
    "probe {} step {} candidate rank {} is invalid after recorded rank {}",
    probe_index, step_index, actual, previous;
}

impl InvalidCandidateRank {
    /// Checks a complete rank observation before encoding its retained operands.
    #[must_use]
    pub fn from_observation(
        probe_index: u64,
        step_index: u64,
        previous: Option<u64>,
        actual: u64,
    ) -> Option<Self> {
        invalid_rank(previous, actual)
            .then(|| Self::new(probe_index, step_index, previous.unwrap_or(0), actual))
            .flatten()
    }
}

fn invalid_rank(previous: Option<u64>, actual: u64) -> bool {
    previous.map_or(actual != 0, |rank| actual <= rank)
}
