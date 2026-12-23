// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Authoritative sampled and mixed-aggregate certificate fixture.

use constraint_solver_core::{
    CompletionCertificationError, CompletionOracle, DomainScope, FiniteOccurrenceDecision,
    SamplingStratum, ValidatedCompletionCertificate, enumerate_finite, enumerate_stratified,
};

use super::{NegativeDisposition, manifest};

pub(crate) struct MixedCertificates {
    sampled: ValidatedCompletionCertificate,
    aggregate: ValidatedCompletionCertificate,
    negative_dispositions: Vec<NegativeDisposition>,
}

impl MixedCertificates {
    pub(super) const fn sampled(&self) -> &ValidatedCompletionCertificate {
        &self.sampled
    }

    pub(super) const fn aggregate(&self) -> &ValidatedCompletionCertificate {
        &self.aggregate
    }

    pub(super) fn negative_dispositions(&mut self) -> Vec<NegativeDisposition> {
        std::mem::take(&mut self.negative_dispositions)
    }
}

pub(crate) fn mixed_certificates() -> MixedCertificates {
    let manifest = manifest::mixed_manifest();
    let context = constraint_solver_core::OracleValidationContext::new(
        &manifest,
        "domain-parity/mixed-state/v1",
        "seed:126/stream:mixed/v1",
    )
    .expect("mixed context");
    let oracle = CompletionOracle::new();
    let finite = oracle
        .certify_finite(
            &context,
            enumerate_finite(
                DomainScope::new("hybrid", "finite").expect("finite scope"),
                2,
                [1_u8, 2],
                |value| {
                    Ok(FiniteOccurrenceDecision::Candidate {
                        fingerprint: vec![*value],
                    })
                },
            )
            .expect("mixed finite outcome"),
        )
        .expect("mixed finite certificate");
    let sampled_outcome = enumerate_stratified(
        DomainScope::new("hybrid", "sample").expect("sample scope"),
        vec![
            SamplingStratum {
                identity: "cold".to_owned(),
                requested_count: 1,
            },
            SamplingStratum {
                identity: "hot".to_owned(),
                requested_count: 2,
            },
        ],
        [
            ("hot".to_owned(), 30_u8),
            ("cold".to_owned(), 10),
            ("hot".to_owned(), 20),
            ("unknown".to_owned(), 99),
        ],
        |value| vec![*value],
    )
    .expect("mixed sampled outcome");
    let sampled = oracle
        .certify_sampled(
            &context,
            sampled_outcome.clone(),
            "population:hybrid/v1",
            "seed:126/stream:mixed/v1",
        )
        .expect("mixed sampled certificate");
    let aggregate = oracle
        .certify_non_exhaustive_coverage(&context, vec![finite.clone()], vec![sampled.clone()])
        .expect("mixed aggregate certificate");
    MixedCertificates {
        sampled,
        aggregate,
        negative_dispositions: mixed_certificate_negative_dispositions(
            &oracle,
            &context,
            &sampled_outcome,
            &finite,
        ),
    }
}

fn mixed_certificate_negative_dispositions(
    oracle: &CompletionOracle,
    context: &constraint_solver_core::OracleValidationContext,
    sampled_outcome: &constraint_solver_core::SampledEnumerationOutcome,
    finite: &ValidatedCompletionCertificate,
) -> Vec<NegativeDisposition> {
    let wrong_strata = enumerate_stratified(
        DomainScope::new("hybrid", "sample").expect("sample scope"),
        vec![SamplingStratum {
            identity: "wrong".to_owned(),
            requested_count: 3,
        }],
        [("wrong".to_owned(), 10_u8)],
        |value| vec![*value],
    )
    .expect("wrong-strata outcome");
    let wrong_scope = enumerate_stratified(
        DomainScope::new("other", "sample").expect("other scope"),
        sampled_outcome.strata().to_vec(),
        [("cold".to_owned(), 10_u8), ("hot".to_owned(), 20)],
        |value| vec![*value],
    )
    .expect("wrong-scope outcome");
    let mut dispositions = vec![
        NegativeDisposition {
            scenario: "sampled-strata",
            disposition: completion_error_disposition(
                &oracle
                    .certify_sampled(
                        context,
                        wrong_strata,
                        "population:hybrid/v1",
                        "seed:126/stream:mixed/v1",
                    )
                    .expect_err("strata mutation must fail closed"),
            ),
        },
        NegativeDisposition {
            scenario: "sampled-scope",
            disposition: completion_error_disposition(
                &oracle
                    .certify_sampled(
                        context,
                        wrong_scope,
                        "population:hybrid/v1",
                        "seed:126/stream:mixed/v1",
                    )
                    .expect_err("scope mutation must fail closed"),
            ),
        },
    ];
    for (scenario, population, seed) in [
        ("sampled-population-empty", "", "seed:126/stream:mixed/v1"),
        ("sampled-seed-empty", "population:hybrid/v1", ""),
    ] {
        dispositions.push(NegativeDisposition {
            scenario,
            disposition: completion_error_disposition(
                &oracle
                    .certify_sampled(context, sampled_outcome.clone(), population, seed)
                    .expect_err("empty sample identity must fail closed"),
            ),
        });
    }
    dispositions.push(NegativeDisposition {
        scenario: "aggregate-composition",
        disposition: completion_error_disposition(
            &oracle
                .certify_aggregate(context, vec![finite.clone(), finite.clone()])
                .expect_err("duplicate finite composition must fail closed"),
        ),
    });
    dispositions
}

const fn completion_error_disposition(error: &CompletionCertificationError) -> &'static str {
    match error {
        CompletionCertificationError::InvalidEvidence(_) => "InvalidEvidence",
        CompletionCertificationError::WrongEvidenceVariant => "WrongEvidenceVariant",
        CompletionCertificationError::ContextMismatch => "ContextMismatch",
        CompletionCertificationError::ClassificationMismatch => "ClassificationMismatch",
        CompletionCertificationError::CardinalityMismatch => "CardinalityMismatch",
        CompletionCertificationError::StrataMismatch => "StrataMismatch",
        CompletionCertificationError::ConstituentMismatch => "ConstituentMismatch",
        CompletionCertificationError::InvalidContext(_) => "InvalidContext",
    }
}
