# Constraint Solver

The workspace contains solver libraries and integration tests.

- Finite-search traverses finite assignment domains deterministically.
- Fixed-point provides fixed-point operations for solver arithmetic.
- Model defines the types used to describe and evaluate solver problems.
- Core implements generic reversible search, repair and typed evidence.
- Policy comparison runs reproducible operator experiments against synthetic fixtures.
- LNS provides the local-search kernel, with separate configuration and evidence crates.
- The Pumpkin backend implements finite-domain searches and candidate selection using
  the upstream Pumpkin libraries, licensed under MIT or Apache-2.0.
- The conflict-graph backend solves finite-domain problems with graph-based propagation.

## Run a solver

The pinned Rust toolchain is 1.100.1. The synthetic diagram example runs both
selection lanes and writes a JSON report.

```sh
cargo run --locked --release -p constraint-solver-example-diagram-synthetic
```

Run the workspace with Cargo Nextest 0.9.152 to isolate tests that count
process-wide allocations. Run doctests separately.

```sh
cargo install --locked cargo-nextest --version 0.9.152
cargo nextest run --locked --workspace --all-features --cargo-profile test-release
cargo test --locked --workspace --all-features --profile test-release --doc
```

## Finite-search API

The visitor receives borrowed tuples in ordinal order, with the last axis varying fastest. An axis of size zero yields no tuples. A zero-axis domain contains one empty tuple.

```rust
use constraint_solver_finite_search::{VisitOutcome, visit_assignments};
use std::{convert::Infallible, ops::ControlFlow};

let mut tuples = Vec::new();
let report = visit_assignments(&[2, 2], None, |tuple, _changed_axis| {
    tuples.push(tuple.to_vec());
    Ok::<_, Infallible>(ControlFlow::<()>::Continue(()))
}).unwrap();

assert_eq!(report.outcome, VisitOutcome::Exhausted);
assert_eq!(tuples, [vec![0, 0], vec![0, 1], vec![1, 0], vec![1, 1]]);
```

The crate also exposes prefix pruning, bounded directed acyclic graph operations, and lexicographic selection. Run `bash scripts/check-finite-search-verus` with Mise, rustup and Python 3.11 or newer to reproduce the pinned proofs and their negative controls. The locked Verus profile provides Linux and macOS ARM64 builds.

The source is licensed under MPL-2.0. See LICENSE and the file headers.
