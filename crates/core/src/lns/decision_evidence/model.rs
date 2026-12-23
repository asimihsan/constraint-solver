// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public decision-evidence data model.

use serde::{Deserialize, Serialize};

use thiserror::Error;

use super::LnsDecisionEvidenceContextError;
use crate::{EvaluatedScore, StateFingerprint};

/// Schema implemented by [`crate::LnsDecisionStream`].
pub const LNS_DECISION_STREAM_SCHEMA_VERSION: u32 = 20;

use super::lifecycle_model::{DecisionRecordOrdinal, SearchStateVisitIdentity};

#[path = "model/proposal_identity.rs"]
mod proposal_identity;
pub use constraint_solver_model::{
    LnsDecisionExecutionContext, LnsProposalOriginToken, LnsStepDecisionIdentity,
};
pub use proposal_identity::LnsProposalDecisionIdentity;
#[path = "model/step.rs"]
mod step;
pub use step::{LnsStepDecisionEvent, LnsStepDecisionOutcome, OperatorVisitSourceRule};
#[path = "model/events.rs"]
mod events;
pub use events::{
    LnsAppliedStepDisposition, LnsArchiveDecisionEvent, LnsMeasuredProposalEvaluation,
    LnsProposalDecisionEvent, LnsProposalDisposition, LnsStepSelectionReason,
};

impl LnsDecisionStreamError {
    /// The one way to report broken searchable-visit continuity.
    ///
    /// Naming the rule is not optional: the variant has no operand-free form to
    /// fall back to, so a new failure site must classify itself.
    #[must_use]
    pub const fn continuity(reason: VisitContinuityViolation) -> Self {
        Self::InvalidVisitContinuity { reason }
    }
}

