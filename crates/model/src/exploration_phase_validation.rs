// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Portable phase decisions and structural validation causes.

use std::fmt;

mod operands;
mod wire;

use serde::{Deserialize, Serialize};

pub use wire::PhaseCauseOperands;

pub use operands::{
    AttemptOutsideCoverage, CandidateCountMismatch, EmptyProbeDecision, InvalidCandidateRank,
    ProbeIndexMismatch, StepIndexMismatch, UnexpectedProbeDecision,
};

/// Terminal decision for one exploration phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsExplorationPhaseDecision {
    /// One probe sequence was committed to the live run.
    CommittedProbe,
    /// The selector did not provide a sweep at the phase root.
    UnsupportedSelector,
    /// The phase restored its root after a selector could not sweep a viable prefix.
    UnsupportedContinuation,
    /// The domain did not provide a root snapshot.
    SnapshotUnavailable,
    /// The domain did not provide a root fingerprint.
    FingerprintUnavailable,
    /// Restoring the root or committed probe snapshot failed.
    RestoreFailed,
    /// The selector sweep produced no eligible root probes.
    NoEligibleProbes,
    /// Probes were evaluated, but none produced an accepted sequence.
    NoAcceptedProbe,
    /// Trials improved the speculative state, but none had a restorable snapshot.
    NoRestorableAcceptedProbe,
}

/// Phase-local probe presence required by a terminal decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProbePresence {
    Required,
    Forbidden,
    Either,
}

impl LnsExplorationPhaseDecision {
    const fn probe_presence(self) -> ProbePresence {
        match self {
            Self::CommittedProbe
            | Self::NoAcceptedProbe
            | Self::NoRestorableAcceptedProbe
            | Self::UnsupportedContinuation => ProbePresence::Required,
            Self::UnsupportedSelector
            | Self::SnapshotUnavailable
            | Self::FingerprintUnavailable
            | Self::NoEligibleProbes => ProbePresence::Forbidden,
            Self::RestoreFailed => ProbePresence::Either,
        }
    }
}

