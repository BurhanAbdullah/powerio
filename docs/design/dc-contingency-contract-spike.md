# DC contingency instance and report — consumer-led contract spike

**Status:** design spike only; not a public API proposal and not ready for a PowerIO pull request.  
**Decision boundary:** preserve the #982/#985 decision: PowerIO owns calculation inputs/results; downstream consumers own execution, scheduling, retries, caches, and dataset policy.

**Implementation target:** the Rust `eigenergy/powerio` repository, specifically its `powerio-prob` crate. The separate `eigenergy/PowerIO.jl` repository is a downstream language-binding/consumer path for qualification, not the location for `DcContingencyInstance` or `DcContingencyReport`.

## 1. Why this spike exists

PowerIO already provides a typed **DcPfInstance** and a **DcPfSolution** that retains the exact **Arc<DcPfInstance>** it solves. Typed **CalculationUpdate** / **OperatingPointUpdate** values target persistent **ComponentId**s. **powerio-tx** can parse, expand, and resolve PSS/E contingency definitions into action-ordered **ResolvedCase** values.

The remaining gap is the consumer-facing association of a *set* of independent outage calculations with their outcomes. The merged solver-free example in #1105 demonstrates preparing independent post-outage **DcPfInstance** values from a common base, but the caller still owns the case/result association and failure bookkeeping.

This spike is deliberately narrower than the **powerio-study** DAG prototype. It does not add a graph, stage vocabulary, scheduler, or backend trait.

## 2. Evidence from the first consumer

The GridFM DataKit pipeline currently produces per-scenario bus, generator, branch, Y-bus, and runtime records. It supports PowerModels.jl as its default PF solver and also exposes PowSyBl and LightSim2Grid PF paths. Its scenario identity is not just a display label: saved tables carry scenario indices and load-scenario indices, and their element rows must remain associated with the correct input.

The PowerIO.jl binding already exposes **ContingencySet**, **ContingencyResolution**, **ResolvedCase**, component identity, action order, unresolved-action reasons, and typed **DcPfInstance** / **DcPfSolution** wrappers. Its current contingency binding stops at resolution; it does not yet provide a portable collection of post-outage calculation inputs and per-case outcomes.

This is evidence of a useful first consumer surface, not evidence that either solver adapter has already been qualified against a new contingency API.

## 3. Ownership

### PowerIO should own

- A portable DC contingency calculation definition tied to one explicit base **DcPfInstance**.
- Stable case identity distinct from a case's display name and input position.
- The exact outage/equipment identities and the resulting calculation input for each case.
- A report row for every requested case, with the solution or structured outcome and an auditable association to that case's input.
- Shared validation needed to reject ambiguous or mismatched input/result associations.

### Consumers should own

- Case expansion policy, batching, parallelism, scheduling, retries, cancellation, and failure-recovery policy.
- Solver-specific model construction, factorization/cache reuse, and solver settings.
- GridFM sampling, dataset labels/features, partitioning, Parquet layout, and training policy.
- Application history, ranking, and aggregation beyond the portable per-case report.

## 4. Candidate contract to validate — not yet API

The names requested in #985 are reasonable starting names:

- **DcContingencyInstance:** a common base DC calculation plus an ordered collection of uniquely identified outage cases.
- **DcContingencyReport:** one outcome per requested case, independent of solver completion order.

The candidate contract must answer these points before implementation:

1. **Identity:** each case has a stable ID; name is descriptive and may repeat; original position is retained separately.
2. **Input:** each case resolves against the same explicit base **DcPfInstance**; outage references use persistent **ComponentId**s, never row numbers or names alone.
3. **Preparation:** each post-outage calculation is derived independently from the immutable base. A failed preparation must not mutate the base or discard another case.
4. **Association:** a successful **DcPfSolution** must be tied to the exact post-outage instance for that case. Reversed result delivery must still map by stable case ID, not vector position or display name.
5. **Outcomes:** unresolved/unsupported requests, islanding, solver non-convergence/failure, incomplete measurements, and successful solutions remain distinguishable. A failed sibling must not erase successful outcomes.
6. **Ordering:** a report preserves request order even if solvers finish or return results in a different order.
7. **Portability:** keep solver internals, matrices, factorization handles, and caches out of the data contract. Decide serialization/IR scope only after both consumers show the same need.

A central open question is whether the instance stores declarative outage updates and materializes each **DcPfInstance** on demand, or stores already validated post-outage instances. The latter gives stronger input identity but must not make one invalid outage abort the whole batch. This will be decided by the two consumer experiments, not by abstract preference.

## 5. GridFM dataset contract to test

For each base/load scenario and each contingency, the consumer needs to retain:

- base case identity and load-scenario identity;
- stable contingency ID, original label, and input position;
- stable PowerIO component IDs for every changed element;
- the exact post-outage calculation input (or a verified deterministic reference to it);
- solver name/version/settings and solution termination;
- complete bus, generator, and branch measurements with their stable identities;
- residuals and diagnostics where reported;
- explicit failure category and details when no complete solution exists.

