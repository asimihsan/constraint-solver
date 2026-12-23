// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn assert_large_domain_alignment(legal: Vec<VariableId>, bound: usize) {
    let expected = [legal[1], legal[15], legal[39]];
    let rows = legal
        .iter()
        .rev()
        .copied()
        .map(|variable| {
            let score = expected
                .iter()
                .position(|selected| *selected == variable)
                .map_or(0.0_f64, |position| {
                    [100.0_f64, 101.0_f64, 102.0_f64][position]
                });
            VariableScoreRow::new(variable, score)
        })
        .collect();
    let problem = CountingProblem::new();
    let current = evaluated(&problem, legal, bound);
    let scorer = ready(ScriptedScorer::scores(rows));
    let mut workspace = ScoredSelectionWorkspace::new(Vec::new());

    let Observed::Selected { ids, .. } =
        run_scoring(&problem, &current, &scorer, expected.len(), &mut workspace)
    else {
        panic!("complete large-domain rows select")
    };
    assert_eq!(ids, expected);
}

#[test]
fn indexed_domain_retains_declared_positions_during_row_alignment() {
    let legal = (0_u32..40)
        .map(|position| VariableId((position * 17).rem_euclid(41)))
        .collect();
    assert_large_domain_alignment(legal, 41);
}

#[test]
fn sparse_sorted_domain_retains_declared_positions_during_row_alignment() {
    let legal = (0_u32..40)
        .map(|position| VariableId((position * 17).rem_euclid(41) * 200))
        .collect();
    assert_large_domain_alignment(legal, 8_001);
}