/// Which searchable-visit continuity rule was violated.
///
/// This replaces a unit variant that was constructed at 25 sites across seven
/// modules, all reporting the sentence "search-state visit continuity is
/// invalid". A failure said only that SOME continuity rule broke: the reader
/// could not tell an unanchored recorder from a step mismatch from a trajectory
/// that was never opened, and had to bisect the validator to find out which.
///
/// Several of those sites were a single `if` over three or four disjuncts, so
/// even knowing the site did not identify the rule. Each disjunct is now its own
/// variant carrying the values it compared, because a rule name is a
/// classification and a failure needs a diagnosis.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "violation", content = "detail", rename_all = "kebab-case")]
pub enum VisitContinuityViolation {
    /// A transition arrived before any searchable source was established.
    #[error("recorder has no searchable source; run start has not been observed")]
    Unanchored,
    /// No reservation was pending for the visit a commit named.
    #[error("no pending proposal reservation produced visit {visit:?}")]
    NoPendingProposalOrigin {
        /// Visit the commit claimed to complete.
        visit: SearchStateVisitIdentity,
    },
    /// A reservation for the named origin was absent when it was consumed.
    #[error("no reservation exists for proposal origin {origin:?}")]
    ReservationMissing {
        /// Origin whose reservation was expected.
        origin: Box<LnsProposalOriginToken>,
    },
    /// A proposal or application record arrived with no step open.
    #[error("no step decision is open")]
    NoPendingStep,
    /// A step was applied without any proposal having been selected.
    #[error("step {step:?} applied with no selected proposal")]
    NoSelectedProposal {
        /// Step that reached application.
        step: Box<LnsStepDecisionIdentity>,
    },
    /// A record named a step other than the one currently open.
    #[error("record names step {observed:?} while {active:?} is open")]
    StepDiffersFromActiveStep {
        /// Step the record declared.
        observed: Box<LnsStepDecisionIdentity>,
        /// Step the stream currently has open, if any.
        active: Option<Box<LnsStepDecisionIdentity>>,
    },
    /// A proposal record did not continue the per-step proposal ordinal run.
    #[error("proposal ordinal {observed} does not continue from {expected}")]
    ProposalOrdinalDiffers {
        /// Ordinal the record declared.
        observed: u64,
        /// Ordinal the stream expected next.
        expected: u64,
    },
    /// A record's source visit did not match the established searchable state.
    #[error("record sourced from visit {observed:?} but searchable state is {expected:?}")]
    SourceVisitDiffers {
        /// Visit the record declared it was decided against.
        observed: SearchStateVisitIdentity,
        /// Visit the stream had established for that authority.
        expected: SearchStateVisitIdentity,
    },
    /// An application entered from a visit other than its proposal's source.
    #[error(
        "application of {proposal:?} enters from {before:?}, but the proposal was sourced from {recorded:?}"
    )]
    ApplicationSourceDiffersFromProposal {
        /// Proposal being applied.
        proposal: Box<LnsProposalDecisionIdentity>,
        /// Visit the application declared it entered from.
        before: SearchStateVisitIdentity,
        /// Visit the proposal record declared, if the proposal was seen at all.
        recorded: Option<SearchStateVisitIdentity>,
    },
    /// The same proposal was applied twice.
    #[error("proposal {proposal:?} was already applied")]
    ProposalAppliedTwice {
        /// Proposal seen a second time.
        proposal: Box<LnsProposalDecisionIdentity>,
    },
    /// A selected proposal never reached an applied-state transition.
    #[error("selected proposal {proposal:?} was never applied")]
    SelectedProposalNeverApplied {
        /// Proposal that was selected but not applied.
        proposal: Box<LnsProposalDecisionIdentity>,
    },
    /// A trajectory record referenced a trajectory that was never opened.
    #[error("trajectory terminal source visit {visit:?} was never opened")]
    TrajectoryNeverOpened {
        /// Trajectory-terminal source visit the record named.
        visit: SearchStateVisitIdentity,
    },
    /// A best promotion named a causing visit other than the live visit.
    #[error("promotion caused by visit {observed:?} but live visit is {live:?}")]
    PromotionCauseDiffersFromLive {
        /// Visit the promotion credited.
        observed: SearchStateVisitIdentity,
        /// Live visit at that point.
        live: SearchStateVisitIdentity,
    },
    /// A restore attempt ordinal did not continue the recorded sequence.
    #[error("restore attempt ordinal {observed} does not continue from {expected}")]
    RestoreAttemptOrdinalDiffers {
        /// Ordinal the record declared.
        observed: u64,
        /// Ordinal the stream expected next.
        expected: u64,
    },
    /// A non-compensating restore followed a failed restore that was never compensated.
    ///
    /// The rule relates two records, so both are named. Knowing only the failed
    /// ordinal identifies neither the restore that failed nor the one that
    /// should have compensated it, which is the whole question when a run
    /// reaches this state.
    #[error(
        "{observed_kind:?} restore at attempt {observed_attempt} follows uncompensated \
         {failed_kind:?} failure at attempt {failed_attempt}"
    )]
    RestoreFollowsUncompensatedFailure {
        /// Attempt ordinal of the failure still awaiting compensation.
        failed_attempt: u64,
        /// Kind of the restore that failed.
        failed_kind: crate::SearchableRestoreKind,
        /// Attempt ordinal of the restore that arrived instead of a compensation.
        observed_attempt: u64,
        /// Kind of the restore that arrived instead of a compensation.
        observed_kind: crate::SearchableRestoreKind,
    },
    /// A reserved visit did not match the one the transition completed.
    #[error("completed visit {observed:?} does not match reserved {reserved:?}")]
    ReservedVisitDiffers {
        /// Visit the completion named.
        observed: Option<SearchStateVisitIdentity>,
        /// Visit the reservation established.
        reserved: SearchStateVisitIdentity,
    },
    /// A minted visit did not immediately succeed the previous one.
    #[error("minted visit {result:?} does not immediately succeed {last_minted:?}")]
    VisitOrdinalNotConsecutive {
        /// Previously minted visit.
        last_minted: SearchStateVisitIdentity,
        /// Visit the record minted.
        result: SearchStateVisitIdentity,
    },
}

