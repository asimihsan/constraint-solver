// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator-selection configuration errors.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{LnsOperatorActionValidationError, LnsOperatorId};

use super::dirichlet_sampler::DirichletSamplerError;

/// Typed validation error for an LNS operator portfolio.
#[derive(Clone, Debug, Error, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum OperatorSelectionConfigError {
    /// A complete action identity is malformed.
    #[error(transparent)]
    InvalidAction {
        /// Typed intrinsic action-identity failure.
        #[from]
        source: LnsOperatorActionValidationError,
    },
    /// Two portfolio slots used the same action ID.
    #[error("duplicate LNS operator action ID: {action_id}")]
    DuplicateActionId {
        /// Duplicate stable action ID.
        action_id: LnsOperatorId,
    },
    /// UCB retains arm state exclusively through ledger summaries.
    #[error("UCB requires the ledger-summary reward source; got {configured:?}")]
    UcbRequiresLedgerSummary {
        /// Rejected reward-update source.
        configured: super::reward_source::OperatorRewardUpdateSource,
    },
    /// `dirichlet-ts/v1` credits per-class posterior counts on the
    /// immediate-per-outcome feedback path (like segmented-roulette).
    #[error("dirichlet-ts requires the immediate-feedback reward source; got {configured:?}")]
    DirichletTsRequiresImmediateFeedback {
        /// Rejected reward-update source.
        configured: super::reward_source::OperatorRewardUpdateSource,
    },
}

/// Typed failure raised by a selection policy while choosing an arm.
///
/// This is the policy-neutral channel surfaced through selection results and
/// transcripts; each concrete policy contributes its own typed variant so a
/// future policy (for example Thompson sampling) extends this enum instead of
/// widening result types again.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum OperatorSelectionPolicyError {
    /// Deterministic UCB scoring failed checked arithmetic.
    #[error("UCB selection arithmetic failed: {error}")]
    UcbArithmetic {
        /// Typed checked-arithmetic failure.
        error: UcbArithmeticError,
    },
    /// The `dirichlet-ts/v1` sampler failed while drawing a decision.
    ///
    /// A `SamplerExhausted` (polar or gamma) at selection is fail-closed and
    /// surfaces here as a typed error, never a silent fallback sample.
    #[error("Dirichlet Thompson-sampling selection failed: {error}")]
    DirichletSampler {
        /// Typed fixed-point sampler failure.
        error: DirichletSamplerError,
    },
}

impl From<UcbArithmeticError> for OperatorSelectionPolicyError {
    fn from(error: UcbArithmeticError) -> Self {
        Self::UcbArithmetic { error }
    }
}

impl From<DirichletSamplerError> for OperatorSelectionPolicyError {
    fn from(error: DirichletSamplerError) -> Self {
        Self::DirichletSampler { error }
    }
}

/// Typed checked-arithmetic failure inside `integer-ucb-log2/v1` scoring.
///
/// These are surfaced, never saturated: a saturated score would silently
/// reorder selection instead of failing loudly.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum UcbArithmeticError {
    /// An arm with zero retained pulls was scored instead of cold-started.
    #[error("UCB scoring requires at least one retained pull for the arm")]
    ZeroArmPulls,
    /// The empirical-mean product or division overflowed checked `i64` range.
    #[error("UCB empirical-mean arithmetic overflowed checked i64 range")]
    MeanOverflow,
    /// The eligible-arm pull total overflowed checked `u64` range.
    #[error("UCB total-pulls accumulation overflowed checked u64 range")]
    TotalPullsOverflow,
    /// The exploration term overflowed checked `u64`/`i64` range.
    #[error("UCB exploration arithmetic overflowed checked integer range")]
    ExplorationOverflow,
    /// The final `mean_q + exploration_q` sum overflowed checked `i64` range.
    #[error("UCB score sum overflowed checked i64 range")]
    ScoreOverflow,
}

/// Fail-closed schema mismatch when hydrating versioned UCB arm state.
///
/// Deserialized arm state must match the selector's decay configuration
/// exactly: silently reinterpreting statistics across schemes would fabricate
/// discounted evidence or drop it.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum UcbArmStateVersionError {
    /// `ucb-arm-state/v1` state cannot enter a decay-enabled (v2) selector.
    #[error("ucb-arm-state/v1 cannot hydrate a decay-enabled selector")]
    V1IntoDecayEnabled,
    /// `ucb-arm-state/v2` state cannot enter a decay-disabled (v1) selector.
    #[error("ucb-arm-state/v2 cannot hydrate a decay-disabled selector")]
    V2IntoDecayDisabled,
}
