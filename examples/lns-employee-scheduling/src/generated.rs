// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic, readable whole-instance scheduling families whose lineage
//! and scale metadata are never supplied to a solver or scorer as features.

#![allow(
    clippy::expect_used,
    reason = "generated-family bounds make these conversions structurally safe"
)]

use crate::{Employee, Instance, Shift, WORKING_SHIFTS};

#[path = "generated/coverage.rs"]
mod coverage;
#[path = "generated/stream.rs"]
mod stream;
use coverage::coverage;
use stream::Stream;
/// One inclusive integer range in a generator specification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bounds {
    /// Smallest generated value.
    pub min: u32,
    /// Largest generated value.
    pub max: u32,
}

impl Bounds {
    /// Creates inclusive bounds. [`ScheduleGeneratorSpec::validate`] checks
    /// that the resulting controls are usable.
    #[must_use]
    pub const fn new(min: u32, max: u32) -> Self {
        Self { min, max }
    }

    fn validate(self, field: &'static str, nonzero: bool) -> Result<(), SpecError> {
        if self.min > self.max
            || (nonzero && self.min == 0)
            || self.max.saturating_sub(self.min) == u32::MAX
        {
            return Err(SpecError::InvalidBounds {
                field,
                min: self.min,
                max: self.max,
            });
        }
        Ok(())
    }

    fn sample(self, rng: &mut Stream) -> u32 {
        self.min + rng.bounded(self.max - self.min + 1)
    }

    fn at_scale(self, size: u32, largest_size: u32) -> u32 {
        let position = size.saturating_sub(1);
        let denominator = largest_size.saturating_sub(1).max(1);
        self.min.saturating_add(
            self.max
                .saturating_sub(self.min)
                .saturating_mul(position.min(denominator))
                .checked_div(denominator)
                .unwrap_or(0),
        )
    }
}

/// Readable controls for generating a scheduling family.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduleGeneratorSpec {
    /// Employee-count range, excluding zero.
    pub employees: Bounds,
    /// Planning-horizon range in days, excluding zero.
    pub horizon_days: Bounds,
    /// Minimum coverage range for each of the three working shifts.
    pub coverage_minimum: Bounds,
    /// Availability probability in per-mille (0 through 1,000).
    pub availability_per_mille: Bounds,
    /// Preference probability in per-mille (0 through 1,000).
    pub preference_per_mille: Bounds,
    /// Maximum-run range in days, excluding zero.
    pub max_consecutive_workdays: Bounds,
    /// Probability in per-mille of including each forbidden succession.
    pub forbidden_succession_per_mille: u16,
    /// Number of training whole-instance lineages.
    pub training_lineages: u32,
    /// Number of validation whole-instance lineages.
    pub validation_lineages: u32,
    /// Number of test whole-instance lineages.
    pub test_lineages: u32,
    /// Scale labels used for training instances.
    pub training_sizes: Vec<u32>,
    /// Scale labels used for validation instances.
    pub validation_sizes: Vec<u32>,
    /// Scale labels used for test instances.
    pub test_sizes: Vec<u32>,
    /// Scale labels never used in training.
    pub held_out_sizes: Vec<u32>,
}

impl Default for ScheduleGeneratorSpec {
    fn default() -> Self {
        Self {
            employees: Bounds::new(3, 8),
            horizon_days: Bounds::new(3, 14),
            coverage_minimum: Bounds::new(0, 2),
            availability_per_mille: Bounds::new(450, 900),
            preference_per_mille: Bounds::new(100, 500),
            max_consecutive_workdays: Bounds::new(2, 6),
            forbidden_succession_per_mille: 350,
            training_lineages: 3,
            validation_lineages: 2,
            test_lineages: 2,
            training_sizes: vec![1, 2, 3],
            validation_sizes: vec![1, 3],
            test_sizes: vec![2, 4],
            held_out_sizes: vec![5, 6],
        }
    }
}

/// Why a generator specification cannot be used.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SpecError {
    /// A bound has its endpoints reversed or violates its nonzero contract.
    #[error("{field} bounds are invalid: {min}..={max}")]
    InvalidBounds {
        /// Name of the invalid control.
        field: &'static str,
        /// Lower endpoint supplied by the caller.
        min: u32,
        /// Upper endpoint supplied by the caller.
        max: u32,
    },
    /// A probability is outside the inclusive per-mille scale.
    #[error("{field} probability {value} is outside 0..=1000")]
    InvalidProbability {
        /// Name of the invalid probability control.
        field: &'static str,
        /// Out-of-range probability.
        value: u32,
    },
    /// A split has no lineages or no sizes.
    #[error("{split} must declare at least one lineage and one size")]
    EmptySplit {
        /// Name of the empty split.
        split: &'static str,
    },
    /// A size label is repeated within a split.
    #[error("{split} repeats size label {size}")]
    DuplicateSize {
        /// Name of the split containing the duplicate.
        split: &'static str,
        /// Repeated size label.
        size: u32,
    },
    /// Size labels are positive scale coordinates.
    #[error("{split} contains the zero size label")]
    ZeroSize {
        /// Split containing zero.
        split: &'static str,
    },
    /// A held-out size is also exposed in a training, validation, or ordinary
    /// test split.
    #[error("held-out size {size} is also present in {split}")]
    HeldOutOverlap {
        /// Split that already exposes the size.
        split: &'static str,
        /// Overlapping size label.
        size: u32,
    },
}

