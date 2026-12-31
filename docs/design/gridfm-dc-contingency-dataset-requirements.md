# GridFM DC-contingency dataset requirements

**Status:** source-derived requirements for a GridFM consumer experiment. This is not a PowerIO dataset schema and does not claim that a contingency dataset has been generated.

## 1. Identity must be multi-dimensional

GridFM needs distinct identifiers for the source network, load operating scenario, contingency request, and measured element. A display label or row index is not a substitute.

| Dimension | Required value | Existing DataKit representation | Contract rule |
|---|---|---|---|
| Base network | Stable source-case ID, plus source digest when available | Source MATPOWER/network object; PowerIO module source metadata can retain name, format, byte length and digest | Keep source identity separate from every scenario or contingency. |
| Load scenario | Stable load-scenario ID | `load_scenario_idx` integer in static output tables | Preserve the existing index for compatibility, but do not treat it as globally stable. |
| Dataset scenario | Dataset row-group/sample identity | `scenario` / `scenario_index`, assigned as a contiguous output index by the saver | Output indexing only; it is not the load-scenario ID or contingency ID. |
| Contingency | Stable unique contingency ID, descriptive name, original input position | Current PSS/E `.con` resolution returns ordered cases and names, but no independent persistent case ID | Names may repeat. Assign a stable ID separately and retain the original position. |
| Equipment | Persistent PowerIO `ComponentId` | GridFM tables use numeric bus and local branch/generator indices | Keep a checked ID-to-row mapping as adapter metadata. Never promote a row index to a persistent equipment ID. |
| Calculation input | Exact post-outage `DcPfInstance` | Not currently represented as a DataKit contingency collection | Retain the exact input (or a verified immutable reference/fingerprint) that produced each result. |

A deterministic compatibility ID for a source file that has no case IDs can be derived from the source identity, original case position, and normalized action list. It must not be derived from the display name alone. The preferred long-term value is an explicit stable ID supplied by the caller or source.

PowerIO `ComponentId` qualifies an element by component type and local identity. The adapter still needs to validate that every requested component exists in the exact base network and that the resulting element mapping has no duplicates or collisions.

The in-memory report verifies association through the exact shared calculation-input owner. An `Arc` address is not a durable dataset identifier. Persisted GridFM rows need their own sidecar or manifest identity columns.

## 2. Measurements the current GridFM schema already represents

The current DataKit column definitions are the source of truth for existing output names. The DC-specific columns are:

| Dataset table | Current DC columns | Axis in the current implementation |
|---|---|---|
| Bus / node | `Va_dc`, `Pg_dc` | Bus table order; the `bus` value is written with each row. |
| Branch / edge | `pf_dc`, `pt_dc` | Full branch table order; `idx`, `from_bus`, and `to_bus` accompany each row. |
| Generator | `p_mw_dc` | Generator table order; `idx` and `bus` accompany each row. |
| Runtime | `dc` | One runtime record for the corresponding scenario. |

The following semantic distinctions must be preserved in a PowerIO adapter:

- PowerIO `DcPfSolution` exposes bus voltage angles (degrees), bus active injections (MW), and branch terminal active flows (MW). The terminal flow convention is **power into the branch at each terminal**.
- GridFM's current `Va_dc` is the bus angle. Its `Pg_dc` is a bus aggregation of generator dispatch after the current slack allocation logic; it is **not** the same quantity as PowerIO's net bus active injection. Do not map one into the other.
- GridFM's `p_mw_dc` is generator dispatch. PowerIO's per-generator DC dispatch is optional unless it is uniquely determined or an explicit allocation was recorded. If it is absent, the adapter must not invent a dispatch split.
- GridFM's `pf_dc` and `pt_dc` need a deliberate sign/terminal mapping from PowerIO's from-side and to-side flow values. Confirm the mapping numerically on the chosen case; do not assume that similarly named columns imply identical sign conventions.
- Branch rows for an outage must remain present on the same branch axis, with the out-of-service state represented explicitly. Do not silently drop an element and shift later rows.
- The current Y-bus output is a network feature table, not a `DcPfSolution` result quantity. A contingency-specific Y-bus must be generated downstream only if that dataset requires it.

PowerIO solution accessors expose stable bus order, branch identity order, and generator identity order in addition to bulk columns. Those axes are suitable source data for an adapter, provided the adapter verifies the mapping into GridFM's numeric axes for every case.

## 3. Scenario tagging and table alignment

