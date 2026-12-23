// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![expect(
    clippy::expect_used,
    clippy::redundant_pub_crate,
    reason = "sampled authority fixture fails loudly and exposes one parent helper"
)]

use std::num::NonZeroUsize;

use constraint_solver_core::{
    AllocatedRepairBudget, CpSolveBudget, Neighborhood, NeighborhoodCandidate,
    NeighborhoodCandidateFeatures, NeighborhoodFeatureBatch, NeighborhoodSamplingDecision,
    RankedNeighborhoodCandidate, RecentNeighborhoodOutcomes, RepairMode, RepairPoolOptions,
    SelectedRepairNeighborhood, SelectedRepairQueue, SelectorId,
};

pub(super) fn sampled_neighborhood_with_pool(width: usize) -> Neighborhood {
    let neighborhood = Neighborhood::new("sampled", vec!["entity:focus".into()]);
    let candidate =
        NeighborhoodCandidate::new("sample:one", "destroy:sampled", neighborhood.clone())
            .with_repair_pool(RepairPoolOptions::up_to(
                NonZeroUsize::new(width).expect("sampled width is nonzero"),
            ));
    let features =
        NeighborhoodFeatureBatch::new(vec![NeighborhoodCandidateFeatures::from_candidate(
            &candidate,
            &SelectorId::from("sampled-child"),
            RecentNeighborhoodOutcomes::default(),
        )]);
    let ranked = RankedNeighborhoodCandidate {
        sample_id: "sample:one".into(),
        candidate_index: 0,
        score: 0,
        rank: 0,
        reasons: Vec::new(),
    };
    let queue = SelectedRepairQueue {
        selections: vec![SelectedRepairNeighborhood {
            sample_id: "sample:one".into(),
            allocation: AllocatedRepairBudget::new(
                RepairMode::Feasibility,
                CpSolveBudget::unbounded(),
                candidate.repair_pool,
            ),
        }],
    };
    neighborhood.with_sampling_decision(
        NeighborhoodSamplingDecision::new(&features, vec![ranked], &queue)
            .expect("selected sampling decision"),
    )
}