/// A selected proposal that was actually applied.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsAppliedStepEvent {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Searchable state before the selected application.
    pub before_visit: SearchStateVisitIdentity,
    /// Newly established searchable state.
    pub result_visit: SearchStateVisitIdentity,
    /// Owning step decision.
    pub step: LnsStepDecisionIdentity,
    /// Selected proposal.
    pub selected_proposal: LnsProposalDecisionIdentity,
    /// Canonically ordered accepted proposal set considered by selection.
    pub accepted_proposals: Vec<LnsProposalDecisionIdentity>,
    /// Stable selection/tie-break reason.
    pub selection_reason: LnsStepSelectionReason,
    /// State fingerprint before application.
    pub from_fingerprint: Option<StateFingerprint>,
    /// State fingerprint after application.
    pub to_fingerprint: Option<StateFingerprint>,
    /// Current score before application.
    pub current_score_before: EvaluatedScore,
    /// Current score after application.
    pub current_score_after: EvaluatedScore,
    /// Number of speculative steps through this applied step.
    pub applied_trajectory_length: u64,
    /// Scratch or live application authority.
    pub disposition: LnsAppliedStepDisposition,
}

/// Installation of the selected exploration trajectory into live search.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsTrajectoryCommitEvent {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Terminal trajectory-local state installed into live search.
    pub trajectory_terminal_source_visit: SearchStateVisitIdentity,
    /// Solver-owned phase occurrence ordinal.
    pub phase_instance_ordinal: u64,
    /// Ordered speculative steps whose terminal snapshot was installed.
    pub speculative_steps: Vec<LnsStepDecisionIdentity>,
}

/// Authoritative live best-so-far promotion.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsBestPromotionEvent {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Exact live searchable visit whose state caused this promotion.
    pub causing_visit: SearchStateVisitIdentity,
    /// Step whose application caused promotion.
    pub step: LnsStepDecisionIdentity,
    /// Exact causing proposal.
    pub causing_proposal: LnsProposalDecisionIdentity,
    /// Live best score before promotion.
    pub previous_best: EvaluatedScore,
    /// Live best score after promotion.
    pub promoted_best: EvaluatedScore,
}

