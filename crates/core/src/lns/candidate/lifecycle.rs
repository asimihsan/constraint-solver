// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-scoped lifecycle identity projection.

use crate::{EvaluatedScore, LnsLifecycleIdentity, StateFingerprint, repair::RepairCandidate};

use crate::lns::outcome::IterationContext;

pub(super) fn identity(
    context: &IterationContext,
    candidate: &RepairCandidate,
    pre_fingerprint: Option<StateFingerprint>,
    post_fingerprint: Option<StateFingerprint>,
    pre_score: EvaluatedScore,
    post_score: EvaluatedScore,
) -> LnsLifecycleIdentity {
    LnsLifecycleIdentity {
        exploration_restore: None,
        iteration: Some(context.iteration),
        neighborhood: Some(context.neighborhood.clone()),
        operator_id: context.neighborhood.selected_operator_id().cloned(),
        candidate_id: Some(candidate.id.clone()),
        assignment_fingerprint: Some(candidate.assignment_fingerprint.clone()),
        pre_fingerprint,
        post_fingerprint,
        pre_score,
        post_score,
    }
}
