// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pumpkin-backed implementation of the portable finite-domain CP API.

mod candidate_selection;
mod capabilities;
mod exact;
mod exact_encoding;
mod exact_report;
mod exact_translate;
mod objective_fit;
mod runtime;
mod symbolic_domain_proof;

const BACKEND_NAME: &str = "pumpkin";
const MAX_SPARSE_DOMAIN_SPAN: i64 = 0x0001_0000;

pub use candidate_selection::PumpkinCandidateSelectionBackend;
pub use exact::PumpkinBackend;
pub use symbolic_domain_proof::PumpkinSymbolicDomainProofBackend;
