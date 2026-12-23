// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared finite-domain Pumpkin encoding checks.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private-module helpers"
)]

use std::collections::BTreeMap;

use constraint_solver_core::{CpModel, CpObjectiveTerm, EntityId, FeatureKey};

use crate::MAX_SPARSE_DOMAIN_SPAN;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExactObjectiveAnalysis {
    pub(crate) terms: Vec<ExactObjectiveTermLimit>,
    pub(crate) total_bound: i64,
    pub(crate) issues: Vec<ExactObjectiveLimitIssue>,
    /// Divisor applied to every objective weight to fit the `i32` encoding.
    ///
    /// `1` means the objective was encoded exactly. Anything larger is a
    /// declared approximation whose error bound is stated on
    /// [`ExactObjectiveAnalysis::absolute_error_bound`].
    pub(crate) weight_quantum: i64,
}

impl ExactObjectiveAnalysis {
    /// Worst-case absolute objective error introduced by weight quantization.
    ///
    /// Rounding each weight down to a multiple of `q` loses at most `q - 1`
    /// per unit of that term's absolute distance, so the total error is
    /// bounded by `(q - 1) * sum_i abs_upper_i` — the `n * q` shape of
    /// Michiels, Aarts & Korst, *Theoretical Aspects of Local Search* (2007),
    /// Sec. 5.4.3, Eq. 5.5, where a quantum derived from a run-local anchor
    /// buys an (R + eps)-approximation. Exact encodings return zero.
    pub(crate) fn absolute_error_bound(&self) -> i64 {
        if self.weight_quantum <= 1 {
            return 0;
        }
        self.terms
            .iter()
            .try_fold(0_i64, |total, term| {
                total.checked_add(i64::from(term.abs_upper))
            })
            .and_then(|distance| distance.checked_mul(self.weight_quantum - 1))
            .unwrap_or(i64::MAX)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExactDomainEncodingAnalysis {
    pub(crate) variables: BTreeMap<EntityId, ExactVariableEncoding>,
    pub(crate) uses_dense_value_codes: bool,
    pub(crate) issues: Vec<ExactDomainEncodingIssue>,
}

/// Value translation for one exactly encoded variable.
///
/// Both lookup tables are immutable after construction and sorted by their
/// key (public values are normalized ascending and solver values ascend with
/// them), so lookups binary-search sorted pairs instead of walking a map.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExactVariableEncoding {
    pub(crate) kind: ExactValueEncodingKind,
    pub(crate) solver_values: Vec<i32>,
    solver_value_by_public_value: Vec<(i64, i32)>,
    public_value_by_solver_value: Vec<(i32, i64)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExactValueEncodingKind {
    NativeI32,
    DenseValueCodes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ExactDomainEncodingIssue {
    DenseCardinalityOutOfRange {
        variable: EntityId,
    },
    DenseObjectiveUnsupported {
        variable: EntityId,
        feature: FeatureKey,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExactObjectiveTermLimit {
    pub(crate) variable: EntityId,
    pub(crate) target_i32: i32,
    pub(crate) weight_i32: i32,
    pub(crate) feature: FeatureKey,
    pub(crate) abs_upper: i32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ExactObjectiveLimitIssue {
    TargetOutOfRange { feature: FeatureKey },
    TargetIsMin { feature: FeatureKey },
    WeightOutOfRange { feature: FeatureKey },
    MissingDomain { variable: EntityId },
    AbsDistanceOutOfRange { feature: FeatureKey },
    BoundOverflow,
    UpperBoundOutOfRange,
}

impl ExactObjectiveLimitIssue {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::TargetOutOfRange { feature } => {
                format!("objective target for {feature} is outside i32 range")
            }
            Self::TargetIsMin { feature } => {
                format!("objective target for {feature} cannot be i32::MIN")
            }
            Self::WeightOutOfRange { feature } => {
                format!("objective weight for {feature} is outside i32 range")
            }
            Self::MissingDomain { variable } => format!("missing domain values for {variable}"),
            Self::AbsDistanceOutOfRange { feature } => {
                format!("absolute distance for {feature} exceeds i32 range")
            }
            Self::BoundOverflow => "objective bound overflow".to_owned(),
            Self::UpperBoundOutOfRange => "objective upper bound is outside i32 range".to_owned(),
        }
    }
}

impl ExactDomainEncodingIssue {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::DenseCardinalityOutOfRange { variable } => {
                format!("variable {variable} dense value-code cardinality is outside i32 range")
            }
            Self::DenseObjectiveUnsupported { variable, feature } => format!(
                "minimize-abs objective {feature} on {variable} requires table-encoded dense value-code objective support"
            ),
        }
    }
}

impl ExactVariableEncoding {
    pub(crate) fn solver_value_for_public_value(&self, value: i64) -> Option<i32> {
        self.solver_value_by_public_value
            .binary_search_by_key(&value, |&(public_value, _)| public_value)
            .ok()
            .map(|position| self.solver_value_by_public_value[position].1)
    }

    pub(crate) fn public_value_for_solver_value(&self, value: i32) -> Option<i64> {
        self.public_value_by_solver_value
            .binary_search_by_key(&value, |&(solver_value, _)| solver_value)
            .ok()
            .map(|position| self.public_value_by_solver_value[position].1)
    }

    pub(crate) fn public_equal_conflicts(&self, other: &Self) -> Vec<Vec<i32>> {
        self.solver_value_by_public_value
            .iter()
            .filter_map(|&(public_value, left_solver_value)| {
                other
                    .solver_value_for_public_value(public_value)
                    .map(|right_solver_value| vec![left_solver_value, right_solver_value])
            })
            .collect()
    }
}

pub(crate) fn analyze_exact_domain_encodings(model: &CpModel) -> ExactDomainEncodingAnalysis {
    let mut variables = BTreeMap::new();
    let mut issues = Vec::new();
    for variable in &model.variables {
        let public_values = normalized_public_values(&variable.domain);
        match exact_variable_encoding(&variable.id, &public_values) {
            Ok(encoding) => {
                variables.insert(variable.id.clone(), encoding);
            }
            Err(issue) => issues.push(issue),
        }
    }
    for term in effective_objective_terms(model) {
        if variables
            .get(term.variable)
            .is_some_and(|encoding| encoding.kind == ExactValueEncodingKind::DenseValueCodes)
        {
            issues.push(ExactDomainEncodingIssue::DenseObjectiveUnsupported {
                variable: term.variable.clone(),
                feature: term.feature.clone(),
            });
        }
    }
    let uses_dense_value_codes = variables
        .values()
        .any(|encoding| encoding.kind == ExactValueEncodingKind::DenseValueCodes);
    ExactDomainEncodingAnalysis {
        variables,
        uses_dense_value_codes,
        issues,
    }
}

fn exact_variable_encoding(
    variable: &EntityId,
    public_values: &[i64],
) -> Result<ExactVariableEncoding, ExactDomainEncodingIssue> {
    if let Some(solver_values) = native_solver_values(public_values) {
        return Ok(variable_encoding(
            ExactValueEncodingKind::NativeI32,
            public_values,
            solver_values,
        ));
    }
    let Some(upper_index) = public_values.len().checked_sub(1) else {
        return Err(ExactDomainEncodingIssue::DenseCardinalityOutOfRange {
            variable: variable.clone(),
        });
    };
    if i32::try_from(upper_index).is_err() {
        return Err(ExactDomainEncodingIssue::DenseCardinalityOutOfRange {
            variable: variable.clone(),
        });
    }
    let mut solver_values = Vec::with_capacity(public_values.len());
    for index in 0..public_values.len() {
        let Ok(solver_value) = i32::try_from(index) else {
            return Err(ExactDomainEncodingIssue::DenseCardinalityOutOfRange {
                variable: variable.clone(),
            });
        };
        solver_values.push(solver_value);
    }
    Ok(variable_encoding(
        ExactValueEncodingKind::DenseValueCodes,
        public_values,
        solver_values,
    ))
}

fn variable_encoding(
    kind: ExactValueEncodingKind,
    public_values: &[i64],
    solver_values: Vec<i32>,
) -> ExactVariableEncoding {
    let solver_value_by_public_value = public_values
        .iter()
        .copied()
        .zip(solver_values.iter().copied())
        .collect::<Vec<_>>();
    let public_value_by_solver_value = solver_values
        .iter()
        .copied()
        .zip(public_values.iter().copied())
        .collect::<Vec<_>>();
    debug_assert!(
        solver_value_by_public_value.is_sorted_by_key(|&(public_value, _)| public_value),
        "public values must be normalized ascending for binary-search lookups"
    );
    debug_assert!(
        public_value_by_solver_value.is_sorted_by_key(|&(solver_value, _)| solver_value),
        "solver values must ascend with public values for binary-search lookups"
    );
    ExactVariableEncoding {
        kind,
        solver_values,
        solver_value_by_public_value,
        public_value_by_solver_value,
    }
}

fn native_solver_values(public_values: &[i64]) -> Option<Vec<i32>> {
    let mut values = Vec::with_capacity(public_values.len());
    for public_value in public_values {
        values.push(i32::try_from(*public_value).ok()?);
    }
    let (&lower, &upper) = values.first().zip(values.last())?;
    if !is_contiguous_domain(&values) && sparse_span_exceeds_limit(lower, upper) {
        return None;
    }
    Some(values)
}

fn normalized_public_values(raw_values: &[i64]) -> Vec<i64> {
    let mut values = raw_values.to_vec();
    values.sort_unstable();
    values.dedup();
    values
}

pub(crate) fn native_objective_domains(
    encodings: &BTreeMap<EntityId, ExactVariableEncoding>,
) -> BTreeMap<EntityId, Vec<i32>> {
    encodings
        .iter()
        .filter(|(_, encoding)| encoding.kind == ExactValueEncodingKind::NativeI32)
        .map(|(id, encoding)| (id.clone(), encoding.solver_values.clone()))
        .collect()
}

/// Encodes the objective exactly when it fits `i32`, otherwise once more with
/// weights quantized so it does.
///
/// The bounded fallback follows Michiels, Aarts & Korst, *Theoretical Aspects
/// of Local Search* (2007), Sec. 5.4.3: round costs down to a multiple of a
/// quantum `q` derived from a run-local anchor, and carry the resulting
/// approximation as a stated bound rather than a silent distortion. Here the
/// anchor is the run's own exact objective bound, so `q` is the smallest
/// divisor that makes the encoding representable and the error stays
/// proportional to how far out of range the caller's scale was.
///
/// Refusing instead (the previous behaviour) makes an over-scaled objective
/// look like an unsupported operator, which costs the search a whole visit.
/// Clamping the objective variable's upper bound would be worse than either:
/// the model constrains `sum(terms) - objective = 0`, so a cap below the true
/// sum excludes real solutions instead of relaxing.
pub(crate) fn analyze_exact_objective_limits(
    model: &CpModel,
    domains: &BTreeMap<EntityId, Vec<i32>>,
) -> ExactObjectiveAnalysis {
    let exact = analyze_with_weight_quantum(model, domains, 1);
    let out_of_range = exact
        .issues
        .iter()
        .any(|issue| matches!(issue, ExactObjectiveLimitIssue::UpperBoundOutOfRange));
    if !out_of_range || exact.issues.len() != 1 {
        // Any other issue is a genuine encoding failure; quantizing weights
        // cannot repair an out-of-range target or a missing domain, and
        // silently retrying would hide it.
        return exact;
    }
    let Some(quantum) = weight_quantum_for(exact.total_bound) else {
        return exact;
    };
    let quantized = analyze_with_weight_quantum(model, domains, quantum);
    if quantized.issues.is_empty() {
        quantized
    } else {
        exact
    }
}

/// Smallest divisor that brings `total_bound` within `i32`, rounded up.
fn weight_quantum_for(total_bound: i64) -> Option<i64> {
    let limit = i64::from(i32::MAX);
    if total_bound <= limit {
        return None;
    }
    Some(total_bound.div_euclid(limit) + 1)
}

fn analyze_with_weight_quantum(
    model: &CpModel,
    domains: &BTreeMap<EntityId, Vec<i32>>,
    weight_quantum: i64,
) -> ExactObjectiveAnalysis {
    let mut terms = Vec::new();
    let mut issues = Vec::new();
    let mut total_bound: i64 = 0;

    for term in effective_objective_terms(model) {
        let Ok(target_i32) = i32::try_from(term.target) else {
            issues.push(ExactObjectiveLimitIssue::TargetOutOfRange {
                feature: term.feature.clone(),
            });
            continue;
        };
        if target_i32 == i32::MIN {
            issues.push(ExactObjectiveLimitIssue::TargetIsMin {
                feature: term.feature.clone(),
            });
            continue;
        }
        // Quantize before the range check: a weight only has to fit `i32`
        // after division. Terms whose weight is smaller than the quantum keep
        // weight 1 rather than vanishing, so no objective dimension is
        // silently dropped -- the cost is carried by the error bound.
        let quantized_weight = if weight_quantum > 1 {
            term.weight.div_euclid(weight_quantum).max(1)
        } else {
            term.weight
        };
        let Ok(weight_i32) = i32::try_from(quantized_weight) else {
            issues.push(ExactObjectiveLimitIssue::WeightOutOfRange {
                feature: term.feature.clone(),
            });
            continue;
        };
        let Some(domain) = domains.get(term.variable) else {
            issues.push(ExactObjectiveLimitIssue::MissingDomain {
                variable: term.variable.clone(),
            });
            continue;
        };
        let Some(abs_upper) = max_abs_distance(domain, target_i32) else {
            issues.push(ExactObjectiveLimitIssue::AbsDistanceOutOfRange {
                feature: term.feature.clone(),
            });
            continue;
        };
        let Some(contribution) = i64::from(abs_upper).checked_mul(i64::from(weight_i32)) else {
            issues.push(ExactObjectiveLimitIssue::BoundOverflow);
            continue;
        };
        let Some(next_total) = total_bound.checked_add(contribution) else {
            issues.push(ExactObjectiveLimitIssue::BoundOverflow);
            continue;
        };
        total_bound = next_total;
        terms.push(ExactObjectiveTermLimit {
            variable: term.variable.clone(),
            target_i32,
            weight_i32,
            feature: term.feature.clone(),
            abs_upper,
        });
    }

    if i32::try_from(total_bound).is_err() {
        issues.push(ExactObjectiveLimitIssue::UpperBoundOutOfRange);
    }
    ExactObjectiveAnalysis {
        terms,
        total_bound,
        issues,
        weight_quantum,
    }
}

pub(crate) fn is_contiguous_domain(values: &[i32]) -> bool {
    values
        .windows(2)
        .all(|pair| i64::from(pair[1]) == i64::from(pair[0]) + 1)
}

pub(crate) fn sparse_span_exceeds_limit(lower: i32, upper: i32) -> bool {
    i64::from(upper) - i64::from(lower) > MAX_SPARSE_DOMAIN_SPAN
}

struct EffectiveObjectiveTerm<'term> {
    variable: &'term EntityId,
    target: i64,
    weight: i64,
    feature: &'term FeatureKey,
}

fn effective_objective_terms(model: &CpModel) -> impl Iterator<Item = EffectiveObjectiveTerm<'_>> {
    model.objective_terms.iter().filter_map(|term| {
        let CpObjectiveTerm::MinimizeAbs {
            variable,
            target,
            weight,
            feature,
        } = term;
        (*weight != 0).then_some(EffectiveObjectiveTerm {
            variable,
            target: *target,
            weight: *weight,
            feature,
        })
    })
}

fn max_abs_distance(domain: &[i32], target: i32) -> Option<i32> {
    let maximum = domain
        .iter()
        .map(|value| i64::from(*value).abs_diff(i64::from(target)))
        .max()
        .unwrap_or(0);
    i32::try_from(maximum).ok()
}
