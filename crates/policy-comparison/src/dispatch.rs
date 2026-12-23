// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generator dispatch shared by the comparison engine and the tuning engine.
//!
//! Every [`GeneratorKind`] resolves to one concrete [`ComparisonDomain`]
//! instance built from the fixture's `(instance_seed, size)` parameters;
//! the two entry points differ only in which harness runner they hand the
//! domain to. Adding a domain means one arm in [`with_domain`] plus a
//! [`GeneratorKind`] variant — the engines themselves never change.

use constraint_solver_core::{DirichletTsConfig, UcbConfig};

use crate::archetype_priors::ArchetypePriors;
use crate::grid_layout::GridGraphFamily;
use crate::harness::{
    CaseRunOutcome, ComparisonDomain, HarnessError, run_comparison_case,
    run_dirichlet_ts_tuning_case, run_ucb_tuning_case,
};
use crate::policy_choice::PolicyChoice;
use crate::protocol::{ComparisonFixture, GeneratorKind};
use crate::{
    car_sequencing, grid_layout, machine_reassignment, mapf, overlap, pdptw, steel_mill, tsp,
};

/// Fallback exponent when a scale-free fixture reaches dispatch without an
/// attachment value; protocol validation rejects that document first, so this
/// only guards direct programmatic construction.
const DEFAULT_ATTACHMENT_PER_MILLE: u64 = 1_000;

/// Builds the fixture's domain and applies `run` to it.
fn with_domain<T>(
    generator: GeneratorKind,
    fixture: &ComparisonFixture,
    run: impl FnOnce(&dyn ErasedDomainRunner) -> T,
) -> T {
    let seed = fixture.instance_seed;
    let size = fixture.size;
    match generator {
        GeneratorKind::NodeOverlapRemoval => run(&overlap::generate(seed, size)),
        GeneratorKind::RandomEuclideanTsp => run(&tsp::generate(seed, size)),
        GeneratorKind::CarSequencing => run(&car_sequencing::generate(seed, size)),
        GeneratorKind::RomeLikeGridLayout => run(&grid_layout::generate(
            seed,
            size,
            GridGraphFamily::RomeLike,
        )),
        GeneratorKind::ScaleFreeGridLayout => {
            let exponent_per_mille = fixture
                .attachment_per_mille
                .unwrap_or(DEFAULT_ATTACHMENT_PER_MILLE);
            run(&grid_layout::generate(
                seed,
                size,
                GridGraphFamily::ScaleFree { exponent_per_mille },
            ))
        }
        GeneratorKind::Pdptw => run(&pdptw::generate(seed, size)),
        GeneratorKind::MapfGridworld => run(&mapf::generate(seed, size)),
        GeneratorKind::SteelMillSlab => run(&steel_mill::generate(seed, size)),
        GeneratorKind::MachineReassignment => run(&machine_reassignment::generate(seed, size)),
    }
}

/// Object-safe adapter so [`with_domain`] can hand any concrete domain to a
/// closure without the closure being generic itself.
trait ErasedDomainRunner {
    fn comparison(
        &self,
        policy: PolicyChoice,
        seed: u64,
        iterations: u64,
    ) -> Result<CaseRunOutcome, HarnessError>;
    fn tuning(
        &self,
        config: UcbConfig,
        seed: u64,
        iterations: u64,
    ) -> Result<CaseRunOutcome, HarnessError>;
    fn tuning_dirichlet_ts(
        &self,
        config: DirichletTsConfig,
        archetype_priors: &ArchetypePriors,
        seed: u64,
        iterations: u64,
    ) -> Result<CaseRunOutcome, HarnessError>;
}

impl<D: ComparisonDomain> ErasedDomainRunner for D {
    fn comparison(
        &self,
        policy: PolicyChoice,
        seed: u64,
        iterations: u64,
    ) -> Result<CaseRunOutcome, HarnessError> {
        run_comparison_case(self, policy, seed, iterations)
    }

    fn tuning(
        &self,
        config: UcbConfig,
        seed: u64,
        iterations: u64,
    ) -> Result<CaseRunOutcome, HarnessError> {
        run_ucb_tuning_case(self, config, seed, iterations)
    }

    fn tuning_dirichlet_ts(
        &self,
        mut config: DirichletTsConfig,
        archetype_priors: &ArchetypePriors,
        seed: u64,
        iterations: u64,
    ) -> Result<CaseRunOutcome, HarnessError> {
        // Compiled here, where the concrete domain is known: the archetype
        // surface only becomes a family-keyed table once we know which
        // operators are actually registered. A surface asserting nothing stays
        // `None` rather than becoming an empty table, so the study's control arm
        // is bit-identical to production instead of merely equivalent.
        config.class_priors =
            (!archetype_priors.asserts_nothing()).then(|| archetype_priors.expand_for(self));
        run_dirichlet_ts_tuning_case(self, config, seed, iterations)
    }
}

/// Runs one fixture-policy-seed comparison case for any generator family.
pub fn run_fixture_case(
    generator: GeneratorKind,
    fixture: &ComparisonFixture,
    policy: PolicyChoice,
    seed: u64,
) -> Result<CaseRunOutcome, HarnessError> {
    with_domain(generator, fixture, |domain| {
        domain.comparison(policy, seed, fixture.iterations)
    })
}

/// Runs one fixture-seed UCB tuning case for any generator family.
pub fn run_tuning_case(
    generator: GeneratorKind,
    fixture: &ComparisonFixture,
    config: UcbConfig,
    seed: u64,
) -> Result<CaseRunOutcome, HarnessError> {
    with_domain(generator, fixture, |domain| {
        domain.tuning(config, seed, fixture.iterations)
    })
}

/// Runs one fixture-seed `dirichlet-ts/v1` tuning case for any generator family.
pub fn run_dirichlet_ts_fixture_tuning_case(
    generator: GeneratorKind,
    fixture: &ComparisonFixture,
    config: &DirichletTsConfig,
    archetype_priors: &ArchetypePriors,
    seed: u64,
) -> Result<CaseRunOutcome, HarnessError> {
    with_domain(generator, fixture, |domain| {
        domain.tuning_dirichlet_ts(config.clone(), archetype_priors, seed, fixture.iterations)
    })
}