The GridFM adapter must not conflate **scenario**, **load_scenario_idx**, case label, and contingency ID. It must also preserve the existing element-axis mapping when materializing node/edge dataset rows.

## 6. Cross-consumer qualification gates

No public **powerio-prob** types should be proposed until both independent paths demonstrate the same minimum contract.

### PowerModels.jl path

- Start with a small deterministic case (case9/case14) and a base **DcPfInstance**.
- Prepare multiple explicit outages from that base and run the DC PF through the PowerModels.jl consumer path.
- Deliver results in reverse order and prove stable IDs restore the original case/result mapping.
- Include duplicate display labels, a wrong component identity, an islanded outage, and a non-convergent/failed outcome.
- Compare each accepted result with an independently prepared single-case solve; verify that a wrong same-name outage is detected.

### Tellegen path

- Run the same PowerIO-prepared post-outage instances through the Tellegen adapter.
- Use the same case IDs and outage definitions as the PowerModels.jl path.
- Repeat identity, reversed-delivery, duplicate-label, islanding, failure-isolation, and input/result mismatch controls.
- Compare electrical outputs with explicit tolerances and report solver-specific differences rather than assuming exact solver agreement.

### Shared acceptance

- The base instance is byte/field unchanged after all preparation attempts.
- Every case is accounted for exactly once; duplicate, missing, and unknown result IDs are rejected.
- A solution from another case cannot be attached to the requested case, even if labels match.
- Successful siblings survive a failed preparation or solve.
- Results retain stable bus/branch axes and complete measurement coverage.
- Both adapters exercise the same public data contract without depending on each other's implementation.

## 7. Proposed work sequence

1. Finish the consumer-side reproducer using existing PowerIO preparation and exchange APIs; do not add a new public API merely to make the experiment compile.
2. Run the identical small outage set through PowerModels.jl and Tellegen, with the controls above.
3. Compare what both consumers actually need and identify the smallest missing data operation.
4. Implement only that operation in **powerio-prob**, with focused property/round-trip and failure-isolation tests.
5. Add facade, IR, C ABI, Python, Julia, or schema surfaces only if the cross-consumer evidence requires them and maintainers agree.

## 8. Explicit non-goals

- No **powerio-study** crate, typed DAG, graph compiler, generic backend trait, or workflow engine.
- No solver execution or solver scheduling in **powerio-prob**.
- No shared factorization/cache policy.
- No GridFM-specific dataset schema in PowerIO.
- No claim of a qualified Tellegen/PowerModels.jl integration until both tests run and their outputs are inspected.

## 9. Reference trail

- #985 — architecture decision and current request for **DcContingencyInstance** / **DcContingencyReport**.
- #982 — portable calculation data belongs in PowerIO; execution policy remains downstream.
- #1105 — solver-free preparation of independent DC line-outage inputs.
- #1024 — integrated consumer evidence and release qualification.
- #970 — prior graph prototype retained as downstream implementation work, not the target public contract.


## 10. Additional source-backed consumer findings

### PowerIO collection and portability boundary

The generic Rust ScenarioSet<T> already provides useful semantics: unique case-sensitive ScenarioId, insertion order, checked lookup, and validation. That can inform contingency identity, but it is not yet a portable-container solution for calculation instances. The dynamic PioScenarioSet / .pio.json collection profile intentionally admits only a limited set of network, operating-point, and selected time-series element types. It does not currently admit ScenarioSet<DcPfInstance> or ScenarioSet<DcPfSolution>.

Therefore this spike does **not** assume a contingency set can simply wrap existing ScenarioSet<T> and automatically serialize. Promoting calculation-instance/result collections would require a deliberate decision about PioValue, stored DTOs, schema, C ABI, Python, and Julia bindings. That surface should be added only after the two consumer experiments prove it is needed.

### GridFM / PowerModels.jl path

The current GridFM DataKit DC path is concrete and measurable:

- gridfm_datakit/process/solvers.py::run_dcpf converts its in-memory Network through _julia_pm_data, invokes jl.run_dcpf_data or jl.run_dcpf_fast_data, checks the termination status, and raises a RuntimeError when the solve fails.
- gridfm_datakit/process/process_network.py defines the Julia-side run_dcpf_data around PowerModels.solve_dc_pf and a persistent _GFM_WORK dictionary. The worker mutates/reuses the work dictionary serially; it is not a general independently-owned PowerIO input.
- _gfm_pack returns branch, generator, and bus arrays keyed by explicit branch/generator/bus ID vectors. Python _solution_arrays validates shapes or maps the PowerModels dictionaries back to the GridFM in-memory element order.
- pf_post_processing emits bus, generator, branch and Y-bus feature arrays tagged by scenario_index. The static saver also carries load_scenario_idx; dynamic data uses the separate (scenario_index, perturbation_index, event_index) identity.

