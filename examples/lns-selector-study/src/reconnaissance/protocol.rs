// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Readable frozen protocol and direct structural validation.

use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_nqueens_permutation::permutation_phase_work_budget;
use constraint_solver_lns::{CountedWorkSpec, DestroySize, PhaseWorkRemaining};
use serde::{Deserialize, Serialize};

use crate::StudyBudget as _;
use crate::fixtures::rectangles::ClusteredRectangles;

use super::{
    AllowedTerminal, CheckedEndpointField, DestroySetId, ExactDestroySet, FamilyPhaseCeiling,
    FixtureFamily, FixtureId, ProvenanceSource, RepairStream, SevenPhaseCeiling, TrialContract,
};

const VERSION: &str = "destroy-set-reconnaissance-v1";
const CHECKED_IN: &str =
    include_str!("../../benchmarks/destroy-set-reconnaissance-v1.toml");

/// One exact candidate set and every frozen source that proposed it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateSetDeclaration {
    label: DestroySetId,
    sources: Vec<ProvenanceSource>,
    members: Vec<u32>,
    proposed_orders: Vec<Vec<u32>>,
    deterministic_comparator: bool,
}
#[expect(
    missing_docs,
    reason = "getter names mirror the documented manifest fields"
)]
impl CandidateSetDeclaration {
    /// Canonical membership identity.
    #[must_use]
    pub fn label(&self) -> &DestroySetId {
        &self.label
    }
    #[must_use]
    pub fn sources(&self) -> &[ProvenanceSource] {
        &self.sources
    }
    #[must_use]
    pub fn members(&self) -> &[u32] {
        &self.members
    }
    #[must_use]
    pub fn proposed_orders(&self) -> &[Vec<u32>] {
        &self.proposed_orders
    }
    #[must_use]
    pub const fn deterministic_comparator(&self) -> bool {
        self.deterministic_comparator
    }
}

/// One readable root, exact cardinality, and bounded candidate menu.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureDeclaration {
    fixture_id: FixtureId,
    family: FixtureFamily,
    root_values: Vec<Vec<i32>>,
    legal_domain: Vec<u32>,
    exact_k: usize,
    expected_witness_set: Option<Vec<u32>>,
    candidate_sets: Vec<CandidateSetDeclaration>,
}
#[expect(
    missing_docs,
    reason = "getter names mirror the documented manifest fields"
)]
impl FixtureDeclaration {
    /// Stable readable fixture identity.
    #[must_use]
    pub fn fixture_id(&self) -> &FixtureId {
        &self.fixture_id
    }
    #[must_use]
    pub const fn family(&self) -> FixtureFamily {
        self.family
    }
    #[must_use]
    pub fn root_values(&self) -> &[Vec<i32>] {
        &self.root_values
    }
    #[must_use]
    pub fn legal_domain(&self) -> &[u32] {
        &self.legal_domain
    }
    #[must_use]
    pub const fn exact_k(&self) -> usize {
        self.exact_k
    }
    #[must_use]
    pub fn expected_witness_set(&self) -> Option<&[u32]> {
        self.expected_witness_set.as_deref()
    }
    #[must_use]
    pub fn candidate_sets(&self) -> &[CandidateSetDeclaration] {
        &self.candidate_sets
    }
}

