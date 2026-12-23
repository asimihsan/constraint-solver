// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Focused graph-colouring proofs for composite policy projection and order.

use std::{cell::RefCell, rc::Rc};

use constraint_solver_example_lns_graph_coloring::{
    ColourConfiguration, GraphColouring, colour, instances::queen, monochrome_start,
};
use constraint_solver_lns::{
    ConflictedK, LifecycleEventFor, NoPolicy, PolicyState, ReadOnlyPolicy, RecordingRecorder,
    SearchPolicyState,
};

struct OrderPolicy {
    label: &'static str,
    observations: Rc<RefCell<Vec<&'static str>>>,
}

impl ReadOnlyPolicy for OrderPolicy {
    type View = ();

    fn view(&self) -> &Self::View {
        &()
    }
}

impl PolicyState<ColourConfiguration, GraphColouring> for OrderPolicy {
    fn observe(&mut self, _event: &LifecycleEventFor<ColourConfiguration, GraphColouring>) {
        self.observations.borrow_mut().push(self.label);
    }
}

#[test]
fn composite_dispatches_destroy_then_portfolio_for_each_real_event() {
    let problem = GraphColouring::new(queen(4), 3);
    let initial = monochrome_start(problem.graph().order());
    let result = colour()
        .problem(problem)
        .initial(initial)
        .selector(ConflictedK)
        .destroy_vertices(1)
        .iterations(1)
        .seed(71)
        .recorder(RecordingRecorder::default())
        .call();
    let observations = Rc::new(RefCell::new(Vec::new()));
    let mut state = SearchPolicyState::new(
        OrderPolicy {
            label: "destroy",
            observations: Rc::clone(&observations),
        },
        OrderPolicy {
            label: "portfolio",
            observations: Rc::clone(&observations),
        },
    );

    for event in result.recorder().events() {
        state.observe(event);
    }

    let observed = observations.borrow();
    assert_eq!(observed.len(), result.recorder().events().len() * 2);
    assert!(
        observed
            .as_chunks::<2>()
            .0
            .iter()
            .all(|pair| *pair == ["destroy", "portfolio"])
    );
}

#[test]
fn no_policy_remains_an_explicit_empty_portfolio_child() {
    let state = SearchPolicyState::new(NoPolicy, NoPolicy);
    assert_eq!(state.view().destroy(), &());
    assert_eq!(state.view().portfolio(), &());
}
