// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Checked-in scheduling headroom protocol and its structural validation boundary.

use std::collections::{BTreeMap, BTreeSet};

use constraint_solver_example_lns_employee_scheduling::{Bounds, ScheduleGeneratorSpec};
use serde::{Deserialize, Serialize};

use super::types::{
    GroupId, GroupKey, InstanceId, LineageId, RootId, Split, StreamRole, StreamSpec,
};

const VERSION: &str = "scheduling-headroom-study-v1";
const CHECKED_IN: &str = include_str!("../../benchmarks/scheduling-headroom-study-v1.toml");

pub(super) fn probe_family_spec() -> ScheduleGeneratorSpec {
    ScheduleGeneratorSpec {
        employees: Bounds { min: 3, max: 8 },
        horizon_days: Bounds { min: 8, max: 14 },
        coverage_minimum: Bounds { min: 0, max: 1 },
        availability_per_mille: Bounds { min: 500, max: 900 },
        preference_per_mille: Bounds { min: 150, max: 500 },
        max_consecutive_workdays: Bounds { min: 2, max: 5 },
        forbidden_succession_per_mille: 350,
        training_lineages: 3,
        validation_lineages: 1,
        test_lineages: 1,
        training_sizes: vec![1, 2],
        validation_sizes: vec![4],
        test_sizes: vec![5],
        held_out_sizes: vec![6, 8],
    }
}

/// Whole-instance lineage declaration. Trace rows never define a split.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LineageSpec {
    /// Readable lineage identity.
    pub id: LineageId,
    /// Whole-instance split assignment.
    pub split: Split,
    /// Number of generated instances in this lineage.
    pub instances: usize,
    /// Held-out size labels reserved for validation or test.
    pub held_out_sizes: Vec<u32>,
}

/// One frozen root/exact-k group in a generated instance.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroupSpec {
    /// Lineage owning this group.
    pub lineage: LineageId,
    /// Whole-instance identity.
    pub instance: InstanceId,
    /// Numeric generator lineage used to realize the instance.
    pub family_lineage: u32,
    /// Numeric generator size used to realize the instance.
    pub family_size: u32,
    /// Readable root and k-group identity.
    pub group: GroupId,
    /// Readable isolated root identity.
    pub root: RootId,
    /// Dense legal scheduling-cell domain size.
    pub legal_domain_size: usize,
    /// Exact destroy cardinality.
    pub exact_k: usize,
    /// Strict upper bound used by the independent feasibility-first loss.
    pub objective_upper_bound: u64,
}

impl GroupSpec {
    /// Returns the complete row key prefix for this group.
    #[must_use]
    pub fn key(&self) -> GroupKey {
        GroupKey {
            lineage: self.lineage.clone(),
            instance: self.instance.clone(),
            group: self.group.clone(),
        }
    }
}

/// Validated protocol for the scheduling headroom study.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct HeadroomProtocol {
    version: String,
    sets_per_group: usize,
    selection_streams: Vec<StreamSpec>,
    confirmation_streams: Vec<StreamSpec>,
    analysis_stream: StreamSpec,
    lineages: Vec<LineageSpec>,
    groups: Vec<GroupSpec>,
    minimum_improvement_basis_points: i64,
    minimum_group_fraction_percent: u8,
    bootstrap_resamples: usize,
    bootstrap_lower_percentile: u8,
}

impl HeadroomProtocol {
    /// Readable protocol version.
    /// Number of distinct exact-k sets required per group.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Streams used only to rank candidate sets.
    #[must_use]
    pub const fn sets_per_group(&self) -> usize {
        self.sets_per_group
    }

    /// Untouched streams used only for confirmation.
    #[must_use]
    pub fn selection_streams(&self) -> &[StreamSpec] {
        &self.selection_streams
    }

    /// Dedicated deterministic bootstrap stream.
    #[must_use]
    pub fn confirmation_streams(&self) -> &[StreamSpec] {
        &self.confirmation_streams
    }

