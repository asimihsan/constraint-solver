// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! An independent destroy-set mechanics reconnaissance.

mod analysis;
mod evidence;
mod exact_set;
mod projection;
mod protocol;
mod render;
mod runner;
mod types;

pub use analysis::classify_mechanics;
pub use evidence::{
    ExhaustionCauseEvidence, ExhaustionIssue, PassCauseEvidence, PassIssue, PassStageEvidence,
    ProposalStopEvidence, ProtocolRejectionEvidence, TerminalFailureEvidence,
    TrialBoundaryEvidence, TrialIssueEvidence, UnavailableActionIssue, UnavailableCauseEvidence,
};
pub use exact_set::{ExactDestroySet, ExactSetError};
pub use protocol::{
    CandidateSetDeclaration, FixtureDeclaration, ProtocolError, ReconnaissanceProtocol,
    checked_in_protocol,
};
pub use render::render_markdown;
pub use runner::run_reconnaissance;
pub use types::{
    AllowedTerminal, CheckedEndpointField, DestroySetId, FamilyPhaseCeiling, FixtureFamily,
    FixtureId, MechanicsDisposition, ProvenanceSource, ReadableState, ReconnaissanceError,
    ReconnaissanceReport, RepairStream, SecondarySignal, SelectedSet, SevenPhaseCeiling,
    TerminalKind, TrialContract, TrialRow, TrialSplit, WorkVector,
};
