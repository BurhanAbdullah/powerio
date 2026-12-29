# DC contingency calculation contract prototype

## Scope

This prototype addresses the narrow gap identified in #985:

- DcContingencyInstance owns one exact base DcPfInstance and the explicitly
  identified outage cases derived from it.
- DcContingencyReport owns one outcome for every requested case and verifies
  each solution against the exact prepared calculation input.

This is not a workflow engine. Solver selection, numerical execution,
concurrency, scheduling, retries, factorization caches, ranking, and dataset
policy remain downstream.

## Input semantics

Each case carries a stable ContingencyId, an optional display label, and
explicit outage actions. Labels may repeat. A label or table position is never
used to match a result to an input.

The initial action vocabulary supports opening a branch/line/transformer or
taking a generator out of service. Actions use type-qualified persistent
ComponentId values. Each case is applied atomically to a fresh clone of the
same base DcPfInstance, preserving the base calculation and sibling cases.

Study-level defects such as an empty case set, malformed IDs, duplicate IDs,
or invalid labels reject construction. A case-level equipment resolution or
preparation failure is retained on that case rather than silently dropping
the request. This allows a report to preserve successful siblings.

An empty action list is allowed as an explicit N-0/base case.

## Result semantics

A report requires exactly one outcome for every requested outage case.
Backend results may arrive in arbitrary order; the report restores the
original request order using stable IDs. The base-case solve is represented
separately as an optional report outcome, so the reference solve is not
disguised as an empty-outage contingency row.

A Solution outcome contains the complete DcPfSolution. Nonconverged
terminations such as IterationLimit remain typed solutions and are not
collapsed into generic failures. A Failed outcome is used only when no typed
solution is available, for example because of islanding, unsupported model
features, preparation failure, or solver failure. A typed solution with
IterationLimit or another nonconverged termination remains a Solution so the
report does not erase the solver's numerical output.

A solution must share the exact Arc-owned DcPfInstance prepared for its case.
The optional base-case solution must share the exact base calculation
instance. This rejects swapped or stale results even when two inputs have
similar network data or duplicate display labels. Cases that failed
preparation must retain their original typed preparation failure in the
report. Preparation failures also preserve the originating PowerIO diagnostic
code where one exists, so consumers need not parse free-text messages.

The stable case ID, outage action/definition, and structured failure record
have validated Serde representations and round-trip tests. The shared-instance
check is still an in-process association mechanism. The complete study and
report do not yet have a versioned PowerIO IR representation. That IR must
persist the base input, case definitions, preparation status, and result
columns, then reconstruct each decoded solution against the exact prepared
case input. Until that work is done, this prototype is not a cross-process or
cross-language study/report interchange contract.

## GridFM consumer mapping

The current GridFM DataKit topology generators create N-k variants from
branch and generator outages. Dataset output is organised into separate bus,
branch, generator, admittance, and runtime tables with scenario indices.

A GridFM adapter can map each requested outage set to a stable
ContingencyId and typed component identities, then associate each solver
result with the prepared case. GridFM retains its load-scenario identity,
source-case metadata, random seed, dataset partition, feature schema, labels,
and storage format. Those are not PowerIO calculation semantics.

The current NMinusKGenerator filters topologies that are no longer a single
connected component before yielding them. To preserve islanding as an
individual contingency outcome, the consumer must retain the requested outage
and classify it in the report instead of silently omitting the case.

## Acceptance gates before an upstream PR

1. Run the complete PowerIO Rust format, Clippy, unit, integration, schema,
   and public API checks on this branch.
2. Add a GridFM consumer experiment proving exact input/result association,
   duplicate display labels, reversed completion order, unresolved equipment,
   islanding, nonconvergence, and successful sibling preservation.
3. Run the same prepared cases through Tellegen and PowerModels.jl adapters;
   compare input identity, bus/branch ordering, and result completeness.
4. Implement the versioned PowerIO IR representation and schema/version
   policy. The current PioValue/StoredValue, C ABI, Python, and Julia surfaces
   do not yet expose complete contingency instances or reports.
5. Compare a second independent consumer's requirements before treating the
   data contract as a general public abstraction.

The generic graph compiler, execution policy, application history, solver
caches, and dataset policy remain downstream, consistent with #982/#985.
