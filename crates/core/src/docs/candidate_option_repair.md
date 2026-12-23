# Candidate-Option Repair

Candidate-option repair is useful when a domain can enumerate a small set of
choices for each thing it may change.

A familiar example is label placement in a diagram:

- An **item** is a thing that needs one choice, such as a label or a route.
- A **candidate** is one possible choice for an item, such as a label box or a
  route path.
- A **hard conflict** says two candidates cannot both be selected, such as two
  labels that overlap.
- A **soft cost** says one candidate is less desirable than another, such as a
  longer route or a label farther from its anchor.

The generic solver model for this is [`CandidateSelectionProblem`]. It asks the
backend to choose exactly one candidate for every item, avoid hard conflicts,
and minimize the soft costs it understands.

Soft costs can be unary or k-ary tuple interactions:

- A unary cost applies when one candidate is selected.
- A tuple cost applies when every candidate in a specific tuple is selected.

Tuple costs are useful when the preference belongs to an interaction, not to
any candidate alone. For example, a placement candidate and a route candidate
might be a good arity-2 tuple even though neither option is always best by
itself; larger tuples can describe combinations across several local decisions.
These costs are still only surrogate search guidance. If a combination is
impossible, use a hard conflict, a domain validator, or a coherent compound
candidate instead of a very large soft penalty.

## What Is A Neighborhood?

A solver often cannot afford to reconsider every choice in a large problem at
once. Instead, it looks near the current solution. The word **neighborhood**
means "the part of the current solution we are willing to change now."

For example, in a diagram:

- one neighborhood might contain a label and the route it overlaps;
- another might contain all labels touching one congested corridor;
- another might contain a rejected route plus nearby accepted routes.

Large Neighborhood Search (LNS) is the strategy of repeatedly choosing such a
neighborhood, temporarily relaxing those choices, and asking a repair method to
find better choices for that limited area. The neighborhood is "large" compared
with a single local move, but still much smaller than the whole problem.

Constraint Programming (CP) is one useful repair method. CP takes the relaxed
choices, hard constraints, soft costs, and a deterministic budget, then searches
for a compatible assignment inside the neighborhood. The rest of the current
solution is treated as context, not as something the repair is allowed to
change.

## Repair In LNS

In this crate, the selected part of the solution is represented by a
[`NeighborhoodScope`].

The scope has two important domain-entity sets:

- **Free entities** may change during this repair attempt.
- **Frozen entities** stay fixed while the free entities are repaired.
  Ordinary candidate-option repair uses their choices from the reference
  assignment.

For ordinary candidate-option repair, those free entities are also the
candidate-selection **decision items** assigned by the backend. Compound repair
can split the two ideas:

- **Decision items** are solver-visible exact-one choices.
- **Changed domain entities** are the semantic objects a selected candidate may
  mutate after the domain applies the repair.

For example, a synthetic decision item `local-repair:17` can offer candidates
such as `keep`, `move-a`, or `move-a-and-reroute-b`. The selected candidate may
change several free domain entities, but the backend assignment is still keyed
by the synthetic decision item.

The domain supplies the full option model and a reference assignment.
Ordinary LNS repair uses the current assignment. A caller that freezes
choices against run start supplies that assignment explicitly.
[`CandidateSelectionRepairAssembly`] validates those inputs and derives a
smaller repair model containing only the decision items for the repair attempt.
If a free decision candidate conflicts with a frozen choice from the reference
assignment, the assembly removes the candidate and records typed pruning
evidence. If that would leave a decision item with no candidates,
validation fails with a typed diagnostic instead of building an
under-constrained or misleading subproblem.

## Compound Candidates

Use compound candidates when one solver choice should stand for a complete
coherent local repair rather than a Cartesian product of artifacts that may not
be mutually valid. A compound candidate carries explicit metadata for the
domain entities it may change, plus source labels and dirty regions useful for
debugging. Core still does not interpret those entities. It validates that every
metadata record points at a candidate in the full source model, then keeps only
metadata for candidates that survive decision scoping and frozen-context pruning.
When an explicit decision scope is supplied, metadata is required only for those
final scoped/pruned candidates. Changed-entity metadata is checked only for
retained candidates, and those changed entities must be inside the free domain
scope.

Compound candidates are local repair choices. They are not K-best repair pools,
not persistent archive entries, and not recombination units for a genetic
algorithm.

## Repair Candidate Pools

A repair backend may return a short-lived pool of candidate assignments for one
repair attempt. This lets LNS apply each candidate to the domain, recompute the
authoritative score, undo the trial, and then choose the best accepted
candidate by domain evidence rather than by the backend's surrogate score
alone.

The default [`RepairPoolOptions`] requests up to 8 distinct candidates using
canonical score-plus-assignment ordering. Assignment-value, pair-choice, and
Hamming-distance coverage requires an explicit `AssignmentCoverage` policy;
read the experimental-cost warning below before considering that opt-in.
Backends that cannot produce a real
pool may still return one assignment with typed
`single-candidate` or `unsupported` pool evidence. The small
candidate-selection backend returns deterministic top-K solutions for tiny
proof and DX fixtures.

