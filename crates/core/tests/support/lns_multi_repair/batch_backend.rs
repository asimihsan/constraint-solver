// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::CandidateSpec;
use constraint_solver_core::{
    RepairBatch, RepairBatchBackend, RepairCandidates, RepairCapabilities, RepairSubproblem,
};

#[derive(Clone, Debug)]
pub struct BatchBackend {
    batches: Vec<(&'static str, Vec<CandidateSpec>)>,
}

impl BatchBackend {
    pub const fn new(batches: Vec<(&'static str, Vec<CandidateSpec>)>) -> Self {
        Self { batches }
    }
}

impl RepairBatchBackend for BatchBackend {
    fn batch_backend_name(&self) -> &'static str {
        "multi-repair-batch"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities {
            finite_domain_variables: true,
            evidence: true,
            ..RepairCapabilities::default()
        }
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        let Some(specs) = self
            .batches
            .iter()
            .find(|(name, _specs)| *name == subproblem.name.as_str())
            .map(|(_name, specs)| specs)
        else {
            panic!("test backend must have a batch for the selected neighborhood");
        };
        let mut candidates = specs.iter().cloned().map(CandidateSpec::candidate);
        let Some(first) = candidates.next() else {
            panic!("test batches always include at least one candidate");
        };
        RepairBatch::repaired(
            subproblem,
            RepairCandidates::new(first, candidates.collect()),
        )
    }
}