impl ScheduleGeneratorSpec {
    /// Validates every bound and split before any instance is generated.
    pub fn validate(&self) -> Result<(), SpecError> {
        self.employees.validate("employees", true)?;
        self.horizon_days.validate("horizon_days", true)?;
        self.coverage_minimum.validate("coverage_minimum", false)?;
        self.availability_per_mille
            .validate("availability_per_mille", false)?;
        self.preference_per_mille
            .validate("preference_per_mille", false)?;
        for (field, bounds) in [
            ("availability_per_mille", self.availability_per_mille),
            ("preference_per_mille", self.preference_per_mille),
        ] {
            if bounds.max > 1_000 {
                return Err(SpecError::InvalidProbability {
                    field,
                    value: bounds.max,
                });
            }
        }
        self.max_consecutive_workdays
            .validate("max_consecutive_workdays", true)?;
        if self.forbidden_succession_per_mille > 1_000 {
            return Err(SpecError::InvalidProbability {
                field: "forbidden_succession",
                value: u32::from(self.forbidden_succession_per_mille),
            });
        }
        Self::validate_split("training", self.training_lineages, &self.training_sizes)?;
        Self::validate_split(
            "validation",
            self.validation_lineages,
            &self.validation_sizes,
        )?;
        Self::validate_split("test", self.test_lineages, &self.test_sizes)?;
        Self::validate_split("held-out", self.test_lineages, &self.held_out_sizes)?;
        for size in &self.held_out_sizes {
            for (split, sizes) in [
                ("training", self.training_sizes.as_slice()),
                ("validation", self.validation_sizes.as_slice()),
                ("test", self.test_sizes.as_slice()),
            ] {
                if sizes.contains(size) {
                    return Err(SpecError::HeldOutOverlap { split, size: *size });
                }
            }
        }
        for (split, sizes) in [
            ("training", self.training_sizes.as_slice()),
            ("validation", self.validation_sizes.as_slice()),
            ("test", self.test_sizes.as_slice()),
            ("held-out", self.held_out_sizes.as_slice()),
        ] {
            if sizes.contains(&0) {
                return Err(SpecError::ZeroSize { split });
            }
        }
        Ok(())
    }

