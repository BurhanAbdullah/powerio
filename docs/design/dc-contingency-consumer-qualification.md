# DC contingency consumer qualification — status and reproducible gates

**Status:** not qualified; no new PowerIO API has been implemented.  
**Branch:** `BurhanAbdullah/powerio:spike/dc-contingency-instance-report`  
**Upstream base:** `eigenergy/powerio:main` at `9eb173592a652a72cd9f09de264e633aa3e71feb`.

## 1. Executive status

The current source inspection establishes useful building blocks, but it does not satisfy Sam's requirement to demonstrate one new shared contract through two independent consumers.

| Work item | Current evidence | Qualification result |
|---|---|---|
| PowerIO calculation input | `DcPfInstance`, atomic `apply_updates`, and persistent `ComponentId` exist | Source inspected; no new collection type |
| PowerIO calculation result | `DcPfSolution` owns the exact `Arc<DcPfInstance>`, plus termination, residuals, producer and stable measurement orders | Source inspected; no report association builder |
| Base-case replay | Merged `powerio/examples/dc_contingency.rs` prepares independent outage inputs without solving | Existing solver-free baseline only |
| Rust ScenarioSet | Unique `ScenarioId`, checked lookup and insertion order | Useful identity primitive, not a ready portable instance/result collection |
| PowerIO.jl | Exposes `DcPfInstance` and `DcPfSolution` wrappers; solution properties expose its instance and termination, and named solution quantities are readable | Binding surface inspected; no contingency report/collection |
| PowerIO.jl → PowerModels.jl | `to_powermodels` accepts a `PioModule{BalancedNetwork}` or an owner-backed `BalancedNetwork`; it has no direct `DcPfInstance` overload | Exact calculation-instance exchange remains unverified |
| GridFM DataKit | Existing DC PF path uses a GridFM `Network`, `_julia_pm_data`, and mutable Julia `_GFM_WORK`; solver output is packed by numeric ID vectors and mapped to local table order | Current path inspected; it is not yet a tested adapter from a PowerIO `DcPfInstance` |
| Tellegen | `DcModel::from_instance(&DcPfInstance)` exists; `contingency_replay` has duplicate labels, unresolved and split cases, independent replay, and `DcPfSolution` construction | Existing consumer harness inspected; not run against a new shared contract |
| Cross-consumer contract | No `DcContingencyInstance` / `DcContingencyReport` exists yet | Not demonstrated |
| CI / local execution | This environment has GitHub source access but no working GitHub clone/DNS or repository test runner; branch push has no default-branch push workflow | Not executed |

## 2. Confirmed PowerIO primitives

The current Rust implementation provides the following reusable semantics:

- `ComponentId` is a typed stable identity, not a row number.
- `CalculationUpdate` and `OperatingPointUpdate` describe typed changes; `apply_updates` validates the batch and applies it atomically.
- `DcPfInstance` retains the network, bus specifications, branch susceptance formula, HVDC treatment and optional initial point.
- `DcPfSolution` retains an `Arc<DcPfInstance>`. Its accessors expose that exact instance, termination, residuals, producer, and bus/branch/generator measurement ordering.
- `ScenarioSet<T>` provides unique `ScenarioId` values, validation, lookup and insertion order, but the current dynamic `.pio.json` collection profile does not automatically serialize `ScenarioSet<DcPfInstance>` or `ScenarioSet<DcPfSolution>`.

These APIs make an in-memory input/result relationship feasible. They do not by themselves define case identity, preserve per-case failure outcomes, validate arbitrary result delivery, or establish a cross-process serialized contract.

## 3. PowerModels.jl / GridFM blocker to resolve

The inspected PowerIO.jl `src/powermodels.jl` exports `to_powermodels(m::PioModule{BalancedNetwork})` and `to_powermodels(net::BalancedNetwork)`. The latter requires the network's module owner; its own docstring warns that a network reached through an instance or collection has no module of its own and that the module should be supplied instead.

The current GridFM DataKit `run_dcpf` accepts a DataKit `Network`, calls `_julia_pm_data`, invokes `run_dcpf_data` / `run_dcpf_fast_data`, checks termination, and raises on failure. The Julia-side `_gfm_state` mutates the process-local `_GFM_WORK` dictionary serially, and `_gfm_pack` returns branch, generator, and bus arrays in caller-supplied numeric ID order.

Therefore the experiment still needs an explicit, tested adapter that:
1. accepts the exact PowerIO post-outage DC calculation input;
2. preserves its bus specifications and calculation semantics through the PowerModels conversion;
3. reconstructs a fresh/fully reset solver input for each case;
4. retains persistent component IDs alongside the GridFM numeric axes; and
5. maps PowerModels results back onto the exact same case's PowerIO input and measurement axes.

A plain network export followed by matching on a case label is not adequate evidence. This conversion has not yet been implemented or executed in this spike.

## 4. Tellegen evidence and limits

