// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Inline manifest fixtures for CLI benchmark integration tests.

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "Integration test support modules expose fixture helpers only to their parent test crate."
)]

pub(crate) const fn duplicate_manifest() -> &'static str {
    r#"
manifest_schema = "constraint-solver-benchmark-manifest/v1"
manifest_version = 1

[[cases]]
case_id = "duplicate"
family = "tiny-cp"
instance_id = "one"
fixture_id = "fixture::one"
backend = "small"
seed = 0
seed_control = "scripted-deterministic"
checker = "pending:checker"
expected_status = "unknown"
timeout_ms = 1000
budget = "iterations:1"
bench_tier = "quick"
coverage_status = "staged_not_coverage"
coverage_role = ["staging"]
baseline_tags = ["smoke"]
runnable = false
blocked_on = "test"

[[cases]]
case_id = "duplicate"
family = "tiny-cp"
instance_id = "two"
fixture_id = "fixture::two"
backend = "small"
seed = 0
seed_control = "scripted-deterministic"
checker = "pending:checker"
expected_status = "unknown"
timeout_ms = 1000
budget = "iterations:1"
bench_tier = "quick"
coverage_status = "staged_not_coverage"
coverage_role = ["staging"]
baseline_tags = ["smoke"]
runnable = false
blocked_on = "test"
"#
}

pub(crate) const fn unchecked_manifest() -> &'static str {
    r#"
manifest_schema = "constraint-solver-benchmark-manifest/v1"
manifest_version = 1

[[cases]]
case_id = "unchecked"
family = "tiny-cp"
instance_id = "one"
fixture_id = "fixture::one"
backend = "small"
seed = 0
seed_control = "scripted-deterministic"
checker = "pending:checker"
expected_status = "unknown"
timeout_ms = 1000
budget = "iterations:1"
bench_tier = "quick"
coverage_status = "runnable_unchecked"
coverage_role = ["correctness"]
baseline_tags = ["smoke"]
runnable = true
"#
}

pub(crate) const fn checked_claim_manifest() -> &'static str {
    r#"
manifest_schema = "constraint-solver-benchmark-manifest/v1"
manifest_version = 1

[[cases]]
case_id = "checked-claim"
family = "tiny-cp"
instance_id = "one"
fixture_id = "fixture::one"
backend = "small"
seed = 0
seed_control = "scripted-deterministic"
checker = "real-checker-label"
oracle_id = "real-oracle-label"
proof_id = "real-proof-label"
expected_status = "optimal"
timeout_ms = 1000
budget = "iterations:1"
bench_tier = "quick"
coverage_status = "runnable_checked"
coverage_role = ["correctness", "optimality"]
baseline_tags = ["smoke"]
runnable = true
"#
}

pub(crate) const fn wrong_objective_manifest() -> &'static str {
    r#"
manifest_schema = "constraint-solver-benchmark-manifest/v1"
manifest_version = 1

[[cases]]
case_id = "wrong-objective"
family = "finite-domain-cp"
instance_id = "tiny-basics"
fixture_id = "quick:cp:tiny-basics"
backend = "small-finite-domain"
seed = 0
seed_control = "scripted-deterministic"
checker = "quick:cp-assignment-checker"
proof_id = "quick:small-exhaustive-cp"
expected_status = "optimal"
expected_objective = 1
objective_sense = "minimize"
timeout_ms = 1000
budget = "assignments:9"
bench_tier = "quick"
coverage_status = "runnable_checked"
coverage_role = ["correctness", "optimality"]
baseline_tags = ["smoke"]
runnable = true
"#
}

pub(crate) const fn quick_timeout_manifest() -> &'static str {
    r#"
manifest_schema = "constraint-solver-benchmark-manifest/v1"
manifest_version = 1

[[cases]]
case_id = "quick-timeout"
family = "tiny-cp"
instance_id = "one"
fixture_id = "fixture::one"
backend = "small"
seed = 0
seed_control = "scripted-deterministic"
checker = "pending:checker"
expected_status = "unknown"
timeout_ms = 1000
budget = "iterations:1"
bench_tier = "quick"
coverage_status = "expected_timeout"
coverage_role = ["efficiency"]
baseline_tags = ["smoke"]
runnable = false
"#
}