    fn validate_split(name: &'static str, lineages: u32, sizes: &[u32]) -> Result<(), SpecError> {
        if lineages == 0 || sizes.is_empty() {
            return Err(SpecError::EmptySplit { split: name });
        }
        for (index, size) in sizes.iter().enumerate() {
            if sizes[..index].contains(size) {
                return Err(SpecError::DuplicateSize {
                    split: name,
                    size: *size,
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{ScheduleGeneratorSpec, SpecError};

    #[test]
    fn held_out_sizes_reject_duplicates() {
        let spec = ScheduleGeneratorSpec {
            held_out_sizes: vec![5, 5],
            ..ScheduleGeneratorSpec::default()
        };
        assert_eq!(
            spec.validate(),
            Err(SpecError::DuplicateSize {
                split: "held-out",
                size: 5,
            })
        );
    }
}

/// Partition to which a generated instance belongs.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FamilySplit {
    /// Instances available for model-free training.
    Training,
    /// Instances used only for model selection.
    Validation,
    /// Instances held back for final reporting.
    Test,
}

impl FamilySplit {
    const fn salt(self) -> u64 {
        match self {
            Self::Training => 0x1357_9bdf,
            Self::Validation => 0x2468_ace0,
            Self::Test => 0xdead_beef,
        }
    }
}

/// One reproducible generated instance and its split metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeneratedInstance {
    /// Whole-instance split assignment.
    pub split: FamilySplit,
    /// Whole-instance lineage number within the split.
    pub lineage: u32,
    /// Human-readable scale label, not a solver feature.
    pub size: u32,
    /// Generated scheduling declaration.
    pub instance: Instance,
}

/// A validated source of disjoint train/validation/test instance families.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstanceFamily {
    spec: ScheduleGeneratorSpec,
    root_seed: u64,
}

impl InstanceFamily {
    /// Creates a family after validating all generation controls.
    pub fn new(spec: ScheduleGeneratorSpec, root_seed: u64) -> Result<Self, SpecError> {
        spec.validate()?;
        Ok(Self { spec, root_seed })
    }

    /// Returns the validated controls used by this family.
    #[must_use]
    pub const fn spec(&self) -> &ScheduleGeneratorSpec {
        &self.spec
    }

    /// Generates one whole instance. The seed is a reproducibility control,
    /// not an identity supplied to a scorer.
    #[must_use]
    pub fn generate(&self, split: FamilySplit, lineage: u32, size: u32) -> GeneratedInstance {
        let seed = self
            .root_seed
            .wrapping_add(split.salt())
            .wrapping_add(u64::from(lineage).wrapping_mul(0x9e37_79b9))
            .wrapping_add(u64::from(size).wrapping_mul(0xc2b2_ae35));
        let mut rng = Stream::new(seed);
        let largest_size = self
            .spec
            .training_sizes
            .iter()
            .chain(&self.spec.validation_sizes)
            .chain(&self.spec.test_sizes)
            .chain(&self.spec.held_out_sizes)
            .copied()
            .max()
            .expect("validated family has size labels");
        let employees = self.spec.employees.at_scale(size, largest_size);
        let days = self.spec.horizon_days.at_scale(size, largest_size);
        let availability = self.spec.availability_per_mille.sample(&mut rng);
        let preference = self.spec.preference_per_mille.sample(&mut rng);
        let max_run = self
            .spec
            .max_consecutive_workdays
            .sample(&mut rng)
            .min(days);
        let employee_count = usize::try_from(employees).expect("employee count fits usize");
        let mut can_work = Vec::with_capacity(employee_count);
        for _ in 0..employees {
            let mut shifts = WORKING_SHIFTS
                .into_iter()
                .filter(|_| rng.below_per_mille(availability))
                .collect::<Vec<_>>();
            if shifts.is_empty() {
                shifts.push(
                    WORKING_SHIFTS[usize::try_from(rng.bounded(
                        u32::try_from(WORKING_SHIFTS.len()).expect("shift count fits u32"),
                    ))
                    .expect("shift index fits")],
                );
            }
            can_work.push(shifts);
        }

        let coverage_minimums = coverage(self.spec.coverage_minimum, &mut rng, &mut can_work);
        let mut employees_out = Vec::with_capacity(employee_count);
        for shifts in can_work {
            let requests = (0..days)
                .filter_map(|day| {
                    if !rng.below_per_mille(preference) {
                        return None;
                    }
                    let wanted = if rng.below_per_mille(200) {
                        Shift::Off
                    } else {
                        shifts[usize::try_from(
                            rng.bounded(u32::try_from(shifts.len()).expect("shift count fits u32")),
                        )
                        .expect("shift index fits")]
                    };
                    Some((day, wanted))
                })
                .collect();
            employees_out.push(Employee {
                name: "generated",
                can_work: shifts,
                requests,
            });
        }

        let forbidden_successions = WORKING_SHIFTS
            .into_iter()
            .flat_map(|first| {
                WORKING_SHIFTS
                    .into_iter()
                    .map(move |second| (first, second))
            })
            .filter(|_| rng.below_per_mille(u32::from(self.spec.forbidden_succession_per_mille)))
            .collect();
        GeneratedInstance {
            split,
            lineage,
            size,
            instance: Instance {
                days,
                employees: employees_out,
                coverage_minimums,
                max_consecutive_workdays: max_run,
                forbidden_successions,
            },
        }
    }

    /// Generates every instance for one split in deterministic order.
    #[must_use]
    pub fn split(&self, split: FamilySplit) -> Vec<GeneratedInstance> {
        let (lineages, sizes) = match split {
            FamilySplit::Training => (self.spec.training_lineages, &self.spec.training_sizes),
            FamilySplit::Validation => (self.spec.validation_lineages, &self.spec.validation_sizes),
            FamilySplit::Test => (self.spec.test_lineages, &self.spec.test_sizes),
        };
        (0..lineages)
            .flat_map(|lineage| {
                sizes
                    .iter()
                    .map(move |size| self.generate(split, lineage, *size))
            })
            .collect()
    }

    /// Generates only the training split.
    #[must_use]
    pub fn training(&self) -> Vec<GeneratedInstance> {
        self.split(FamilySplit::Training)
    }

    /// Generates only the validation split.
    #[must_use]
    pub fn validation(&self) -> Vec<GeneratedInstance> {
        self.split(FamilySplit::Validation)
    }

    /// Generates only the ordinary test split.
    #[must_use]
    pub fn test(&self) -> Vec<GeneratedInstance> {
        self.split(FamilySplit::Test)
    }

    /// Generates the held-out size labels using test lineages. These instances
    /// remain test metadata and are never returned by [`Self::split`] for
    /// training, validation, or the ordinary test sizes.
    #[must_use]
    pub fn held_out(&self) -> Vec<GeneratedInstance> {
        (0..self.spec.test_lineages)
            .flat_map(|lineage| {
                self.spec
                    .held_out_sizes
                    .iter()
                    .map(move |size| self.generate(FamilySplit::Test, lineage, *size))
            })
            .collect()
    }

    /// Generates training, validation, and ordinary test instances. Use
    /// [`Self::held_out`] to obtain the additional held-out sizes.
    #[must_use]
    pub fn all(&self) -> Vec<GeneratedInstance> {
        [
            FamilySplit::Training,
            FamilySplit::Validation,
            FamilySplit::Test,
        ]
        .into_iter()
        .flat_map(|split| self.split(split))
        .collect()
    }
}
