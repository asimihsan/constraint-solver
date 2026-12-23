// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Predecision evidence emitted at the final proposal-pool boundary.

use crate::{
    LnsLifecycleObserver, RepairCandidates, RepairPoolReport,
    lns::{PredecisionOnlineRuntime, orchestrator::LnsProblem},
};

pub(super) fn record_empty_refined_pool<P>(
    problem: &P,
    pool_report: Option<&RepairPoolReport>,
    runtime: Option<&mut PredecisionOnlineRuntime<'_, P>>,
    observer: &mut dyn LnsLifecycleObserver,
) -> Result<(), crate::LnsRunError>
where
    P: LnsProblem,
{
    if let Some(online_runtime) = runtime {
        online_runtime.proposal_pool(
            problem,
            &[],
            requested_candidate_bound(pool_report).unwrap_or(0),
            observer,
        )?;
    }
    Ok(())
}

pub(super) fn record_final_pool<P>(
    problem: &P,
    candidates: &RepairCandidates,
    pool_report: Option<&RepairPoolReport>,
    runtime: Option<&mut PredecisionOnlineRuntime<'_, P>>,
    observer: &mut dyn LnsLifecycleObserver,
) -> Result<(), crate::LnsRunError>
where
    P: LnsProblem,
{
    if let Some(online_runtime) = runtime {
        let final_candidates = candidates.iter().cloned().collect::<Vec<_>>();
        let final_count = u64::try_from(final_candidates.len())
            .map_err(|_error| crate::PredecisionProviderRequestError::InvalidRequest)?;
        let declared_bound = requested_candidate_bound(pool_report)
            .map_or(final_count, |bound| bound.max(final_count));
        online_runtime.proposal_pool(problem, &final_candidates, declared_bound, observer)?;
    }
    Ok(())
}

fn requested_candidate_bound(pool_report: Option<&RepairPoolReport>) -> Option<u64> {
    let report = pool_report?;
    u64::try_from(report.requested_candidate_count).ok()
}