    /// Whole-instance split declarations.
    #[must_use]
    pub fn analysis_stream(&self) -> &StreamSpec {
        &self.analysis_stream
    }

    /// Frozen training root and exact-k groups.
    #[must_use]
    pub fn lineages(&self) -> &[LineageSpec] {
        &self.lineages
    }

    /// Minimum confirmed regret improvement in basis points.
    #[must_use]
    pub fn groups(&self) -> &[GroupSpec] {
        &self.groups
    }

    /// Minimum percentage of groups that must meet the improvement threshold.
    #[must_use]
    pub const fn minimum_improvement_basis_points(&self) -> i64 {
        self.minimum_improvement_basis_points
    }

    /// Minimum percentage of training groups that must improve.
    #[must_use]
    pub const fn minimum_group_fraction_percent(&self) -> u8 {
        self.minimum_group_fraction_percent
    }

    /// Number of deterministic group-paired bootstrap resamples.
    #[must_use]
    pub const fn bootstrap_resamples(&self) -> usize {
        self.bootstrap_resamples
    }

    /// One-sided bootstrap percentile used as the lower bound.
    #[must_use]
    pub const fn bootstrap_lower_percentile(&self) -> u8 {
        self.bootstrap_lower_percentile
    }

    /// Number of rows required when every set uses every selection and confirmation stream.
    #[must_use]
    pub fn expected_rows(&self) -> usize {
        self.groups
            .len()
            .saturating_mul(self.sets_per_group)
            .saturating_mul(self.selection_streams.len() + self.confirmation_streams.len())
    }

