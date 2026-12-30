# DC contingency calculation data contract

## Scope and repository boundary

This prototype adds the missing typed DC-contingency input and result relationship in
`powerio-prob`, as requested in #985.

PowerIO owns the calculation data:
- the exact base `DcPfInstance`;
- stable contingency identities, optional display labels, and explicit outage actions;
- the independently prepared `DcPfInstance` for each case;
- a typed outcome for every requested case, associated with that exact input.

Consumers own solver selection and execution, scheduling, concurrency, retries,
factorization reuse, caches, ranking, application history, and dataset policy.
There is no graph compiler, execution engine, or generic study-plan vocabulary here.

This proposal intentionally does **not** add a workspace crate, a default-facade
re-export, a `PioValue` variant, a C ABI surface, or a new PowerIO IR/schema shape.
That keeps the public crate list, facade, and IR unchanged, consistent with the
boundary Sam recorded in #982. The new API is a typed Rust calculation contract
in `powerio-prob`, not a new cross-process serialized study/report format.

## Input semantics

A `DcContingencyInstance` owns one exact base `DcPfInstance` and the requested
cases in their original order. Each case has:
- a bounded stable `ContingencyId`;
- an optional source/display label (labels may repeat);
- explicit actions addressed by type-qualified persistent `ComponentId` values;
- either its prepared calculation input or a structured preparation failure.

The initial action vocabulary covers opening a branch and taking a generator out
of service. Every case is derived from a fresh clone of the same base calculation.
The base is not mutated, and one invalid case does not prevent preparation of
its siblings. A multi-action case is applied atomically.

Study-level defects (empty requests, malformed or duplicate IDs, invalid labels)
reject construction. Case-level resolution or preparation failures remain attached
to their requested case. An empty action list is an explicit N-0/base row.

## Result semantics

A `DcContingencyReport` requires exactly one outcome for each requested case.
Results may arrive in any order; the report restores request order by stable ID,
never by display label or arrival position. Each assembled result also exposes
its original zero-based request position explicitly, so callers can retain the
source selection order even after result delivery was reordered.

Each outcome is either:
- a `DcPfSolution` attached to the exact `Arc<DcPfInstance>` prepared for that case; or
- a structured `DcContingencyFailure` when no typed solution exists. Its failure
  taxonomy distinguishes invalid/unresolved equipment, unsupported features,
  islanding, solver execution failure, and incomplete measurement payloads.

A typed solution with a non-converged termination (for example, iteration limit)
is retained as a solution, not replaced by a generic failure. A case that failed
preparation must retain that exact preparation failure in the report. The optional
base-case outcome is separate and any base solution must refer to the exact base
calculation instance.

The report copies each requested case's stable ID, optional display label, and
outage actions into its ordered result metadata. It does not retain the study or
all prepared case inputs after validation. A successful DcPfSolution keeps its
exact calculation input alive through its existing shared owner. A failed case
with no solution releases its prepared input when the consumed study and other
caller references are dropped. An optional successful base outcome similarly
keeps the base input alive only through its solution. This avoids holding every
intermediate network for the full report lifetime.

The `Arc` identity check is an in-process ownership invariant. It prevents stale
or swapped solutions from being paired with a case that happens to have similar
network data. It is not a persistent identity token and does not claim that a
complete report can currently be serialized and reconstructed across processes.
Consumers that need durable interchange continue to use the existing PowerIO
network, `DcPfInstance`, and `DcPfSolution` exchange surfaces and own any
application-level association metadata.

## Consumer qualification still required

The API shape is deliberately narrow, but it is not qualified merely because the
PowerIO unit tests exist. Before proposing it upstream, use the same cases and
identity rules in independent consumer paths:

1. GridFM: prepare the actual dataset-generation cases, retain source-case and
   load-scenario identity downstream, and verify the report preserves every
   requested outage including unresolved, islanding, non-converged, and successful
   sibling outcomes.
2. Tellegen: solve the prepared `DcPfInstance` values without rebuilding or
   relabeling them, then return `DcPfSolution` values tied to each exact shared
   input.
3. PowerModels.jl: independently consume equivalent prepared cases and compare
   stable bus/branch identities, ordering, and result completeness. Any adapter
   must preserve the DC boundary specifications and calculation semantics rather
   than merely passing through a network.

Do not infer consumer qualification from mocks or from the pre-existing
solver-free outage-preparation example. Record the exact consumer commits and
commands, and distinguish numerical agreement from identity/coverage checks.

## Current test coverage in this prototype

The new `powerio-prob` unit tests cover independent case preparation, base
immutability, duplicate labels with distinct IDs, multi-element atomic outages,
unresolved equipment, invalid actions, bounded identifiers and labels, validated
definition/failure JSON round trips, reversed result delivery, exact input
association, report coverage, preparation-failure retention, post-report input release, and non-converged
typed solutions.

These tests have been added to the branch but have **not yet been executed** in
this environment. No consumer qualification or CI pass is claimed here.
