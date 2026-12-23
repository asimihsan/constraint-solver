// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed LNS operator portfolio selection.

#[path = "operator_selection/dirichlet_fx.rs"]
mod dirichlet_fx;
#[path = "operator_selection/dirichlet_prior.rs"]
mod dirichlet_prior;
#[path = "operator_selection/dirichlet_prior_table.rs"]
mod dirichlet_prior_table;
#[path = "operator_selection/dirichlet_sampler.rs"]
mod dirichlet_sampler;
#[path = "operator_selection/dirichlet_selection.rs"]
mod dirichlet_selection;
#[path = "operator_selection/dirichlet_ts.rs"]
mod dirichlet_ts;
#[path = "operator_selection/error.rs"]
mod error;
#[path = "operator_selection/exploration.rs"]
mod exploration;
#[path = "operator_selection/model.rs"]
mod model;
#[path = "operator_selection/policy.rs"]
mod policy;
#[path = "operator_selection/policy_capability.rs"]
mod policy_capability;
#[path = "operator_selection/proposal_bound.rs"]
mod proposal_bound;
#[path = "operator_selection/reward_source.rs"]
mod reward_source;
#[path = "operator_selection/segment.rs"]
mod segment;
#[path = "operator_selection/selector.rs"]
mod selector;
#[path = "operator_selection/slot.rs"]
mod slot;
#[path = "operator_selection/transcript.rs"]
mod transcript;
#[path = "operator_selection/ucb.rs"]
mod ucb;
#[path = "operator_selection/ucb_decay.rs"]
mod ucb_decay;
#[path = "operator_selection/ucb_discounted.rs"]
mod ucb_discounted;
#[path = "operator_selection/weights.rs"]
mod weights;

pub use dirichlet_prior::{
    DirichletClassPriors, DirichletPriorError, MAX_PRIOR_MILLI_COUNTS, PRIOR_MILLI_PER_COUNT,
};
pub use dirichlet_prior_table::DirichletPriorTable;
pub use dirichlet_sampler::{
    DIRICHLET_TS_SCHEME_LABEL_V1, DirichletSampler, DirichletSamplerError, GammaDraw,
    MAX_ATTEMPTS_MT, MAX_ATTEMPTS_POLAR, NormalCacheState,
};
pub use dirichlet_selection::{
    DirichletArmSample, DirichletClassParam, DirichletDecisionEvidence, DirichletSelection,
    sample_and_select,
};
pub use dirichlet_ts::{
    DEFAULT_DIRICHLET_TS_COLD_START_MIN_PULLS, DIRICHLET_TS_CLASS_COUNT, DIRICHLET_TS_CLASSES,
    DirichletDecayContext, DirichletTsConfig, DiscountedDirichletArmState,
};
pub use error::{
    OperatorSelectionConfigError, OperatorSelectionPolicyError, UcbArithmeticError,
    UcbArmStateVersionError,
};
pub use exploration::OperatorSelectionExplorationConfig;
pub use model::{
    DestroyOperatorKind, LnsOperatorAction, LnsOperatorActionValidationError, OperatorEligibility,
    OperatorIneligibilityReason, OperatorSelectionEvidence, OperatorSelectionRecord,
};
pub use policy::{
    OperatorSelectionDebugMode, OperatorSelectionPolicy, OperatorSelectionPolicyConfig,
    OperatorSelectionPolicyKind, SegmentedRouletteConfig,
};
pub use proposal_bound::{
    ProposalBoundArithmeticOperation, ProposalBoundProjection, ProposalBoundProjectionEvidence,
    ProposalBoundProjectionRecord, ProposalBoundProjectionWireError, ProposalRealizationBound,
    ProposalRealizationBoundError,
};
pub use reward_source::{OperatorRewardSummaryObservation, OperatorRewardUpdateSource};
pub use segment::{OperatorRewardReaction, OperatorSegmentEvidence};
pub use selector::LnsOperatorSelector;
pub use slot::OperatorSelectionSlot;
pub use transcript::SelectedNeighborhoodReceipt;
pub use transcript::{
    NeighborhoodSelectionAttempt, NeighborhoodSelectionAttemptOutcome,
    OperatorSelectionAttemptOutcomeDraft, OperatorSelectionAttemptRecord,
    OperatorSelectionAttemptResult, OperatorSelectionSweepResult, OperatorSelectionTranscript,
    OperatorSelectionTranscriptError, PendingNeighborhoodOperatorVisit,
};
pub use ucb::{
    DEFAULT_UCB_COEFFICIENT_PPM, DEFAULT_UCB_COLD_START_MIN_PULLS, UCB_SCALE_Q,
    UCB_SCHEME_LABEL_V1, UCB_SCHEME_LABEL_V2, UcbArmEvidence, UcbArmState, UcbConfig, UcbScore,
};
pub use ucb_decay::{
    HALF_Q32 as UCB_DECAY_HALF_Q32, ONE_Q32 as UCB_COUNT_SCALE_Q32, decay_signed_q32,
    decay_unsigned_q32, gamma_q32_for_half_life, pow_q32,
};
pub use ucb_discounted::{
    DiscountedUcbArmEvidence, DiscountedUcbArmState, UcbDecayContext, UcbEpsilonFloorEvidence,
    VersionedUcbArmState,
};