    /// Finds a group by its complete readable key.
    #[must_use]
    pub fn group(&self, key: &GroupKey) -> Option<&GroupSpec> {
        self.groups.iter().find(|group| group.key() == *key)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProtocol {
    version: String,
    sets_per_group: usize,
    streams: Vec<StreamSpec>,
    analysis_stream: StreamSpec,
    lineages: Vec<LineageSpec>,
    groups: Vec<GroupSpec>,
    minimum_improvement_basis_points: i64,
    minimum_group_fraction_percent: u8,
    bootstrap_resamples: usize,
    bootstrap_lower_percentile: u8,
}

/// Direct protocol validation failure, carrying the failed operand.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ProtocolError {
    /// TOML could not be decoded.
    #[error("Scheduling headroom protocol TOML is invalid: {0}")]
    Decode(String),
    /// A checked structural requirement is false.
    #[error("Scheduling headroom protocol structure is invalid: {0}")]
    Invalid(String),
}

/// Reads and validates the checked-in protocol.
pub fn checked_in_protocol() -> Result<HeadroomProtocol, ProtocolError> {
    let raw: RawProtocol =
        toml::from_str(CHECKED_IN).map_err(|cause| ProtocolError::Decode(cause.to_string()))?;
    let all_streams = raw.streams.clone();
    let protocol = HeadroomProtocol {
        version: raw.version,
        sets_per_group: raw.sets_per_group,
        selection_streams: raw
            .streams
            .iter()
            .filter(|stream| stream.role == StreamRole::Selection)
            .cloned()
            .collect(),
        confirmation_streams: raw
            .streams
            .iter()
            .filter(|stream| stream.role == StreamRole::Confirmation)
            .cloned()
            .collect(),
        analysis_stream: raw.analysis_stream,
        lineages: raw.lineages,
        groups: raw.groups,
        minimum_improvement_basis_points: raw.minimum_improvement_basis_points,
        minimum_group_fraction_percent: raw.minimum_group_fraction_percent,
        bootstrap_resamples: raw.bootstrap_resamples,
        bootstrap_lower_percentile: raw.bootstrap_lower_percentile,
    };
    validate(&protocol, &all_streams)?;
    Ok(protocol)
}

// Keep validation based on the decoded complete stream list, not only projected pools.
#[expect(
    clippy::too_many_lines,
    reason = "one ordered boundary validates the complete checked protocol"
)]
fn validate(protocol: &HeadroomProtocol, all_streams: &[StreamSpec]) -> Result<(), ProtocolError> {
    if protocol.version != VERSION || protocol.sets_per_group != 16 {
        return Err(invalid(
            "unexpected protocol version or sets_per_group",
        ));
    }
    if all_streams.len() != 8
        || protocol.selection_streams.len() != 4
        || protocol.confirmation_streams.len() != 4
        || all_streams
            .iter()
            .any(|stream| stream.role == StreamRole::Analysis)
    {
        return Err(invalid(
            "exactly eight ordinary streams are required, four selection and four confirmation",
        ));
    }
    if protocol.analysis_stream.role != StreamRole::Analysis {
        return Err(invalid("analysis_stream must have analysis role"));
    }
    let labels: BTreeSet<_> = all_streams
        .iter()
        .map(|stream| stream.label.clone())
        .collect();
    if labels.len() != all_streams.len()
        || all_streams
            .iter()
            .any(|stream| stream.label.as_str().is_empty())
        || labels.contains(&protocol.analysis_stream.label)
    {
        return Err(invalid(
            "all stream labels must be readable, unique, and disjoint from analysis",
        ));
    }
    let lineage_ids: BTreeSet<_> = protocol
        .lineages
        .iter()
        .map(|lineage| lineage.id.clone())
        .collect();
    if lineage_ids.len() != protocol.lineages.len() || protocol.lineages.len() != 5 {
        return Err(invalid(
            "five disjoint lineages are required: three train, one validation, one test",
        ));
    }
    let family_spec = probe_family_spec();
    let training: Vec<_> = protocol
        .lineages
        .iter()
        .filter(|lineage| lineage.split == Split::Training)
        .collect();
    if training.len() != usize::try_from(family_spec.training_lineages).unwrap_or(usize::MAX)
        || training
            .iter()
            .any(|lineage| lineage.instances != family_spec.training_sizes.len())
    {
        return Err(invalid(
            "three training lineages with two instances each are required",
        ));
    }
    let validation = protocol
        .lineages
        .iter()
        .find(|lineage| lineage.split == Split::Validation);
    let test = protocol
        .lineages
        .iter()
        .find(|lineage| lineage.split == Split::Test);
    let mut expected_test_sizes = family_spec.test_sizes.clone();
    expected_test_sizes.extend_from_slice(&family_spec.held_out_sizes);
    if validation.is_none_or(|lineage| {
        lineage.instances != family_spec.validation_sizes.len()
            || lineage.held_out_sizes != family_spec.validation_sizes
    }) || test.is_none_or(|lineage| {
        lineage.instances != family_spec.test_sizes.len()
            || lineage.held_out_sizes != expected_test_sizes
    }) {
        return Err(invalid(
            "validation and test lineages must match the generated family sizes",
        ));
    }
    let mut group_ids = BTreeSet::new();
    let mut instance_coordinates = BTreeMap::new();
    let expected_generated_instances: BTreeSet<_> = (0..family_spec.training_lineages)
        .flat_map(|lineage| {
            family_spec
                .training_sizes
                .iter()
                .map(move |size| (lineage, *size))
        })
        .collect();
    for group in &protocol.groups {
        if group.lineage.as_str().is_empty()
            || !lineage_ids.contains(&group.lineage)
            || group.instance.as_str().is_empty()
            || group.group.as_str().is_empty()
            || group.root.as_str().is_empty()
            || group.legal_domain_size == 0
            || group.exact_k == 0
            || group.exact_k > group.legal_domain_size
            || !has_at_least_combinations(
                group.legal_domain_size,
                group.exact_k,
                protocol.sets_per_group,
            )
            || group.objective_upper_bound == u64::MAX
            || group.family_lineage >= 3
            || !matches!(group.family_size, 1 | 2)
            || !group_ids.insert(group.group.clone())
        {
            return Err(invalid(
                "group identities and exact-k domains must be readable, unique, and bounded",
            ));
        }
        let identity = (group.lineage.clone(), group.instance.clone());
        let coordinate = (group.family_lineage, group.family_size);
        if instance_coordinates
            .insert(identity, coordinate)
            .is_some_and(|previous| previous != coordinate)
        {
            return Err(invalid(
                "one readable instance may not name multiple generated coordinates",
            ));
        }
    }
    if protocol.groups.len() != 12 {
        return Err(invalid("exactly twelve training groups are required"));
    }
    if protocol.groups.iter().any(|group| {
        protocol
            .lineages
            .iter()
            .find(|lineage| lineage.id == group.lineage)
            .is_none_or(|lineage| lineage.split != Split::Training)
    }) {
        return Err(invalid(
            "training rows may not name validation or test lineages",
        ));
    }
    let generated_instances: BTreeSet<_> = instance_coordinates.values().copied().collect();
    if instance_coordinates.len() != 6 || generated_instances != expected_generated_instances {
        return Err(invalid(
            "training groups must bind six readable identities to six generated instances",
        ));
    }
    if protocol.minimum_improvement_basis_points <= 0
        || protocol.minimum_improvement_basis_points != 1000
        || protocol.minimum_group_fraction_percent != 60
        || protocol.bootstrap_resamples != 20_000
        || protocol.bootstrap_lower_percentile != 5
    {
        return Err(invalid(
            "thresholds must be 1000 bp, 60 percent, and 20000 resamples at the 5th percentile",
        ));
    }
    Ok(())
}

