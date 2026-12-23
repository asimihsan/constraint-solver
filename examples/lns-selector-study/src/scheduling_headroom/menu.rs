// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Deterministic exact-k candidate-menu construction for scheduling groups.

use std::collections::BTreeSet;

use constraint_solver_example_lns_employee_scheduling::{
    Instance, ScheduleQuality, Shift, schedule_problem,
};
use constraint_solver_lns::{
    CspProblem, DeterministicRng, RelatedVariables as _, ReservoirSampleExt as _,
    RunSetupEvaluation, VariableId,
};

use super::protocol::GroupSpec;
use super::types::{SetId, SetRole};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CandidateSet {
    id: SetId,
    role: SetRole,
    members: Vec<u32>,
}

impl CandidateSet {
    pub(super) const fn id(&self) -> &SetId {
        &self.id
    }

    pub(super) const fn role(&self) -> SetRole {
        self.role
    }

    pub(super) fn members(&self) -> &[u32] {
        &self.members
    }
}

pub(super) fn candidate_sets(
    instance: &Instance,
    group: &GroupSpec,
    root: &[Shift],
) -> Option<Vec<CandidateSet>> {
    let problem = schedule_problem(instance);
    let current = RunSetupEvaluation::evaluate(&problem, root.to_vec())
        .into_parts()
        .0;
    let destroy_size = group.exact_k;
    let mut ranked: Vec<_> = (0..group.legal_domain_size)
        .map(|slot| {
            let variable = VariableId(u32::try_from(slot).unwrap_or(u32::MAX));
            (
                std::cmp::Reverse(current.evaluation().conflicts().incidence(variable)),
                variable,
            )
        })
        .collect();
    ranked.sort();
    let incidence = canonical(
        ranked
            .iter()
            .take(destroy_size)
            .map(|entry| entry.1)
            .collect(),
    );
    let lexical = (0..destroy_size)
        .map(|slot| VariableId(u32::try_from(slot).unwrap_or(u32::MAX)))
        .collect::<Vec<_>>();
    let topology = topology_set(&problem, &ranked, destroy_size);
    let initial = vec![
        CandidateSet {
            id: SetId::new("incidence-current"),
            role: SetRole::DeterministicComparator,
            members: ids(&incidence),
        },
        CandidateSet {
            id: SetId::new("lexical-current"),
            role: SetRole::DeterministicComparator,
            members: ids(&lexical),
        },
        CandidateSet {
            id: SetId::new("topology-proposed"),
            role: SetRole::Proposed,
            members: ids(&topology),
        },
    ];
    let mut sets = Vec::new();
    let mut unique = BTreeSet::new();
    for set in initial {
        if unique.insert(set.members.clone()) {
            sets.push(set);
        }
    }
    append_uniform_sets(group, destroy_size, &mut sets, &mut unique).then_some(sets)
}

fn append_uniform_sets(
    group: &GroupSpec,
    destroy_size: usize,
    sets: &mut Vec<CandidateSet>,
    unique: &mut BTreeSet<Vec<u32>>,
) -> bool {
    let mut rng = DeterministicRng::with_stream(
        212_200_u64.saturating_add(u64::try_from(group.exact_k).unwrap_or(u64::MAX)),
        group.group.as_str(),
    );
    let legal: Vec<_> = (0..group.legal_domain_size)
        .map(|slot| VariableId(u32::try_from(slot).unwrap_or(u32::MAX)))
        .collect();
    let mut attempts = 0_u32;
    while sets.len() < 16 && attempts < 10_000 {
        attempts = attempts.saturating_add(1);
        let sample = legal
            .iter()
            .copied()
            .reservoir_sample(&mut rng, destroy_size);
        let members = ids(&canonical(sample));
        if unique.insert(members.clone()) {
            let comparator = sets
                .iter()
                .filter(|set| set.role == SetRole::DeterministicComparator)
                .count()
                < 2;
            sets.push(CandidateSet {
                id: SetId::new(if comparator {
                    format!("uniform-current-{:02}", sets.len())
                } else {
                    format!("uniform-proposed-{:02}", sets.len())
                }),
                role: if comparator {
                    SetRole::DeterministicComparator
                } else {
                    SetRole::Proposed
                },
                members,
            });
        }
    }
    sets.len() == 16
}

fn topology_set(
    problem: &CspProblem<Shift, ScheduleQuality>,
    ranked: &[(std::cmp::Reverse<u32>, VariableId)],
    destroy_size: usize,
) -> Vec<VariableId> {
    let seed = ranked.first().map_or(VariableId(0), |entry| entry.1);
    let mut related = Vec::new();
    problem.related(seed, &mut related);
    related.sort_by_key(|(variable, arity)| (std::cmp::Reverse(*arity), *variable));
    let mut selected = vec![seed];
    for variable in related
        .into_iter()
        .map(|item| item.0)
        .chain(ranked.iter().map(|item| item.1))
    {
        if selected.len() == destroy_size {
            break;
        }
        if !selected.contains(&variable) {
            selected.push(variable);
        }
    }
    canonical(selected)
}

fn canonical(mut members: Vec<VariableId>) -> Vec<VariableId> {
    members.sort();
    members.dedup();
    members
}

fn ids(members: &[VariableId]) -> Vec<u32> {
    members.iter().map(|variable| variable.0).collect()
}
