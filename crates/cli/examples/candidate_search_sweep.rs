// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Write normalized fixtures for the planted connected binary CSP sweep.

use std::{error::Error, ffi::OsString, fs, io, path::PathBuf};

use constraint_solver_cli::candidate_replay::{CandidateSelectionReplay, ReplayProvenance};
use constraint_solver_core::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem,
};
use serde::{Deserialize, Serialize};

const ITEMS: usize = 8;
const WIDTH: usize = 4;
const EDGE_COUNTS: [usize; 3] = [7, 14, 21];
const FORBIDDEN_COUNTS: [usize; 3] = [4, 8, 12];

#[derive(Serialize)]
struct SweepCell {
    model: String,
    seed: u64,
    constrained_pairs: usize,
    forbidden_per_pair: usize,
}

// Fixed synthetic plans keep benchmark input independent of generator changes.
#[derive(Deserialize)]
struct SweepPlan {
    seed: u64,
    #[cfg(test)]
    planted: [usize; ITEMS],
    edges: Vec<SweepEdge>,
}

#[derive(Deserialize)]
struct SweepEdge {
    left: usize,
    right: usize,
    forbidden: Vec<[usize; 2]>,
}

fn plans() -> serde_json::Result<Vec<SweepPlan>> {
    serde_json::from_str(include_str!("candidate_search_sweep_plans.json"))
}

#[expect(
    clippy::create_dir,
    reason = "fixture generation must exclusively create a new output directory"
)]
fn main() -> Result<(), Box<dyn Error>> {
    let output = match std::env::args_os()
        .skip(1)
        .collect::<Vec<OsString>>()
        .as_slice()
    {
        [path] => PathBuf::from(path),
        _ => return Err(io::Error::other("usage: candidate_search_sweep OUTPUT_DIRECTORY").into()),
    };
    let plans = plans()?;
    fs::create_dir(&output)?;
    let mut cells = Vec::new();
    for plan in &plans {
        let seed = plan.seed;
        for constrained_pairs in EDGE_COUNTS {
            for forbidden_per_pair in FORBIDDEN_COUNTS {
                let name = format!("d{constrained_pairs:02}-t{forbidden_per_pair:02}-seed{seed}");
                let problem = generate(&name, plan, constrained_pairs, forbidden_per_pair);
                let replay = CandidateSelectionReplay::new(
                    problem,
                    ReplayProvenance::SyntheticGenerated {
                        generator: "crates/cli/examples/candidate_search_sweep.rs".to_owned(),
                        fixture: name.clone(),
                    },
                )?;
                let model = format!("{name}.json");
                fs::write(output.join(&model), replay.to_json()?)?;
                cells.push(SweepCell {
                    model,
                    seed,
                    constrained_pairs,
                    forbidden_per_pair,
                });
            }
        }
    }
    fs::write(
        output.join("sweep.json"),
        serde_json::to_vec_pretty(&cells)?,
    )?;
    Ok(())
}

fn generate(
    name: &str,
    plan: &SweepPlan,
    constrained_pairs: usize,
    forbidden_per_pair: usize,
) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new(name).with_items((0..ITEMS).map(|item| {
        CandidateSelectionItem::new(
            item_name(item),
            (0..WIDTH)
                .map(|value| CandidateSelectionCandidate::new(value_name(value)))
                .collect(),
        )
    }));
    // The shared relation of each nested cell is a prefix of one saved plan.
    for edge in plan.edges.iter().take(constrained_pairs) {
        for &[left_value, right_value] in edge.forbidden.iter().take(forbidden_per_pair) {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(item_name(edge.left), value_name(left_value)),
                CandidateRef::new(item_name(edge.right), value_name(right_value)),
            ));
        }
    }
    problem
}

fn item_name(item: usize) -> String {
    format!("x{item}")
}

fn value_name(value: usize) -> String {
    format!("v{value}")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        EDGE_COUNTS, FORBIDDEN_COUNTS, ITEMS, WIDTH, generate, item_name, plans, value_name,
    };

    #[test]
    fn sweep_has_exact_connected_relations_and_preserves_its_planted_solution()
    -> serde_json::Result<()> {
        let plans = plans()?;
        assert_eq!(
            plans.iter().map(|plan| plan.seed).collect::<Vec<_>>(),
            [238, 239, 240]
        );
        for plan in &plans {
            for edge_count in EDGE_COUNTS {
                for forbidden_count in FORBIDDEN_COUNTS {
                    let problem = generate("checked", plan, edge_count, forbidden_count);
                    assert_eq!(problem.items.len(), ITEMS);
                    assert!(
                        problem
                            .items
                            .iter()
                            .all(|item| item.candidates.len() == WIDTH)
                    );
                    let mut pairs = BTreeMap::new();
                    for conflict in &problem.conflicts {
                        let left = &conflict.left;
                        let right = &conflict.right;
                        let left_selected = (0..ITEMS).any(|item| {
                            left.item.as_ref() == item_name(item)
                                && left.candidate.as_ref() == value_name(plan.planted[item])
                        });
                        let right_selected = (0..ITEMS).any(|item| {
                            right.item.as_ref() == item_name(item)
                                && right.candidate.as_ref() == value_name(plan.planted[item])
                        });
                        assert!(!(left_selected && right_selected));
                        *pairs
                            .entry((left.item.as_ref(), right.item.as_ref()))
                            .or_insert(0) += 1;
                    }
                    assert_eq!(pairs.len(), edge_count);
                    assert!(pairs.values().all(|&count| count == forbidden_count));
                    for left in 0..ITEMS - 1 {
                        assert!(pairs.contains_key(&(
                            item_name(left).as_str(),
                            item_name(left + 1).as_str()
                        )));
                    }
                    assert_eq!(
                        problem,
                        generate("checked", plan, edge_count, forbidden_count)
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn shared_edges_and_relations_are_nested_across_the_sweep() -> serde_json::Result<()> {
        for plan in &plans()? {
            for forbidden_count in FORBIDDEN_COUNTS {
                for sizes in EDGE_COUNTS.windows(2) {
                    let smaller = generate("shared", plan, sizes[0], forbidden_count);
                    let larger = generate("shared", plan, sizes[1], forbidden_count);
                    assert!(larger.conflicts.starts_with(&smaller.conflicts));
                }
            }
            for edge_count in EDGE_COUNTS {
                for sizes in FORBIDDEN_COUNTS.windows(2) {
                    let smaller = generate("shared", plan, edge_count, sizes[0]);
                    let larger = generate("shared", plan, edge_count, sizes[1]);
                    for (small, large) in smaller
                        .conflicts
                        .chunks_exact(sizes[0])
                        .zip(larger.conflicts.chunks_exact(sizes[1]))
                    {
                        assert!(large.starts_with(small));
                    }
                }
            }
        }
        Ok(())
    }
}