The current Tellegen source has `DcModel::from_instance(&DcPfInstance)`, which validates the supplied PowerIO instance and builds the internal numerical model. Its contingency replay integration test has a case9 fixture with repeated `same` names, a radial outage, and an unresolved branch. It prepares fresh post-outage inputs using typed updates, checks base immutability and retained DC settings, independently runs a DC replay, and constructs a `DcPfSolution` over the exact instance before serializing and reopening it.

That is valuable current consumer evidence, but the harness owns its own `Batch`, `Binding`, `Outcome`, and `Row` structures. It does not consume a new PowerIO-owned contingency collection/report. Its screening statuses are Tellegen-specific and should not be treated as the shared outcome vocabulary.

## 5. Baseline commands (not executed here)

These commands target existing repository tests and are useful baselines. They do **not** prove the new shared contract because the new API and cross-consumer adapters do not exist yet.

PowerIO solver-free preparation baseline:

```bash
cargo test -p powerio --test dc_contingency
```

Tellegen existing contingency replay baseline (feature required):

```bash
cargo test -p tellegen --features contingency --test contingency_replay
```

GridFM existing PowerModels data-path baseline:

```bash
pytest -q tests/test_pm_data_path.py
```

PowerIO.jl binding suite, against a locally built compatible C ABI:

```julia
using Pkg
Pkg.test()
```

A new PowerModels contingency command must not be documented as runnable until the adapter and script have actually been added and run. The exact command and solver versions should then be committed with the experiment output.

## 6. Mandatory new experiment matrix

The same case9 fixture and normalized outage definitions must be exercised through both consumers. For each row, collect the observed status and preserve command output.

| Control | PowerModels.jl / GridFM | Tellegen | Shared contract acceptance |
|---|---|---|---|
| Two or more connected outages | Not run | Existing replay has two measured cases | Required |
| Explicit post-outage PowerIO inputs | Not run | Existing replay prepares each from base | Required |
| Duplicate names, distinct IDs | Not run | Existing replay has duplicate names, but no new shared ID type | Required |
| Reverse result delivery | Not run | Not run for a shared report builder | Required |
| Wrong same-name input/result association | Not run | Not run for a shared report builder | Must reject |
| Wrong / unknown component identity | Not run | Existing binding validates IDs; new contract test not run | Must reject |
| Unresolved request | Not run | Existing replay records unresolved case | Required |
| Islanding / split | Not run | Existing replay records split case | Required |
| Non-convergence / solver failure | Not run | Existing suite status types exist; requested shared outcome test not run | Required |
| Successful sibling retained after failure | Not run | Not run for a shared report builder | Required |
| Stable bus/branch/generator axes | Not run | Existing replay verifies its case9 bus/branch mapping | Required |
| Base immutability and per-case isolation | Not run | Existing replay checks this for prepared inputs | Required |
| Result exact-instance association | Not run | Existing replay constructs a solution over its replay input | Required |
| Intermediate artifact lifecycle | Not run | No new shared lifecycle test | Required |

Only requirements demonstrated independently by both consumers should become public shared API guarantees.

## 7. Work still required before proposing a public API

1. Implement and run the GridFM/PowerModels adapter against exact post-outage PowerIO instances. Resolve the `to_powermodels` instance/module ownership boundary without losing DC calculation specifications.
2. Run the same normalized case definitions through Tellegen while passing explicit PowerIO inputs and outputs through the candidate portable data contract, not merely through Tellegen's existing report.
3. Add a cross-consumer experiment fixture that records stable IDs, original positions, result delivery order, stable measurement axes and exact input association.
4. Inject wrong associations, duplicate/missing/unknown results, unresolved actions, islands and failed solves. Prove successes survive sibling failures.
5. Verify lifetime behavior with Rust ownership, without a global cache or lifecycle framework.
6. Only then choose the minimal public data representation. Evaluate prepared `Arc<DcPfInstance>` values versus declarative updates using measured adapter needs. Do not add IR/C/Python/Julia schemas unless both consumers require them.
7. Run all tests and record the full output, versions and tolerances. Review backward compatibility, docs and generated schema only if the API adds schema surface.

## 8. Quality gate

The ten requested dimensions remain **unqualified**: architecture, Rust API/ownership, numerical correctness, consumer independence, identity, failure isolation, lifecycle, test coverage, backward compatibility, and documentation/reproducibility. Source inspection alone cannot make any of them 10/10.

There is no new public API, solver experiment, numerical comparison, or claim of CI success in this commit. The correct next state is to keep this work on the isolated feature branch until executable evidence satisfies every critical gate.

## 9. Repository source snapshots

Inspected default-branch heads on 2026-12-30:

- PowerIO: `eigenergy/powerio` `9eb173592a652a72cd9f09de264e633aa3e71feb`
- PowerIO.jl: `eigenergy/PowerIO.jl` `f4c33f03f4a707c601049859a18518233638a036`
- Tellegen: `eigenergy/tellegen` `ba746a85329b9839099b4b01ef1472fceccc56ed`
- GridFM DataKit: `gridfm/gridfm-datakit` `558e962e551267b57b141a5c8063742e3edc41e0`

Relevant source paths are cited inline above. Source inspection is not equivalent to running the test matrix.