Pool candidates are ranked by backend score and stable public assignment IDs,
then scoped to the repair decision items. Duplicate scoped assignments are
removed before LNS evaluation. Each retained candidate carries a deterministic
repair-candidate ID, backend rank, and assignment fingerprint so observability,
reward ledgers, or offline trace exports can join backend alternatives to
post-apply domain outcomes without parsing assignment maps.
Structured LNS candidate observability rows and their JSONL, trace, and compact
log projections preserve these join keys.

Repair pools are not complete state archives. They are local assignment
alternatives for the current repair attempt. Best-state restoration controls
which mutable domain state is returned at the end of an LNS run. The
complete-state archive stores a small bounded set of accepted domain snapshots
across a run and may restart search from one of those states after
non-improving iterations. It still stores whole coherent states, not local pool
candidates.

## Ownership Boundary

The domain owns:

- generating candidates;
- geometry, routing, calendars, capacities, or other product concepts;
- deciding which neighborhood to repair;
- applying a repair assignment to domain state;
- recomputing the authoritative domain score.

The solver owns:

- checking the generic candidate-option model;
- deriving the scoped repair model;
- carrying frozen choices from the reference assignment;
- pruning against frozen context;
- recording typed repair evidence;
- calling repair backends through [`RepairSubproblem`].

This boundary matters. A diagram application can use Dijkstra, Manhattan
routing, port geometry, and renderer-specific evidence without making
`constraint-solver-core` a diagram library.

## API Flow

The ordinary flow is:

1. Build a full [`CandidateSelectionProblem`].
2. Build a [`NeighborhoodScope`] for the current LNS neighborhood.
3. Build a [`CandidateSelectionRepairAssembly`] request.
4. Call [`CandidateSelectionRepairAssembly::validate`] or
   [`CandidateSelectionRepairAssembly::validate_with_validators`].
5. Use the returned [`ValidatedCandidateSelectionRepairAssembly`] to emit a
   [`RepairAssembly`] or hot-path [`RepairSubproblem`].

The validated type is deliberate. Construction proves required fields were
supplied. Validation proves that the runtime model, scope, reference
assignment, frozen-context pruning, and optional domain callbacks are coherent.

```ignore
use constraint_solver_core::{
    CandidateSelectionRepairAssembly, CpSolveBudget, RepairEvidence, RepairMode,
    RepairPoolOptions,
};

let subproblem = CandidateSelectionRepairAssembly::builder()
    .problem(full_option_model)
    .reference_assignment(current_assignment)
    .scope(neighborhood_scope)
    .mode(RepairMode::BoundedImprovement)
    .budget(CpSolveBudget::assignment_limit(256))
    .repair_pool(RepairPoolOptions::default())
    .evidence(vec![RepairEvidence::domain_label("route-options")])
    .build()
    .validate_with_validators(&[&domain_geometry_validator])?
    .assemble_subproblem(current_score);
# Ok::<_, Box<dyn std::error::Error>>(())
```

Pool defaults retain canonical assignment order. The experimental
`AssignmentCoverage` policy favors representing more decision choices among
retained assignments with equal objective costs. Its extra retention work can
increase solve time and allocations. Measure those costs with the calling
domain's end-to-end workload before opting in.

For compound repair, supply explicit decision items and metadata. The builder
reads the reference assignment only for frozen decision items. This example
supplies an empty frozen decision list, so it reads no frozen choices.

```ignore
use constraint_solver_core::{
    CandidateRef, CandidateSelectionRepairAssembly, CompoundRepairCandidate,
    EntityId,
};

let subproblem = CandidateSelectionRepairAssembly::builder()
    .problem(compound_option_model)
    .reference_assignment(current_assignment)
    .scope(domain_neighborhood_scope)
    .decision_items(vec!["local-repair:17".into()])
    .frozen_decision_items(Vec::new())
    .compound_candidates(vec![
        CompoundRepairCandidate::new(
            CandidateRef::new("local-repair:17", "move-a-and-repair-b"),
            vec![EntityId::from("box:a"), EntityId::from("route:b")],
        ),
    ])
    .build()
    .validate()?
    .assemble_subproblem(current_score);
# Ok::<_, Box<dyn std::error::Error>>(())
```

## Domain Validators

The generic model can check candidate IDs, conflicts, costs, scope membership,
and choices in the reference assignment. It cannot check domain facts it does not know about,
such as whether every route candidate has geometry metadata or whether every
label candidate still has renderer provenance.

For those checks, pass one or more [`CandidateSelectionRepairValidator`]
callbacks to [`CandidateSelectionRepairAssembly::validate_with_validators`].
Validators receive a [`CandidateSelectionRepairValidationContext`] with borrowed
access to the full option model, requested decision items, scoped/pruned repair
model, retained compound metadata, frozen assignment, and frozen-context pruning
map. They return [`CandidateSelectionRepairValidationFailure`] for deterministic
diagnostics.