/// Canonical stream validation failure.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum LnsDecisionStreamError {
    /// A predecision record failed its version, context, or domain binding.
    #[error("invalid predecision event: {source}")]
    InvalidPredecisionEvent {
        /// Typed event-local failure.
        source: super::PredecisionEventValidationError,
    },
    /// Predecision observer ordinals are not strictly monotonic.
    #[error("predecision observer ordinals are not strictly monotonic")]
    InvalidPredecisionObserverOrdinal,
    /// Predecision records do not follow the required append-only join order.
    #[error("predecision event sequence is invalid")]
    InvalidPredecisionSequence,
    /// A predecision record does not join the established run/configuration domain.
    #[error("predecision event join is invalid")]
    InvalidPredecisionJoin,
    /// A stream containing predecision records omitted the run-start/configuration join.
    #[error("predecision stream is missing its configuration join")]
    MissingPredecisionJoin,
    /// Stream schema is stale or unsupported.
    #[error("unsupported decision stream version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the stream.
        actual: u32,
    },
    /// Record ordinals were duplicated, reordered, or gapped.
    #[error("decision-record ordinals are not gap-free in append order")]
    InvalidDecisionRecordOrdinal,
    /// One operator-visit record is intrinsically invalid.
    #[error("invalid operator visit: {source}")]
    InvalidOperatorVisit {
        /// Typed visit-local failure.
        source: super::OperatorVisitValidationError,
    },
    /// An operator visit names a stale or inactive searchable state.
    ///
    /// Carries the rule that rejected it. The three parent kinds establish a
    /// visit's source in three different ways, so a bare "not the active
    /// searchable state" left the reader unable to tell which lifecycle
    /// invariant broke -- and therefore unable to act on the error at all.
    #[error("operator visit source violates {rule:?}")]
    InvalidOperatorVisitSource {
        /// The parent lifecycle rule the visit's source failed.
        rule: OperatorVisitSourceRule,
    },
    /// A pre-LNS operator visit was not immediately joined to one selection transition.
    #[error("pre-LNS operator visit is missing its adjacent selection transition")]
    MissingPreLnsSelectionTransition,
    /// A pre-LNS selection transition is malformed or disagrees with its operator visit.
    #[error("pre-LNS selection transition is invalid")]
    InvalidPreLnsSelectionTransition,
    /// A selector reused, skipped, or fabricated its solver-owned request occurrence.
    #[error("operator selection transcript is not the next exact request occurrence")]
    InvalidOperatorSelectionTranscript,
    /// A proposal omitted its exact producing operator visit.
    #[error("proposal is missing its producing operator visit")]
    MissingProducingOperatorVisit,
    /// A proposal references an operator visit absent from the stream.
    #[error("proposal references a missing producing operator visit")]
    DanglingProducingOperatorVisit,
    /// Proposal step or visit outcome disagrees with its producing visit.
    #[error("proposal does not match its producing operator visit")]
    MismatchedProducingOperatorVisit,
    /// Domain evidence changed between operator visit and proposal identity.
    #[error("proposal domain evidence differs from its producing operator visit")]
    MismatchedDomainEvidence,
    /// Realized proposal count differs from its producing visit declaration.
    #[error("operator visit realized-proposal count does not match proposal records")]
    MismatchedOperatorVisitProposalCount,
    /// Serialized refinement paths or convergence aliases are malformed.
    #[error("proposal-refinement lineage is invalid")]
    InvalidRefinementLineage,
    /// Run-start did not establish run-qualified visit zero.
    #[error("run-start transition does not establish visit zero")]
    InvalidRunStartedVisit,
    /// More than one run-start transition was present.
    #[error("decision stream contains duplicate run-start transitions")]
    DuplicateRunStartedTransition,
    /// Trial rollback presence or source was invalid.
    #[error("trial rollback transition is missing, duplicated, stale, or mismatched")]
    InvalidTrialRollback,
    /// Searchable visit source/result continuity was invalid.
    ///
    /// The reason is carried rather than implied. This was a unit variant
    /// constructed at 26 sites across five modules, all reporting the same
    /// sentence, so a failure said only that SOME continuity rule broke -- the
    /// reader could not tell an unanchored recorder from a step mismatch from
    /// a trajectory that was never opened, and had to bisect the validator to
    /// find out which.
    #[error("search-state visit continuity is invalid: {reason}")]
    InvalidVisitContinuity {
        /// Which continuity rule broke, and against what.
        reason: VisitContinuityViolation,
    },
    /// Restore outcome and result-visit advancement disagreed.
    #[error("searchable restore outcome has invalid visit advancement")]
    InvalidRestoreAdvancement,
    /// Terminal closure was absent.
    #[error("decision stream is missing terminal returned-state closure")]
    MissingTerminalClosure,
    /// Terminal closure did not reference the last searchable visit or was not last.
    #[error("terminal returned-state closure is invalid")]
    InvalidTerminalClosure,
    /// A compatibility constructor had no score-bearing record from which to anchor the run.
    #[error("decision stream is missing the run-start state")]
    MissingRunStartedState,
    /// A searchable visit ordinal could not be reserved without overflow.
    #[error("search-state visit ordinal overflow")]
    VisitIdentityOverflow,
    /// A decision record ordinal could not be appended without overflow.
    #[error("decision-record ordinal overflow")]
    DecisionRecordOrdinalOverflow,
    /// Caller-owned context is invalid.
    #[error(transparent)]
    Context(#[from] LnsDecisionEvidenceContextError),
    /// Two step records share one identity.
    #[error("decision stream contains duplicate step identity")]
    DuplicateIdenticalStep,
    /// Conflicting step payloads share one identity.
    #[error("decision stream contains conflicting records for one step identity")]
    DuplicateConflictingStep,
    /// Two proposal records share one identity.
    #[error("decision stream contains duplicate proposal identity")]
    DuplicateIdenticalProposal,
    /// Conflicting proposal payloads share one identity.
    #[error("decision stream contains conflicting records for one proposal identity")]
    DuplicateConflictingProposal,
    /// A proposal references a missing step.
    #[error("decision stream proposal references a missing step")]
    DanglingProposalStep,
    /// An applied step references a missing proposal.
    #[error("applied step references a missing proposal")]
    DanglingAppliedProposal,
    /// An applied event references a missing step.
    #[error("applied event references a missing step")]
    DanglingAppliedStep,
    /// Multiple applied events reference one step decision.
    #[error("multiple applied events reference one step decision")]
    DuplicateAppliedStep,
    /// Multiple live promotions reference one step decision.
    #[error("multiple live promotions reference one step decision")]
    DuplicateBestPromotion,
    /// A promotion references a missing proposal.
    #[error("best promotion references a missing proposal")]
    DanglingPromotionProposal,
    /// A trajectory commit references a missing speculative step.
    #[error("trajectory commit references a missing speculative step")]
    DanglingTrajectoryStep,
    /// Multiple trajectory commits share one phase occurrence.
    #[error("multiple trajectory commits share one phase occurrence")]
    DuplicateTrajectoryCommit,
    /// An archive action references a missing originating proposal.
    #[error("archive action references a missing originating proposal")]
    DanglingArchiveProposal,
    /// A required solver- or caller-owned identity is empty.
    #[error("decision stream contains an empty required identity")]
    MissingIdentity,
    /// Two archive actions have the same canonical action identity.
    #[error("decision stream contains a duplicate archive action identity")]
    DuplicateArchiveAction,
    /// Accepted proposal identities are unsorted, duplicated, missing, or omit selection.
    #[error("accepted proposal set is not canonical")]
    NoncanonicalAcceptedSet,
    /// Step, promotion, or trajectory occurrence order is invalid.
    #[error("decision identities are not in canonical ordinal order")]
    OutOfOrder,
    /// Phase-instance ordinals are not dense from zero.
    #[error("phase-instance ordinals are not canonical")]
    OutOfOrderPhaseOrdinal,
    /// Proposal ordinals are not dense from zero within a step.
    #[error("proposal ordinals are not canonical")]
    OutOfOrderProposalOrdinal,
    /// Redundant accepted/selected flags disagree with the terminal disposition.
    #[error("proposal accepted/selected flags disagree with its disposition")]
    InconsistentProposalDisposition,
    /// One proposal event is internally inconsistent.
    #[error("invalid proposal decision: {source}")]
    InvalidProposalDecision {
        /// Typed event-local failure.
        source: super::LnsProposalDecisionValidationError,
    },
    /// Proposal objective bindings or attribution disagree with their run contract.
    #[error("invalid proposal objective evidence: {source}")]
    InvalidProposalObjectiveEvidence {
        /// Typed contract/binding/attribution failure.
        source: super::LnsProposalObjectiveValidationError,
    },
    /// An event embeds a step identity different from its owning decision.
    #[error("decision event embeds a mismatched owning step identity")]
    MismatchedOwningStep,
    /// A trajectory commit mixes phases or has non-increasing speculative steps.
    #[error("trajectory commit references a noncanonical speculative step sequence")]
    NoncanonicalTrajectoryCommit,
    /// Caller-owned run/config identity differs inside an event.
    #[error("decision event identity differs from the stream context")]
    ContextIdentityMismatch,
    /// Ordinary/exploration optional identities violate their typed semantics.
    #[error("decision execution identity fields violate ordinary/exploration semantics")]
    InvalidExecutionIdentity,
    /// A score mutation requiring promotion had no recorded proposal authority.
    #[error("best promotion is missing its recorded proposal origin")]
    MissingPromotionOrigin,
    /// Recorded best-promotion authority differs from the selected proposal.
    #[error("best promotion origin does not match the selected proposal")]
    MismatchedPromotionOrigin,
    /// A committed exploration step lacks exactly one selected proposal origin.
    #[error("committed exploration step lacks one exact selected proposal origin")]
    MissingCommittedStepOrigin,
    /// A platform-sized occurrence cannot be represented by canonical u64 identity.
    #[error("decision occurrence ordinal exceeds canonical u64 identity")]
    IdentityIntegerOverflow,
    /// Archive event kind and its two provenance roles disagree.
    #[error("archive action provenance does not match its event-kind contract")]
    InvalidArchiveProvenance,
    /// Trajectory ordinals are not dense within a phase.
    #[error("trajectory ordinals are not dense within an exploration phase")]
    OutOfOrderTrajectoryOrdinal,
    /// Canonical merge left an event without an owning step position.
    #[error("canonical merge left an unconsumed event")]
    UnconsumedEvent,
    /// A purported origin matched more than one proposal decision.
    #[error("proposal-origin evidence is ambiguous")]
    AmbiguousProposalOrigin,
}