The current saver creates a contiguous `scenario` column for each saved table and partitions by `scenario_partition`. Bus, generator, branch, Y-bus, and runtime tables each receive the scenario index independently. Static outputs also carry `load_scenario_idx`. The dynamic pipeline uses a distinct composite identity: `(scenario_index, perturbation_index, event_index)`.

A contingency dataset therefore needs its own sidecar identity columns or manifest. At minimum, every result row must be resolvable through:

```text
base_case_id
load_scenario_id
scenario_index
contingency_id
contingency_position
element_component_id
```

Retain `load_scenario_idx` and existing `scenario` columns for backward compatibility, but do not overload either one to encode a contingency. For static node/edge tables, `element_component_id` can be stored as a parallel stable-ID mapping or a new explicit column at the GridFM layer. Do not add GridFM-specific fields to PowerIO merely to preserve a Parquet layout.

## 4. Outcome and provenance information

Each requested contingency must produce one explicit case outcome, including cases that do not produce measurements. GridFM needs to distinguish:

- prepared and solved;
- unresolved equipment/action;
- unsupported action or unsupported model feature;
- islanded / disconnected post-outage network;
- solver non-convergence;
- solver execution failure;
- failed preparation or invalid input;
- incomplete/missing measurement payload (portable PowerIO failure kind `IncompleteMeasurements`).

The PowerIO report carries portable calculation outcomes and exact input/result association. It must not import Tellegen's `OutageStatus` or GridFM-specific labels as a general PowerIO outcome enum.

For successful samples, retain solver termination, producer identity/version when available, residuals when reported, and the exact case/input association. For unsuccessful samples, retain a structured portable reason and any safe diagnostic detail. Solver logs, exception backtraces, retries, work queues, runtime handles, and dataset policy remain downstream.

PowerIO modules already carry source/provenance metadata and diagnostic/history facilities. Reuse those where they actually accompany the input; do not claim a source digest or solver provenance when it was not recorded.

## 5. Acceptance checks for the GridFM adapter

1. Build one explicit base `DcPfInstance` and two or more independent post-outage instances from persistent `ComponentId` references.
2. Before and after preparation, compare the base network and DC specifications, susceptance formula, and HVDC treatment. The base must be unchanged.
3. Preserve duplicate contingency display names with distinct IDs and original positions.
4. For every case, validate that bus, branch, and generator IDs map bijectively to the intended GridFM axes. Reject missing, duplicate, or conflicting identities.
5. Reconstruct the PowerModels input from the exact post-outage instance for that case. Do not identify cases by a shared mutable worker dictionary or its last contents.
6. Run each case and a separate single-case replay. Compare angles, injections, terminal flows, and dispatch only where the solver reports a meaningful corresponding quantity.
7. Reverse result delivery order and prove the same contingency IDs, axes, and outputs are recovered by the report.
8. Include one wrong-identity control, one unresolved request, one islanding case, and one failed/non-converged solve. A failed case must not remove successful sibling samples.
9. Assert that failed or incomplete samples are represented explicitly; do not silently omit them during Parquet post-processing.
10. Keep numerical tolerances and solver/version metadata with the experiment output.

## 6. Deliberate non-goals for PowerIO

The following remain GridFM concerns: `scenario_index`, `load_scenario_idx`, dataset partitioning, Parquet column names/layouts, feature engineering, ML labels, sample filtering, random-seed policy, and training/validation splits. PowerIO should not acquire these concepts as part of a portable DC-contingency contract.

The complete contingency report is not a new PowerIO IR document in this proposal. The consumer owns any durable dataset manifest joining source, load-scenario, contingency, and element identities. Keep the existing facade and IR unchanged.

## 7. Source inspection snapshot

Inspected against the following default-branch heads on 2026-12-30:

- `eigenergy/powerio`: `deec64a6e0927f38d7d4690d04c0eeac5abfd543`
  - `powerio-prob/src/solution/balanced.rs`
  - `powerio-prob/src/instance/balanced.rs`
  - `powerio-core/src/component_id.rs`
- `eigenergy/PowerIO.jl`: `f4c33f03f4a707c601049859a18518233638a036`
  - `src/instances.jl`, `src/values.jl`
- `gridfm/gridfm-datakit`: `558e962e551267b57b141a5c8063742e3edc41e0`
  - `gridfm_datakit/utils/column_names.py`
  - `gridfm_datakit/process/solvers.py`
  - `gridfm_datakit/process/process_network.py`
  - `gridfm_datakit/save.py`
  - `docs/manual/load_scenarios.md`

This document records source inspection only. It is not evidence of a completed PowerModels.jl contingency run.
