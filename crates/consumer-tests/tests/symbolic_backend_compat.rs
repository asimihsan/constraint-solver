// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can
// obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Downstream compile fixture for the eager symbolic backend contract.

use constraint_solver_core::{
    SymbolicDomainProofBackend, SymbolicProofBackendError, SymbolicProofCheckpoint,
    SymbolicProofRunDisposition, ValidatedSymbolicCpRequest,
};

struct EagerOnlyBackend;

impl SymbolicDomainProofBackend for EagerOnlyBackend {
    fn backend_identity(&self) -> &'static str {
        "consumer-eager-only/v1"
    }

    fn run_symbolic_proof(
        &self,
        _request: &ValidatedSymbolicCpRequest,
        _checkpoint: Option<&SymbolicProofCheckpoint>,
        _work_limit: u64,
    ) -> Result<SymbolicProofRunDisposition, SymbolicProofBackendError> {
        Err(SymbolicProofBackendError::Unsupported {
            message: "compile fixture".to_owned(),
        })
    }
}

#[test]
fn eager_backend_implementers_do_not_need_the_streaming_subtrait() {
    fn assert_eager_backend<T: SymbolicDomainProofBackend>() {}

    assert_eager_backend::<EagerOnlyBackend>();
}