Implication: the GridFM experiment must retain the exact PowerIO-prepared post-outage input and the mapping into GridFM's node/edge axes. It must not use a label or a reused mutable Julia work dictionary as the case identity. For every solve, the adapter must reset/copy the PowerModels working data from that exact case input, pack by the same stable element IDs, and keep failed or incomplete outputs explicit rather than silently skipping the sample.

This source inspection establishes the existing DataKit contract and failure behavior. It does **not** yet establish a completed PowerModels.jl contingency run using DcContingencyInstance; that experiment remains a gate.

### Tellegen path

Tellegen already consumes an explicit PowerIO DcPfInstance through DcModel::from_instance. Its contingency model validates DC electrical readiness and retains source-to-prepared bus/branch mappings. Its public screening/report structures are designed around screening metrics (loading, violations, islands, unresolved cases), and its engine owns execution and factorization/scheduling. Those are downstream responsibilities, not candidate PowerIO report fields.

The existing crates/tellegen/tests/contingency_replay suite is especially relevant. It:
- binds a named case to persistent PowerIO ComponentId values rather than assuming a lowered row is the source branch;
- constructs a fresh post-outage DcPfInstance from the common base using CalculationUpdate / OperatingPointUpdate;
- checks that the base is unchanged and that bus specifications, formula, and HVDC treatment survive;
- retains duplicate display names and original positions;
- distinguishes measured, split, unresolved, unsupported, missing and failed outcomes;
- independently replays a DC solve and constructs a DcPfSolution over the exact post-outage input before serializing and reopening it.

This is strong Tellegen-side evidence for the required invariants, but it is evidence from Tellegen's existing consumer harness. It does not by itself prove that a new portable PowerIO collection/report API is needed or that its final shape matches GridFM's needs.

### Current implementation gate

The first implementation experiment should avoid PIO IR / language-binding expansion. It should first compare the same base case and named outage definitions through:
1. PowerIO-prepared inputs solved by Tellegen;
2. PowerIO-prepared inputs converted to PowerModels.jl's dictionary representation and solved by the GridFM path.

The comparison must retain the same stable case IDs, original positions, component IDs, base/load scenario identity, result axes and per-case outcomes. Only the data structures required by both should move into powerio-prob. Whether they need first-class .pio.json/C/Julia/Python representation remains an explicit later decision.


## 11. PowerIO.jl solution and PowerModels exchange boundary

A fuller pass over the current Julia binding clarifies two points:

- **DC solutions are already exposed.** PowerIO.jl exports `DcPfInstance` and `DcPfSolution`. Its generic calculation-solution accessors expose `solution.instance`, `solution.termination`, and named quantity vectors such as `bus_voltage_angle`, `generator_active_power`, and `branch_from_active_flow`. This is binding support for typed calculation values; it is not a contingency report.
- **The PowerModels bridge is not instance-aware today.** `PowerIO.to_powermodels` is implemented for `PioModule{BalancedNetwork}` and an owner-backed `BalancedNetwork`. Its own docstring warns that a network reached through an instance or collection has no module of its own and says to pass the module. There is no `to_powermodels(::DcPfInstance)` method in the inspected source. The PowerModels contingency experiment must therefore explicitly demonstrate a semantics-preserving conversion from each exact post-outage `DcPfInstance`, including its DC bus specifications, rather than assume that exporting only `instance.network` is sufficient.
- **The GridFM adapter must be built, not inferred.** The inspected DataKit `run_dcpf` accepts its own `Network`, calls `_julia_pm_data`, and then calls the PowerModels-backed Julia worker. `_gfm_state` mutates the process-local `_GFM_WORK` dictionary serially. The existing DataKit code inspected here is not yet the required PowerIO-`DcPfInstance` contingency adapter. It is still useful as the actual PowerModels execution and output-packing path, but the PowerIO-to-GridFM axis/semantics translation needs a reproducible experiment and independent numerical controls.

The current Tellegen replay fixture also exposes a useful comparison point: it independently runs its DC model on a prepared `DcPfInstance`, constructs `DcPfSolution` over that exact input, serializes and reopens the solution, and compares the replay with the screened result. This remains Tellegen's harness, not a shared PowerIO report.

Source snapshots used for these clarifications (default branches inspected 2026-12-30):

- PowerIO.jl: `f4c33f03f4a707c601049859a18518233638a036` — `src/PowerIO.jl`, `src/instances.jl`, `src/powermodels.jl`, `src/values.jl`.
- GridFM DataKit: `558e962e551267b57b141a5c8063742e3edc41e0` — `gridfm_datakit/process/solvers.py`, `gridfm_datakit/process/process_network.py`, `gridfm_datakit/save.py`.
- Tellegen: `ba746a85329b9839099b4b01ef1472fceccc56ed` — `crates/tellegen/tests/contingency_replay/main.rs`, `crates/tellegen/src/contingency/model.rs`.
