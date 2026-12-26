#!/usr/bin/env python3
"""Compare the owned adapter with Z3 and exhaustive Boolean evaluation."""

import argparse
import itertools
import json
from pathlib import Path
import random
import subprocess
import tempfile

import z3

Z3_VERSION = "4.15.4"
LEARNING_MODES = ("learning", "learning-indexed", "learning-minimized", "learning-indexed-minimized")


def satisfies(clauses, assignment):
    return all(
        any(assignment[abs(literal) - 1] == (literal > 0) for literal in clause)
        for clause in clauses
    )


def z3_verdict(variables, clauses):
    atoms = [z3.Bool(f"x{index}") for index in range(variables)]
    solver = z3.Solver()
    solver.set(timeout=5_000)
    for clause in clauses:
        solver.add(z3.Or(*(atoms[literal - 1] if literal > 0 else
                           z3.Not(atoms[-literal - 1]) for literal in clause)))
    return str(solver.check())


def cases():
    yield "empty formula", 0, []
    yield "empty clause", 0, [()]
    yield "positive and negative units", 1, [(1,), (-1,)]
    yield "tautology with unused variables", 4, [(1, -1)]
    yield "duplicates force unit", 2, [(1, 1), (-1, 2)]
    yield "branching contradiction", 2, [(1, 2), (1, -2), (-1, 2), (-1, -2)]
    yield "recursive minimization", 4, [(-2, 1), (2, 3), (-1, -2, -3, 4), (-1, -2, -3, -4)]
    rng = random.Random(20261226)
    for index in range(128):
        variables = rng.randint(1, 6)
        signed = [sign * atom for atom in range(1, variables + 1) for sign in [-1, 1]]
        clauses = [
            tuple(rng.choices(signed, k=rng.randint(1, 4)))
            for _ in range(rng.randint(0, 18))
        ]
        yield f"generated {index}", variables, clauses


def run_owned(executable, path, budget, mode=None):
    output = subprocess.run(
        [str(executable), str(path), str(budget), *([mode] if mode else [])],
        check=True, capture_output=True, text=True, timeout=10,
    )
    return json.loads(output.stdout)


def check_phase_work(label, report):
    phases = report["learning"]["phase_work"]
    if (
        phases.keys() != {"preparation", "selection", "propagation", "analysis", "undo"}
        or any(type(work) is not int or work < 0 for work in phases.values())
        or sum(phases.values()) != report["search_work"]["work"]
    ):
        raise ValueError(f"{label}: invalid phase work partition: {phases}")


def compare(executable, path, label, variables, clauses, expect_phase_work):
    expected = "sat" if any(
        satisfies(clauses, assignment)
        for assignment in itertools.product((False, True), repeat=variables)
    ) else "unsat"
    external = z3_verdict(variables, clauses)
    path.write_text(
        f"p cnf {variables} {len(clauses)}\n"
        + "".join(" ".join(map(str, (*clause, 0))) + "\n" for clause in clauses),
        encoding="ascii",
    )
    if label == "branching contradiction":
        stopped = run_owned(executable, path, 1)
        exhausted = {"Terminated": {"SearchCycleBudgetExhausted": {"exhausted": {"Total": 1}}}}
        if (
            stopped["verdict"] != "unknown" or stopped["assignment"] is not None
            or stopped["backend_termination"] != exhausted
        ):
            raise ValueError(f"{label}: expected a one-cycle cutoff, got {stopped}")
    if label == "branching contradiction":
        for mode in ("direct", "watched", *LEARNING_MODES):
            cutoff = run_owned(executable, path, 1, mode=mode)
            if mode in LEARNING_MODES and expect_phase_work:
                check_phase_work(label, cutoff)
            if (
                cutoff["backend"] != mode
                or cutoff["verdict"] != "unknown"
                or cutoff["assignment"] is not None
                or cutoff["search_work"]["work"] != 1
                or (mode in LEARNING_MODES and cutoff["learning"]["cutoff"] != "work")
            ):
                raise ValueError(f"{label}: invalid {mode} one-work-unit cutoff {cutoff}")
    for mode in (None, "direct", "watched", *LEARNING_MODES):
        report = run_owned(executable, path, 1_000_000, mode=mode)
        if ((mode is not None and report["backend"] != mode)
                or not (report["verdict"] == external == expected)):
            raise ValueError(f"{label}: {mode=} owned={report['verdict']} Z3={external} "
                             f"exhaustive={expected}, {variables=} {clauses=}")
        if mode in LEARNING_MODES:
            if report["learning"]["cutoff"] is not None:
                raise ValueError(f"{label}: completed learning result carried a cutoff")
            if expect_phase_work:
                check_phase_work(label, report)
            if label == "recursive minimization":
                retained = 2 if mode.endswith("-minimized") else 3
                if report["learning"]["learned_literals"] != retained:
                    raise ValueError(f"{mode}: expected {retained} retained literals")
                if expect_phase_work and (
                    report["learning"]["raw_learned_literals"] != 3
                    or report["learning"]["widest_raw_clause"] != 3
                    or report["learning"]["widest_retained_clause"] != retained
                ):
                    raise ValueError(f"{mode}: incorrect raw or retained learning widths")
        assignment = report["assignment"]
        if expected == "sat":
            if not (
                isinstance(assignment, list) and len(assignment) == variables
                and all(type(value) is bool for value in assignment)
                and satisfies(clauses, assignment)
            ):
                raise ValueError(f"{label}: {mode=} invalid assignment {assignment}, {clauses=}")
        elif assignment is not None:
            raise ValueError(f"{label}: {mode=} UNSAT report returned an assignment")


def main(executable, expect_phase_work):
    if z3.get_version_string() != Z3_VERSION:
        raise ValueError(f"Expected Z3 {Z3_VERSION}, got {z3.get_version_string()}")
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "comparison.cnf"
        for count, case in enumerate(cases(), start=1):
            compare(executable, path, *case, expect_phase_work)
    print(f"{count} formulas matched the owned backends, exhaustive evaluation and Z3 {Z3_VERSION}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--expect-phase-work", action="store_true")
    args = parser.parse_args()
    main(args.executable.resolve(strict=True), args.expect_phase_work)