// Both Serde and the public cause use this single declaration of the cases.
// The derived decoder stays private behind the named, string-tagged map boundary.
macro_rules! phase_causes {
    (
        $(#[$enum_doc:meta])*
        pub enum $cause:ident {
            $(
                $(#[$variant_attr:meta])*
                $variant:ident($operands:ty) => (
                    $binding:pat, $message:literal $(, $argument:expr)* $(,)?
                ),
            )+
        }
    ) => {
        $(#[$enum_doc])*
        #[derive(Clone, Debug, Eq, PartialEq, Serialize)]
        #[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
        pub enum $cause {
            $($(#[$variant_attr])* $variant($operands),)+
        }

        impl fmt::Display for $cause {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    $(
                        Self::$variant($binding) => write!(f, $message $(, $argument)*),
                    )+
                }
            }
        }

        impl std::error::Error for $cause {}

        impl<'de> Deserialize<'de> for $cause {
            fn deserialize<D: serde::Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                #[derive(Deserialize)]
                #[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
                enum CauseFields {
                    $($variant($operands),)+
                }

                Ok(match wire::cause_map(deserializer)? {
                    $(CauseFields::$variant(operands) => Self::$variant(operands),)+
                })
            }
        }
    };
}

phase_causes! {
    /// Structural validation failures for one exploration phase report.
    ///
    /// The evidence requires a named cause and named operands. It proves only
    /// relations decidable from the carried operands. Report constraints such
    /// as the configured maximum depth and the bounds on checked step positions
    /// established by prior probe validation are outside this wire check.
    ///
    /// Validation is intentionally phase-local: it checks the evidence shape and
    /// terminal decision produced by one phase, but does not prove score arithmetic,
    /// fingerprint lineage, mandatory singleton coverage, or ordering across phases.
    pub enum LnsExplorationPhaseValidationError {
        /// A decision that requires evidence was emitted without probes.
        EmptyProbes(PhaseCauseOperands<EmptyProbeDecision>) => (operands, "{}", operands),
        /// A decision that terminates before probing carried probe evidence.
        UnexpectedProbes(PhaseCauseOperands<UnexpectedProbeDecision>) => (operands, "{}", operands),
        /// Probe indices must be the canonical contiguous phase-local sequence.
        ProbeIndexOrder(PhaseCauseOperands<ProbeIndexMismatch>) => (operands, "{}", operands),
        /// Step indices must be the canonical contiguous sequence within a probe.
        StepIndexOrder(PhaseCauseOperands<StepIndexMismatch>) => (operands, "{}", operands),
        /// Sequence depth or shape violates structural limits.
        ///
        /// Equal nonzero lengths can exceed the report's configured maximum, which
        /// is not part of this cause.
        SequenceShape(PhaseCauseOperands<ProbeSequenceShape>) => (
            operands,
            "probe {} sequence depth/key/step counts violate the phase limits",
            operands.get().probe_index,
        ),
        /// A sequence key does not identify its corresponding step.
        AttemptIdentity(PhaseCauseOperands<ProbeStepPosition>) => (
            operands,
            "probe {} step {} identity does not match its sequence key",
            operands.get().probe_index,
            operands.get().step_index,
        ),
        /// An attempt index exceeds the configured phase coverage.
        AttemptOutOfRange(PhaseCauseOperands<AttemptOutsideCoverage>) => (operands, "{}", operands),
        /// The probe's terminal attempt differs from its final step.
        TerminalAttemptMismatch(PhaseCauseOperands<ProbePosition>) => (
            operands,
            "probe {} terminal attempt does not match its final step",
            operands.get().probe_index,
        ),
        /// Candidate count disagrees with retained candidate evaluations.
        CandidateCountMismatch(PhaseCauseOperands<CandidateCountMismatch>) => (operands, "{}", operands),
        /// Repair status and retained candidate evidence must describe the same outcome.
        RepairStatusCandidateMismatch(PhaseCauseOperands<ProbeStepPosition>) => (
            operands,
            "probe {} step {} repair status and candidate evidence disagree",
            operands.get().probe_index,
            operands.get().step_index,
        ),
        /// Candidate evaluation identity must agree with its solver-owned origin token.
        CandidateOriginIdentityMismatch(PhaseCauseOperands<CandidatePosition>) => (
            operands,
            "probe {} step {} candidate origin identity is inconsistent",
            operands.get().probe_index,
            operands.get().step_index,
        ),
        /// Candidate selection flags and the selected candidate identity disagree.
        CandidateSelectionMismatch(PhaseCauseOperands<ProbeStepPosition>) => (
            operands,
            "probe {} step {} candidate selection is inconsistent",
            operands.get().probe_index,
            operands.get().step_index,
        ),
        /// Candidate evaluations must retain deterministic backend-rank order.
        CandidateRankOrder(PhaseCauseOperands<InvalidCandidateRank>) => (operands, "{}", operands),
        /// Candidate IDs must be unique within one evaluated repair pool.
        DuplicateCandidateId(PhaseCauseOperands<CandidatePosition>) => (
            operands,
            "probe {} step {} repeats candidate {}",
            operands.get().probe_index,
            operands.get().step_index,
            operands.get().candidate_id,
        ),
        /// Assignment fingerprints must be unique within one evaluated repair pool.
        DuplicateAssignmentFingerprint(PhaseCauseOperands<AssignmentPosition>) => (
            operands,
            "probe {} step {} repeats assignment fingerprint {}",
            operands.get().probe_index,
            operands.get().step_index,
            operands.get().assignment_fingerprint,
        ),
        /// A representative candidate reference must resolve within its step.
        RepresentativeCandidateMissing(PhaseCauseOperands<CandidatePosition>) => (
            operands,
            "probe {} step {} representative candidate is missing",
            operands.get().probe_index,
            operands.get().step_index,
        ),
        /// An accepted selection and its representative must identify the same candidate.
        SelectedRepresentativeMismatch(PhaseCauseOperands<ProbeStepPosition>) => (
            operands,
            "probe {} step {} selected and representative candidates disagree",
            operands.get().probe_index,
            operands.get().step_index,
        ),
        /// A selected candidate must be viable and not stale.
        SelectedCandidateNotViable(PhaseCauseOperands<CandidatePosition>) => (
            operands,
            "probe {} step {} selected candidate is not viable",
            operands.get().probe_index,
            operands.get().step_index,
        ),
        /// The probe outcome does not match the terminal step outcome.
        OutcomeMismatch(PhaseCauseOperands<ProbePosition>) => (
            operands,
            "probe {} terminal outcome is inconsistent with its final step",
            operands.get().probe_index,
        ),
        /// A probe is marked committed without the committed outcome, or vice versa.
        CommittedProbeMismatch(PhaseCauseOperands<ProbePosition>) => (
            operands,
            "probe {} committed flag and outcome disagree",
            operands.get().probe_index,
        ),
        /// Committed and no-continuation probes must contain an accepted prefix.
        TerminalAcceptanceMismatch(PhaseCauseOperands<ProbePosition>) => (
            operands,
            "probe {} terminal decision requires an accepted prefix",
            operands.get().probe_index,
        ),
        /// The phase selected probe index is out of range.
        SelectedProbeOutOfRange(PhaseCauseOperands<SelectedProbePosition>) => (
            operands,
            "selected probe index {} is out of range",
            operands.get().index,
        ),
        /// The phase decision and committed probe set disagree.
        DecisionMismatch(PhaseCauseOperands<PhaseDecisionMismatchOperands>) => (
            _,
            "phase decision and committed probe set are inconsistent"
        ),
    }
}

/// An observed probe position in the phase report.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbePosition {
    /// Probe index reported by the phase.
    pub probe_index: u64,
}

/// A position within a probe sequence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeStepPosition {
    /// Probe index reported by the phase.
    pub probe_index: u64,
    /// Step index established before this failure.
    pub step_index: u64,
}

/// Observed sequence depth and key and report lengths.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeSequenceShape {
    /// Probe index reported by the phase.
    pub probe_index: u64,
    /// Sequence depth claimed by the probe.
    pub sequence_depth: u64,
    /// Number of steps in the sequence key.
    pub key_steps: u64,
    /// Number of reported steps.
    pub report_steps: u64,
}

/// A candidate identified within a probe sequence step.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CandidatePosition {
    /// Probe index reported by the phase.
    pub probe_index: u64,
    /// Step index established before this failure.
    pub step_index: u64,
    /// Candidate implicated by the validation failure.
    pub candidate_id: crate::RepairCandidateId,
}

/// An assignment identified within a probe sequence step.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssignmentPosition {
    /// Probe index reported by the phase.
    pub probe_index: u64,
    /// Step index established before this failure.
    pub step_index: u64,
    /// Repeated assignment fingerprint.
    pub assignment_fingerprint: crate::RepairAssignmentFingerprint,
}

/// Selected probe position reported by the phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectedProbePosition {
    /// Observed index of the selected probe.
    pub index: u64,
}

/// The decision inconsistency has no independently retained operands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhaseDecisionMismatchOperands;
