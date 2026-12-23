// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Direct validation and deterministic paired analysis.

use std::collections::{BTreeMap, BTreeSet};

use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

use super::protocol::{GroupSpec, HeadroomProtocol};
use super::types::{
    AnalysisReport, Classification, GroupKey, GroupResult, SetId, SetRole, TrialKey, TrialRow,
    TrialSplit, ValidationDiagnostic,
};

/// Validates complete row coverage and every retained evidence boundary.
#[must_use]
#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "one ordered boundary audits the complete retained row contract"
)]
pub fn validate_rows(protocol: &HeadroomProtocol, rows: &[TrialRow]) -> Vec<ValidationDiagnostic> {
    let mut diagnostics = Vec::new();
    let mut keys = BTreeSet::new();
    let groups: BTreeSet<_> = protocol.groups().iter().map(GroupSpec::key).collect();
    let selection: BTreeMap<_, _> = protocol
        .selection_streams()
        .iter()
        .map(|stream| (stream.label.clone(), stream))
        .collect();
    let confirmation: BTreeMap<_, _> = protocol
        .confirmation_streams()
        .iter()
        .map(|stream| (stream.label.clone(), stream))
        .collect();
    let mut by_group: BTreeMap<GroupKey, Vec<&TrialRow>> = BTreeMap::new();

    for row in rows {
        let key = &row.key;
        if !keys.insert(key.clone()) {
            diagnostics.push(ValidationDiagnostic::DuplicateRowKey { key: key.clone() });
        }
        let Some(group) = protocol.group(&key.group) else {
            diagnostics.push(ValidationDiagnostic::UnknownGroup { key: key.clone() });
            continue;
        };
        if row.root.as_str() != group.root.as_str() {
            diagnostics.push(ValidationDiagnostic::WrongRoot { key: key.clone() });
        }
        if row.exact_k != group.exact_k {
            diagnostics.push(ValidationDiagnostic::WrongExactK { key: key.clone() });
        }
        if row.canonical_members.len() != row.exact_k
            || row
                .canonical_members
                .windows(2)
                .any(|pair| matches!(pair, [left, right] if left >= right))
            || row
                .canonical_members
                .iter()
                .any(|member| *member >= u32::try_from(group.legal_domain_size).unwrap_or(u32::MAX))
        {
            diagnostics.push(ValidationDiagnostic::NonCanonicalMembership { key: key.clone() });
        }
        let maybe_expected_stream = match key.split {
            TrialSplit::Selection => selection.get(&key.stream),
            TrialSplit::Confirmation => confirmation.get(&key.stream),
        };
        let Some(expected_stream) = maybe_expected_stream else {
            diagnostics.push(ValidationDiagnostic::WrongStreamPool { key: key.clone() });
            continue;
        };
        if row.rng.seed != expected_stream.seed
            || row.rng.stream_id.as_str() != expected_stream.label.as_str()
        {
            diagnostics.push(ValidationDiagnostic::MutatedStreamEvidence { key: key.clone() });
        }
        if row.checker.feasible != row.engine.feasible
            || row.checker.objective != row.engine.objective
            || row.checker.violations != row.engine.violations
            || !row.checker.complete
            || !row.checker.agrees_with_engine
            || !row.replay_confirmed
            || !row.root_unchanged
            || !row.canonical_repair_order
            || matches!(
                row.engine.terminal,
                super::types::TerminalKind::ContractViolation
            )
        {
            diagnostics.push(ValidationDiagnostic::InvalidRepairEvidence { key: key.clone() });
        }
        if row.engine.objective > group.objective_upper_bound
            || row.checker.objective > group.objective_upper_bound
        {
            diagnostics.push(ValidationDiagnostic::ObjectiveAboveBound { key: key.clone() });
        }
        match key.split {
            TrialSplit::Selection if row.selection_rank.is_none() => {
                diagnostics.push(ValidationDiagnostic::MissingSelectionRank { key: key.clone() });
            }
            TrialSplit::Confirmation if row.selection_rank.is_some() => {
                diagnostics.push(ValidationDiagnostic::LeakedSelectionRank { key: key.clone() });
            }
            TrialSplit::Selection | TrialSplit::Confirmation => {}
        }
        by_group.entry(key.group.clone()).or_default().push(row);
    }

    if rows.len() != protocol.expected_rows() {
        diagnostics.push(ValidationDiagnostic::WrongRowCount {
            expected: protocol.expected_rows(),
            actual: rows.len(),
        });
    }
    if keys.len() != rows.len() {
        diagnostics.push(ValidationDiagnostic::NonUniqueRowKeys {});
    }
    if by_group.len() != groups.len() {
        diagnostics.push(ValidationDiagnostic::IncompleteGroupCoverage {});
    }
    for group in &groups {
        let group_rows = by_group.get(group).cloned().unwrap_or_default();
        let sets: BTreeSet<_> = group_rows.iter().map(|row| row.key.set.clone()).collect();
        if sets.len() != protocol.sets_per_group() {
            diagnostics.push(ValidationDiagnostic::WrongSetCount {
                group: group.clone(),
                expected: protocol.sets_per_group(),
                actual: sets.len(),
            });
        }
        let memberships: BTreeSet<_> = group_rows
            .iter()
            .map(|row| row.canonical_members.clone())
            .collect();
        if memberships.len() != sets.len() {
            diagnostics.push(ValidationDiagnostic::ReusedMembership {
                group: group.clone(),
            });
        }
        for set in sets {
            let set_rows: Vec<_> = group_rows.iter().filter(|row| row.key.set == set).collect();
            let selections = set_rows
                .iter()
                .filter(|row| row.key.split == TrialSplit::Selection)
                .count();
            let confirmations = set_rows
                .iter()
                .filter(|row| row.key.split == TrialSplit::Confirmation)
                .count();
            if selections != protocol.selection_streams().len()
                || confirmations != protocol.confirmation_streams().len()
            {
                diagnostics.push(ValidationDiagnostic::IncompleteSplitCoverage {
                    group: group.clone(),
                    set: set.clone(),
                });
            }
            let roles: BTreeSet<_> = set_rows.iter().map(|row| row.set_role).collect();
            if roles.len() != 1 {
                diagnostics.push(ValidationDiagnostic::ChangedSetRole {
                    group: group.clone(),
                    set: set.clone(),
                });
            }
            let members: BTreeSet<_> = set_rows
                .iter()
                .map(|row| row.canonical_members.clone())
                .collect();
            if members.len() != 1 {
                diagnostics.push(ValidationDiagnostic::ChangedMembership {
                    group: group.clone(),
                    set: set.clone(),
                });
            }
            let ranks: BTreeSet<_> = set_rows
                .iter()
                .filter_map(|row| row.selection_rank)
                .collect();
            if set_rows
                .iter()
                .any(|row| row.key.split == TrialSplit::Selection)
                && ranks.len() != 1
            {
                diagnostics.push(ValidationDiagnostic::ChangedSelectionRank {
                    group: group.clone(),
                    set: set.clone(),
                });
            }
        }
    }
    diagnostics
}

/// Computes the headroom classification from complete retained rows.
#[must_use]
pub fn analyze(protocol: &HeadroomProtocol, rows: &[TrialRow]) -> AnalysisReport {
    let mut diagnostics = validate_rows(protocol, rows);
    if !diagnostics.is_empty() {
        return AnalysisReport {
            classification: Classification::Invalid,
            evaluated_family_sizes: evaluated_family_sizes(protocol),
            groups: Vec::new(),
            threshold_groups: 0,
            bootstrap_lower_bound_basis_points: None,
            bootstrap_resamples: protocol.bootstrap_resamples(),
            bootstrap_stream: protocol.analysis_stream().label.clone(),
            bootstrap_rng: None,
            diagnostics,
        };
    }

    let mut groups = Vec::with_capacity(protocol.groups().len());
    for group in protocol.groups() {
        let group_rows: Vec<_> = rows
            .iter()
            .filter(|row| row.key.group == group.key())
            .collect();
        let selected_candidate = select_ranked(&group_rows);
        let Some(selected) = selected_candidate else {
            diagnostics.push(ValidationDiagnostic::MissingProposedSet { group: group.key() });
            continue;
        };
        let Some(comparator) = best_comparator(&group_rows, group.objective_upper_bound) else {
            diagnostics.push(ValidationDiagnostic::MissingComparator { group: group.key() });
            continue;
        };
        let selected_loss = confirmation_loss(&group_rows, &selected, group.objective_upper_bound);
        let comparator_loss =
            confirmation_loss(&group_rows, &comparator, group.objective_upper_bound);
        let Some(best_confirmed_set) = best_confirmed_set(&group_rows, group.objective_upper_bound)
        else {
            diagnostics.push(ValidationDiagnostic::MissingConfirmationMenu { group: group.key() });
            continue;
        };
        let best_confirmed_loss = confirmation_loss(
            &group_rows,
            &best_confirmed_set,
            group.objective_upper_bound,
        );
        let improvement_basis_points =
            improvement_basis_points(selected_loss, comparator_loss, best_confirmed_loss);
        groups.push(GroupResult {
            group: group.key(),
            selected_set: selected,
            comparator_set: comparator,
            best_confirmed_set,
            selected_loss,
            comparator_loss,
            best_confirmed_loss,
            selected_regret: i128::try_from(selected_loss).unwrap_or(i128::MAX)
                - i128::try_from(best_confirmed_loss).unwrap_or(i128::MAX),
            improvement_basis_points,
            threshold_met: improvement_basis_points >= protocol.minimum_improvement_basis_points(),
        });
    }
    if !diagnostics.is_empty() || groups.len() != protocol.groups().len() {
        return AnalysisReport {
            classification: Classification::Inconclusive,
            evaluated_family_sizes: evaluated_family_sizes(protocol),
            groups,
            threshold_groups: 0,
            bootstrap_lower_bound_basis_points: None,
            bootstrap_resamples: protocol.bootstrap_resamples(),
            bootstrap_stream: protocol.analysis_stream().label.clone(),
            bootstrap_rng: None,
            diagnostics,
        };
    }

    let threshold_groups = groups.iter().filter(|group| group.threshold_met).count();
    let lower_bound = bootstrap_lower_bound(protocol, &groups);
    let fraction_met = threshold_groups * 100
        >= groups.len() * usize::from(protocol.minimum_group_fraction_percent());
    let classification = if fraction_met && lower_bound.0 > 0 {
        Classification::Headroom
    } else {
        Classification::NoHeadroom
    };
    AnalysisReport {
        classification,
        evaluated_family_sizes: evaluated_family_sizes(protocol),
        groups,
        threshold_groups,
        bootstrap_lower_bound_basis_points: Some(lower_bound.0),
        bootstrap_resamples: protocol.bootstrap_resamples(),
        bootstrap_stream: protocol.analysis_stream().label.clone(),
        bootstrap_rng: Some(lower_bound.1),
        diagnostics,
    }
}

fn evaluated_family_sizes(protocol: &HeadroomProtocol) -> Vec<u32> {
    let mut sizes: Vec<_> = protocol
        .groups()
        .iter()
        .map(|group| group.family_size)
        .collect();
    sizes.sort_unstable();
    sizes.dedup();
    sizes
}

fn select_ranked(rows: &[&TrialRow]) -> Option<SetId> {
    rows.iter()
        .filter(|row| row.key.split == TrialSplit::Selection)
        .min_by_key(|row| (row.selection_rank, row.key.set.clone()))
        .map(|row| row.key.set.clone())
}

fn best_comparator(rows: &[&TrialRow], objective_upper_bound: u64) -> Option<SetId> {
    let candidates: BTreeSet<SetId> = rows
        .iter()
        .filter(|row| row.set_role == SetRole::DeterministicComparator)
        .map(|row| row.key.set.clone())
        .collect();
    candidates.into_iter().min_by_key(|set| {
        (
            confirmation_loss(rows, set, objective_upper_bound),
            set.clone(),
        )
    })
}

fn best_confirmed_set(rows: &[&TrialRow], objective_upper_bound: u64) -> Option<SetId> {
    let candidates: BTreeSet<SetId> = rows
        .iter()
        .filter(|row| row.key.split == TrialSplit::Confirmation)
        .map(|row| row.key.set.clone())
        .collect();
    candidates.into_iter().min_by_key(|set| {
        (
            confirmation_loss(rows, set, objective_upper_bound),
            set.clone(),
        )
    })
}

fn confirmation_loss(rows: &[&TrialRow], set: &SetId, objective_upper_bound: u64) -> u128 {
    let confirmation: Vec<_> = rows
        .iter()
        .filter(|row| row.key.split == TrialSplit::Confirmation && row.key.set == *set)
        .collect();
    let aggregate_objective_bound = u128::from(objective_upper_bound)
        .saturating_mul(u128::try_from(confirmation.len()).unwrap_or(u128::MAX));
    let dominance_multiplier = aggregate_objective_bound.saturating_add(1);
    confirmation.into_iter().fold(0_u128, |loss, row| {
        loss.saturating_add(
            u128::from(row.checker.violations)
                .saturating_mul(dominance_multiplier)
                .saturating_add(u128::from(row.checker.objective)),
        )
    })
}

fn improvement_basis_points(selected: u128, comparator: u128, best: u128) -> i64 {
    let numerator = i128::try_from(comparator).unwrap_or(i128::MAX)
        - i128::try_from(selected).unwrap_or(i128::MAX);
    let comparator_regret = comparator.saturating_sub(best);
    let denominator = i128::try_from(comparator_regret.max(1)).unwrap_or(i128::MAX);
    let result = numerator
        .saturating_mul(10_000)
        .checked_div(denominator)
        .unwrap_or(0);
    i64::try_from(result).unwrap_or_else(|_| {
        if result.is_negative() {
            i64::MIN
        } else {
            i64::MAX
        }
    })
}

fn bootstrap_lower_bound(
    protocol: &HeadroomProtocol,
    groups: &[GroupResult],
) -> (i64, constraint_solver_lns::RngEvidence) {
    let mut rng = DeterministicRng::with_stream(
        protocol.analysis_stream().seed,
        protocol.analysis_stream().label.as_str(),
    );
    let improvements: Vec<i64> = groups
        .iter()
        .map(|group| group.improvement_basis_points)
        .collect();
    let mut statistics = Vec::with_capacity(protocol.bootstrap_resamples());
    for _ in 0..protocol.bootstrap_resamples() {
        let mut sum = 0_i128;
        for _ in 0..improvements.len() {
            let index = rng.choose_index(improvements.len()).unwrap_or(0);
            sum += i128::from(improvements[index]);
        }
        let divisor = i128::try_from(improvements.len()).unwrap_or(i128::MAX);
        statistics.push(
            i64::try_from(sum.checked_div(divisor).unwrap_or(0)).unwrap_or_else(|_| {
                if sum.is_negative() {
                    i64::MIN
                } else {
                    i64::MAX
                }
            }),
        );
    }
    statistics.sort_unstable();
    let index = statistics
        .len()
        .saturating_sub(1)
        .saturating_mul(usize::from(protocol.bootstrap_lower_percentile()))
        .checked_div(100)
        .unwrap_or(0);
    let lower_bound = statistics[index];
    (lower_bound, rng.evidence())
}

/// Returns a stable key projection useful to callers proving row-order invariance.
#[must_use]
pub fn row_key(row: &TrialRow) -> &TrialKey {
    &row.key
}

#[cfg(test)]
#[path = "analysis_tests.rs"]
mod tests;
