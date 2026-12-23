// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark manifest schema and validation.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "The private CLI benchmark module shares typed manifest DTOs across parser, runner, and tests."
)]

use std::collections::BTreeSet;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use toml::Value;

use super::replay::ReplayPoolOptions;

const MANIFEST_SCHEMA: &str = "constraint-solver-benchmark-manifest/v1";
const MANIFEST_VERSION: u16 = 1;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BenchmarkManifest {
    pub(crate) manifest_schema: String,
    pub(crate) manifest_version: u16,
    pub(crate) cases: Vec<BenchmarkCase>,
}

impl BenchmarkManifest {
    pub(crate) fn cases_for_tier(&self, tier: BenchTier) -> impl Iterator<Item = &BenchmarkCase> {
        self.cases
            .iter()
            .filter(move |case| case.bench_tier == tier)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.manifest_schema != MANIFEST_SCHEMA {
            return Err(format!(
                "manifest_schema must be {MANIFEST_SCHEMA:?}, got {:?}",
                self.manifest_schema
            ));
        }
        if self.manifest_version != MANIFEST_VERSION {
            return Err(format!(
                "manifest_version must be {MANIFEST_VERSION}, got {}",
                self.manifest_version
            ));
        }
        if self.cases.is_empty() {
            return Err("manifest must contain at least one case".to_owned());
        }

        let mut seen = BTreeSet::new();
        for case in &self.cases {
            case.validate()?;
            if !seen.insert(case.case_id.clone()) {
                return Err(format!("duplicate benchmark case_id: {}", case.case_id));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BenchmarkCase {
    pub(crate) case_id: String,
    pub(crate) family: String,
    pub(crate) instance_id: String,
    #[serde(default)]
    pub(crate) model_path: Option<String>,
    #[serde(default)]
    pub(crate) fixture_id: Option<String>,
    #[serde(default)]
    pub(crate) inline_fixture: Option<Value>,
    #[serde(default)]
    pub(crate) data_path: Option<String>,
    pub(crate) candidate_pool: Option<ReplayPoolOptions>,
    pub(crate) backend: String,
    #[serde(default)]
    pub(crate) backend_config: Option<String>,
    pub(crate) seed: u64,
    pub(crate) seed_control: SeedControl,
    pub(crate) checker: String,
    #[serde(default)]
    pub(crate) oracle_id: Option<String>,
    #[serde(default)]
    pub(crate) proof_id: Option<String>,
    pub(crate) expected_status: ExpectedStatus,
    #[serde(default)]
    pub(crate) expected_objective: Option<i64>,
    #[serde(default)]
    pub(crate) expected_bound: Option<i64>,
    #[serde(default)]
    pub(crate) expected_gap: Option<i64>,
    #[serde(default)]
    pub(crate) objective_sense: Option<ObjectiveSense>,
    pub(crate) timeout_ms: u64,
    pub(crate) budget: String,
    pub(crate) bench_tier: BenchTier,
    #[serde(default)]
    pub(crate) quality_tier: Option<String>,
    pub(crate) coverage_status: CoverageStatus,
    pub(crate) coverage_role: Vec<CoverageRole>,
    pub(crate) baseline_tags: Vec<String>,
    #[serde(default)]
    pub(crate) public_suite: Option<String>,
    pub(crate) runnable: bool,
    #[serde(default)]
    pub(crate) blocked_on: Option<String>,
    #[serde(default)]
    pub(crate) skip_reason: Option<String>,
}

impl BenchmarkCase {
    pub(crate) fn candidate_replay_path(&self) -> Option<&str> {
        match self.family.as_str() {
            "candidate-selection" => self.data_path.as_deref(),
            _ => None,
        }
    }

    fn validate(&self) -> Result<(), String> {
        for (field, value) in [
            ("case_id", self.case_id.as_str()),
            ("family", self.family.as_str()),
            ("instance_id", self.instance_id.as_str()),
            ("backend", self.backend.as_str()),
            ("checker", self.checker.as_str()),
            ("budget", self.budget.as_str()),
        ] {
            require_non_empty(field, value)?;
        }
        let replay_case = self.candidate_replay_path().is_some() || self.candidate_pool.is_some();
        if replay_case {
            let data_path = self
                .data_path
                .as_deref()
                .ok_or_else(|| format!("{} candidate_pool requires data_path", self.case_id))?;
            super::replay::validate_case(self, data_path).map_err(|error| error.to_string())?;
        }
        if !replay_case
            && self.model_path.is_none()
            && self.fixture_id.is_none()
            && self.inline_fixture.is_none()
        {
            return Err(format!(
                "{} must provide model_path, fixture_id, or inline_fixture",
                self.case_id
            ));
        }
        if self.timeout_ms == 0 {
            return Err(format!("{} timeout_ms must be positive", self.case_id));
        }
        BenchmarkBudgetRecord::from_manifest_label(&self.budget)?;
        if self.coverage_role.is_empty() {
            return Err(format!("{} coverage_role must not be empty", self.case_id));
        }
        if self.baseline_tags.is_empty() {
            return Err(format!("{} baseline_tags must not be empty", self.case_id));
        }
        self.validate_coverage_policy()
    }

    fn validate_coverage_policy(&self) -> Result<(), String> {
        match self.coverage_status {
            CoverageStatus::RunnableChecked => {
                if !self.runnable {
                    return Err(format!(
                        "{} runnable_checked rows must set runnable = true",
                        self.case_id
                    ));
                }
                if self.checker.starts_with("pending:") {
                    return Err(format!(
                        "{} runnable_checked rows must name a real checker",
                        self.case_id
                    ));
                }
            }
            CoverageStatus::RunnableUnchecked => {
                if !self.runnable {
                    return Err(format!(
                        "{} runnable_unchecked rows must set runnable = true",
                        self.case_id
                    ));
                }
            }
            CoverageStatus::StagedNotCoverage | CoverageStatus::ImporterUnavailable => {
                if self.runnable {
                    return Err(format!(
                        "{} non-coverage staged rows must set runnable = false",
                        self.case_id
                    ));
                }
                if self.blocked_on.is_none() {
                    return Err(format!(
                        "{} staged rows must explain blocked_on",
                        self.case_id
                    ));
                }
            }
            CoverageStatus::Skipped => {
                if self.skip_reason.is_none() {
                    return Err(format!(
                        "{} skipped rows must explain skip_reason",
                        self.case_id
                    ));
                }
            }
            CoverageStatus::ExpectedFailure
            | CoverageStatus::ExpectedTimeout
            | CoverageStatus::Unsupported => {}
        }
        Ok(())
    }
}

fn require_non_empty(field: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum BenchTier {
    Quick,
    Large,
}

impl BenchTier {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Large => "large",
        }
    }

    pub(crate) const fn run_tier(self) -> constraint_solver_core::RunTier {
        match self {
            Self::Quick => constraint_solver_core::RunTier::Quick,
            Self::Large => constraint_solver_core::RunTier::Large,
        }
    }
}

impl FromStr for BenchTier {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "quick" => Ok(Self::Quick),
            "large" => Ok(Self::Large),
            _unknown => Err(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum SeedControl {
    SolverControlled,
    ScriptedDeterministic,
    BackendInternal,
    MetadataOnly,
}

impl SeedControl {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::SolverControlled => "solver-controlled",
            Self::ScriptedDeterministic => "scripted-deterministic",
            Self::BackendInternal => "backend-internal",
            Self::MetadataOnly => "metadata-only",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ExpectedStatus {
    Satisfiable,
    Optimal,
    Infeasible,
    Unsupported,
    Unknown,
}

impl ExpectedStatus {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Satisfiable => "satisfiable",
            Self::Optimal => "optimal",
            Self::Infeasible => "infeasible",
            Self::Unsupported => "unsupported",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ObjectiveSense {
    Minimize,
    Maximize,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum BenchmarkBudgetRecord {
    Assignments { limit: u64 },
    SearchCycles { limit: u64 },
    Iterations { limit: u64 },
    Repairs { limit: u64 },
    SupportPreflight,
    ReportOnly,
    Unbounded,
}

impl BenchmarkBudgetRecord {
    pub(crate) fn from_manifest_label(label: &str) -> Result<Self, String> {
        match label {
            "support-preflight" => Ok(Self::SupportPreflight),
            "report-only" => Ok(Self::ReportOnly),
            "unbounded" => Ok(Self::Unbounded),
            other => Self::from_counted_label(other),
        }
    }

    fn from_counted_label(label: &str) -> Result<Self, String> {
        let Some((kind, raw_limit)) = label.split_once(':') else {
            return Err(format!("unsupported benchmark budget label: {label}"));
        };
        let limit = parse_budget_limit(label, raw_limit)?;
        match kind {
            "assignments" => Ok(Self::Assignments { limit }),
            "search-cycles" => Ok(Self::SearchCycles { limit }),
            "iterations" => Ok(Self::Iterations { limit }),
            "repairs" => Ok(Self::Repairs { limit }),
            _unknown => Err(format!("unsupported benchmark budget label: {label}")),
        }
    }
}

fn parse_budget_limit(label: &str, raw_limit: &str) -> Result<u64, String> {
    let limit = raw_limit
        .parse::<u64>()
        .map_err(|error| format!("invalid benchmark budget label {label}: {error}"))?;
    if limit == 0 {
        return Err(format!("benchmark budget label {label} must be positive"));
    }
    Ok(limit)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CoverageStatus {
    RunnableChecked,
    RunnableUnchecked,
    ExpectedFailure,
    ExpectedTimeout,
    Unsupported,
    ImporterUnavailable,
    Skipped,
    StagedNotCoverage,
}

impl CoverageStatus {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::RunnableChecked => "runnable_checked",
            Self::RunnableUnchecked => "runnable_unchecked",
            Self::ExpectedFailure => "expected_failure",
            Self::ExpectedTimeout => "expected_timeout",
            Self::Unsupported => "unsupported",
            Self::ImporterUnavailable => "importer_unavailable",
            Self::Skipped => "skipped",
            Self::StagedNotCoverage => "staged_not_coverage",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum CoverageRole {
    Correctness,
    Optimality,
    Efficiency,
    Usefulness,
    Robustness,
    DxPressure,
    Staging,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_case_ids() {
        let manifest: BenchmarkManifest = toml::from_str(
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
"#,
        )
        .expect("fixture manifest should parse");

        let error = manifest
            .validate()
            .expect_err("duplicate case IDs should fail validation");
        assert!(error.contains("duplicate benchmark case_id"));
    }
}
