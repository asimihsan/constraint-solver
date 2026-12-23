// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License,
// v. 2.0. If a copy of the MPL was not distributed with this file, You can
// obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Grouped candidate-selection repair integration modules.

#[path = "candidate_selection_repair_assembly.rs"]
mod assembly;
#[path = "candidate_repair_assembly.rs"]
mod candidate_repair_assembly;
#[path = "candidate_selection_repair_pruning.rs"]
mod pruning;
#[path = "candidate_selection_repair_tuple_costs.rs"]
mod tuple_costs;