fn has_at_least_combinations(domain: usize, exact_k: usize, required: usize) -> bool {
    let selected = exact_k.min(domain.saturating_sub(exact_k));
    let mut combinations = 1_u128;
    for index in 1..=selected {
        combinations = combinations
            .saturating_mul(u128::try_from(domain - selected + index).unwrap_or(u128::MAX))
            .checked_div(u128::try_from(index).unwrap_or(u128::MAX))
            .unwrap_or(0);
        if combinations >= u128::try_from(required).unwrap_or(u128::MAX) {
            return true;
        }
    }
    combinations >= u128::try_from(required).unwrap_or(u128::MAX)
}

fn invalid(message: &str) -> ProtocolError {
    ProtocolError::Invalid(message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordinary_streams(protocol: &HeadroomProtocol) -> Vec<StreamSpec> {
        protocol
            .selection_streams
            .iter()
            .chain(&protocol.confirmation_streams)
            .cloned()
            .collect()
    }

    #[test]
    fn ordinary_streams_require_exactly_eight_entries() {
        let protocol = checked_in_protocol().expect("checked fixture");
        let mut streams = ordinary_streams(&protocol);
        streams.pop();
        assert!(validate(&protocol, &streams).is_err());
    }

    #[test]
    fn ordinary_streams_reject_analysis_role() {
        let protocol = checked_in_protocol().expect("checked fixture");
        let mut streams = ordinary_streams(&protocol);
        streams[0].role = StreamRole::Analysis;
        assert!(validate(&protocol, &streams).is_err());
    }

    #[test]
    fn groups_require_enough_distinct_exact_sets() {
        let mut protocol = checked_in_protocol().expect("checked fixture");
        protocol.groups[0].legal_domain_size = 4;
        protocol.groups[0].exact_k = 1;
        assert!(validate(&protocol, &ordinary_streams(&protocol)).is_err());
    }

    #[test]
    fn readable_instances_cannot_alias_one_generated_coordinate() {
        let mut protocol = checked_in_protocol().expect("checked fixture");
        protocol.groups[4].family_lineage = protocol.groups[0].family_lineage;
        protocol.groups[4].family_size = protocol.groups[0].family_size;
        assert!(validate(&protocol, &ordinary_streams(&protocol)).is_err());
    }

    #[test]
    fn unopened_lineage_sizes_match_the_generator() {
        let mut protocol = checked_in_protocol().expect("checked fixture");
        protocol.lineages[3].held_out_sizes = vec![99];
        assert!(validate(&protocol, &ordinary_streams(&protocol)).is_err());
    }
}