/// Validated frozen destroy-set mechanics protocol.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ReconnaissanceProtocol {
    version: String,
    max_iterations_per_trial: u64,
    trial_contract: TrialContract,
    phase_ceilings: Vec<FamilyPhaseCeiling>,
    selection_streams: Vec<RepairStream>,
    confirmation_streams: Vec<RepairStream>,
    fixtures: Vec<FixtureDeclaration>,
}
#[expect(
    missing_docs,
    reason = "getter names mirror the documented manifest fields"
)]
impl ReconnaissanceProtocol {
    /// Readable protocol version.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }
    #[must_use]
    pub const fn max_iterations_per_trial(&self) -> u64 {
        self.max_iterations_per_trial
    }
    #[must_use]
    pub const fn trial_contract(&self) -> &TrialContract {
        &self.trial_contract
    }
    #[must_use]
    pub fn phase_ceilings(&self) -> &[FamilyPhaseCeiling] {
        &self.phase_ceilings
    }
    #[must_use]
    pub fn selection_streams(&self) -> &[RepairStream] {
        &self.selection_streams
    }
    #[must_use]
    pub fn confirmation_streams(&self) -> &[RepairStream] {
        &self.confirmation_streams
    }
    #[must_use]
    pub fn fixtures(&self) -> &[FixtureDeclaration] {
        &self.fixtures
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProtocol {
    version: String,
    max_iterations_per_trial: u64,
    trial_contract: TrialContract,
    phase_ceilings: Vec<FamilyPhaseCeiling>,
    selection_streams: Vec<RepairStream>,
    confirmation_streams: Vec<RepairStream>,
    fixtures: Vec<FixtureDeclaration>,
}
impl From<RawProtocol> for ReconnaissanceProtocol {
    fn from(raw: RawProtocol) -> Self {
        Self {
            version: raw.version,
            max_iterations_per_trial: raw.max_iterations_per_trial,
            trial_contract: raw.trial_contract,
            phase_ceilings: raw.phase_ceilings,
            selection_streams: raw.selection_streams,
            confirmation_streams: raw.confirmation_streams,
            fixtures: raw.fixtures,
        }
    }
}

/// Direct protocol validation failure.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ProtocolError {
    /// TOML could not be decoded.
    #[error("Reconnaissance protocol TOML is invalid: {0}")]
    Decode(String),
    /// A declared structural contract is invalid.
    #[error("Reconnaissance protocol structure is invalid: {0}")]
    Invalid(String),
}

/// Parses and structurally validates the checked-in protocol.
pub fn checked_in_protocol() -> Result<ReconnaissanceProtocol, ProtocolError> {
    let raw: RawProtocol =
        toml::from_str(CHECKED_IN).map_err(|cause| ProtocolError::Decode(cause.to_string()))?;
    let protocol = ReconnaissanceProtocol::from(raw);
    validate(&protocol)?;
    Ok(protocol)
}

fn validate(protocol: &ReconnaissanceProtocol) -> Result<(), ProtocolError> {
    if protocol.version != VERSION {
        return Err(invalid("unexpected reconnaissance protocol version"));
    }
    validate_trial_contract(&protocol.trial_contract)?;
    let iterations = NonZeroU64::new(protocol.max_iterations_per_trial)
        .ok_or_else(|| invalid("trial ceiling is zero"))?;
    if protocol.fixtures.is_empty() {
        return Err(invalid("fixture manifest is empty"));
    }
    validate_streams(protocol)?;
    let mut fixture_ids = BTreeSet::new();
    for fixture in &protocol.fixtures {
        if fixture.fixture_id.as_str().is_empty() || !fixture_ids.insert(fixture.fixture_id.clone())
        {
            return Err(invalid("fixture identities must be non-empty and unique"));
        }
        validate_fixture(fixture)?;
    }
    validate_expected_rows(protocol)?;
    validate_phase_ceilings(protocol, iterations)
}

fn validate_trial_contract(contract: &TrialContract) -> Result<(), ProtocolError> {
    if contract.immediate_identical_replays_per_row != 1 {
        return Err(invalid(
            "this protocol requires one immediate identical replay per row",
        ));
    }
    if contract.expected_rows == 0 || contract.checked_target_violations != 0 {
        return Err(invalid(
            "expected rows must be nonzero and checked target must be zero",
        ));
    }
    let allowed: BTreeSet<_> = contract.allowed_terminals.iter().copied().collect();
    if allowed
        != BTreeSet::from([
            AllowedTerminal::TargetReached,
            AllowedTerminal::BudgetExhausted,
        ])
        || allowed.len() != contract.allowed_terminals.len()
    {
        return Err(invalid(
            "allowed terminals must be the two checked endpoints",
        ));
    }
    let fields: BTreeSet<_> = contract.checked_endpoint_fields.iter().copied().collect();
    if fields
        != BTreeSet::from([
            CheckedEndpointField::ReachedTarget,
            CheckedEndpointField::BestViolations,
            CheckedEndpointField::Iterations,
        ])
        || fields.len() != contract.checked_endpoint_fields.len()
    {
        return Err(invalid(
            "checked endpoint fields are incomplete or duplicated",
        ));
    }
    Ok(())
}

fn validate_streams(protocol: &ReconnaissanceProtocol) -> Result<(), ProtocolError> {
    if protocol.selection_streams.len() < 4 || protocol.confirmation_streams.len() < 4 {
        return Err(invalid("each split requires at least four streams"));
    }
    if protocol
        .selection_streams
        .iter()
        .chain(&protocol.confirmation_streams)
        .any(|stream| stream.label.is_empty())
    {
        return Err(invalid("stream labels must be non-empty"));
    }
    let selection: BTreeSet<_> = protocol.selection_streams.iter().collect();
    let confirmation: BTreeSet<_> = protocol.confirmation_streams.iter().collect();
    if selection.len() != protocol.selection_streams.len()
        || confirmation.len() != protocol.confirmation_streams.len()
        || !selection.is_disjoint(&confirmation)
    {
        return Err(invalid(
            "selection and confirmation streams must be distinct and disjoint",
        ));
    }
    Ok(())
}

fn validate_fixture(fixture: &FixtureDeclaration) -> Result<(), ProtocolError> {
    let expected_id = match fixture.family {
        FixtureFamily::AnchoredThree => "anchored-three",
        FixtureFamily::PermutationNqueens => "permutation-nqueens-8",
        FixtureFamily::ClusteredRectangles => "clustered-rectangles-12",
    };
    if fixture.fixture_id.as_str() != expected_id {
        return Err(invalid(format!(
            "{:?} has stale fixture identity {}",
            fixture.family, fixture.fixture_id
        )));
    }
    if fixture.candidate_sets.is_empty() {
        return Err(invalid(format!(
            "{} candidate menu is empty",
            fixture.fixture_id
        )));
    }
    if fixture.legal_domain.len() < fixture.exact_k || fixture.exact_k == 0 {
        return Err(invalid(format!(
            "{} has an impossible exact k",
            fixture.fixture_id
        )));
    }
    let width = match fixture.family {
        FixtureFamily::PermutationNqueens => 1,
        FixtureFamily::AnchoredThree | FixtureFamily::ClusteredRectangles => 2,
    };
    if fixture.root_values.len() != fixture.legal_domain.len()
        || fixture.root_values.iter().any(|value| value.len() != width)
    {
        return Err(invalid(format!(
            "{} root shape differs from its family/domain",
            fixture.fixture_id
        )));
    }
    let mut labels = BTreeSet::new();
    for declared in &fixture.candidate_sets {
        if declared.sources.is_empty()
            || declared
                .sources
                .iter()
                .any(|source| source.as_str().is_empty())
        {
            return Err(invalid(format!(
                "{} candidate {} has no readable provenance",
                fixture.fixture_id, declared.label
            )));
        }
        let exact = ExactDestroySet::try_new(
            declared.members.clone(),
            &fixture.legal_domain,
            fixture.exact_k,
        )
        .map_err(|cause| invalid(format!("{}: {cause}", fixture.fixture_id)))?;
        if exact.label() != declared.label.as_str() || !labels.insert(declared.label.clone()) {
            return Err(invalid(format!(
                "{} has a stale or duplicate candidate label",
                fixture.fixture_id
            )));
        }
        if declared.proposed_orders.len() != declared.sources.len() {
            return Err(invalid(format!(
                "{} candidate {} has unaligned sources/proposals",
                fixture.fixture_id, declared.label
            )));
        }
        for proposed in &declared.proposed_orders {
            let proposal =
                ExactDestroySet::try_new(proposed.clone(), &fixture.legal_domain, fixture.exact_k)
                    .map_err(|cause| invalid(format!("{}: {cause}", fixture.fixture_id)))?;
            if proposal.label() != declared.label.as_str() {
                return Err(invalid(format!(
                    "{} candidate {} proposal changes membership",
                    fixture.fixture_id, declared.label
                )));
            }
        }
    }
    Ok(())
}

fn validate_expected_rows(protocol: &ReconnaissanceProtocol) -> Result<(), ProtocolError> {
    let selection_rows = protocol
        .fixtures
        .iter()
        .map(|fixture| fixture.candidate_sets.len() * protocol.selection_streams.len())
        .sum::<usize>();
    let mut possible = BTreeSet::from([selection_rows]);
    for fixture in &protocol.fixtures {
        let comparators = fixture
            .candidate_sets
            .iter()
            .filter(|candidate| candidate.deterministic_comparator)
            .count();
        let selected_options: BTreeSet<_> = fixture
            .candidate_sets
            .iter()
            .map(|candidate| comparators + usize::from(!candidate.deterministic_comparator))
            .collect();
        possible = possible
            .iter()
            .flat_map(|subtotal| {
                selected_options
                    .iter()
                    .map(move |sets| subtotal + sets * protocol.confirmation_streams.len())
            })
            .collect();
    }
    if !possible.contains(&protocol.trial_contract.expected_rows) {
        return Err(invalid(
            "expected row count is impossible for the declared menus",
        ));
    }
    Ok(())
}

fn validate_phase_ceilings(
    protocol: &ReconnaissanceProtocol,
    iterations: NonZeroU64,
) -> Result<(), ProtocolError> {
    let fixtures: BTreeMap<_, _> = protocol
        .fixtures
        .iter()
        .map(|item| (item.family, item))
        .collect();
    if fixtures.len() != protocol.fixtures.len() {
        return Err(invalid("one fixture per family is required"));
    }
    let declared: BTreeMap<_, _> = protocol
        .phase_ceilings
        .iter()
        .map(|item| (item.family, item))
        .collect();
    if declared.len() != protocol.phase_ceilings.len() || declared.len() != fixtures.len() {
        return Err(invalid(
            "phase ceilings must name every family exactly once",
        ));
    }
    for (family, fixture) in fixtures {
        let projection = declared
            .get(&family)
            .ok_or_else(|| invalid(format!("{family:?} has no phase ceiling")))?;
        if projection.legal_domain_size != fixture.legal_domain.len()
            || projection.exact_k != fixture.exact_k
        {
            return Err(invalid(format!("{family:?} phase inputs are stale")));
        }
        if projection.ceiling != projected_family_ceiling(family, fixture, iterations)? {
            return Err(invalid(format!("{family:?} seven-phase ceiling is stale")));
        }
    }
    Ok(())
}

fn projected_family_ceiling(
    family: FixtureFamily,
    fixture: &FixtureDeclaration,
    iterations: NonZeroU64,
) -> Result<SevenPhaseCeiling, ProtocolError> {
    let remaining = match family {
        FixtureFamily::AnchoredThree => ClusteredRectangles::anchored_three()
            .phase_work_budget(iterations.get(), fixture.exact_k)
            .remaining(),
        FixtureFamily::ClusteredRectangles => ClusteredRectangles::study_fixture()
            .phase_work_budget(iterations.get(), fixture.exact_k)
            .remaining(),
        FixtureFamily::PermutationNqueens => {
            let side = u8::try_from(fixture.legal_domain.len())
                .map_err(|_conversion| invalid("n-queens side does not fit u8"))?;
            let exact_k = NonZeroUsize::new(fixture.exact_k)
                .ok_or_else(|| invalid("n-queens exact k is zero"))?;
            permutation_phase_work_budget(side, DestroySize::new(exact_k), iterations).remaining()
        }
    };
    Ok(ceiling_from_remaining(&remaining))
}

fn ceiling_from_remaining(remaining: &PhaseWorkRemaining<CountedWorkSpec>) -> SevenPhaseCeiling {
    SevenPhaseCeiling {
        selection: remaining.selection().0,
        realization: remaining.realization().0,
        repair_construction: remaining.repair_construction().0,
        backend: remaining.backend().0,
        materialization: remaining.materialization().0,
        evaluation: remaining.evaluation().0,
        validation: remaining.validation().0,
    }
}

fn invalid(detail: impl Into<String>) -> ProtocolError {
    ProtocolError::Invalid(detail.into())
}
