# DC contingency consumer qualification

**Status:** prototype implemented in `powerio-prob`; independent consumer qualification and executable CI are pending.  
**Branch:** `BurhanAbdullah/powerio:feat/dc-contingency-prob-api`  
**Base:** `eigenergy/powerio` `9eb173592a652a72cd9f09de264e633aa3e71feb`

## 1. Architecture decision

The proposal implements only the missing calculation-data contract in `powerio-prob`:

- `DcContingencyInstance` owns one base `DcPfInstance` and independently prepared cases.
- `DcContingencyReport` binds one typed solution or structured failure to every requested case.
- Stable IDs, exact calculation-input ownership, original request ordering, and partial-failure retention are PowerIO-owned data semantics.

The consumer remains responsible for execution, scheduling, solver/backend choice, concurrency, retries, factorization reuse, caches, ranking, application history, and dataset policy.

No new crate, default-facade re-export, `PioValue` variant, C ABI, or PowerIO IR schema was added. The complete study/report is not a cross-process serialization format; existing individual `DcPfInstance` and `DcPfSolution` exchange surfaces remain unchanged.

## 2. Implementation and unit-test coverage

| Requirement | Current implementation evidence | Qualification |
|---|---|---|
| Explicit base DC input | `DcContingencyInstance` owns the exact base `DcPfInstance` | Implemented; unit tests defined |
| Independent case preparation | Fresh clone of the same base for each action list; atomic updates | Implemented; unit tests defined |
| Persistent equipment identity | Branch/generator actions use type-qualified `ComponentId` values | Implemented; unit tests defined |
| Duplicate display labels | Stable `ContingencyId` is separate from optional label | Implemented; unit tests defined |
| Preserve request order and position | Cases stored in input order; report maps arbitrary result arrival by stable ID and exposes the original zero-based position on each assembled result | Implemented; unit tests defined |
| Exact solution/input match | Report requires `Arc::ptr_eq` with exact case-owned `DcPfInstance` | Implemented; unit tests defined |
| Base immutability | Every case starts from a fresh base clone | Implemented; unit tests defined |
| Preparation failure isolation | Unresolved/invalid case retained while siblings remain prepared | Implemented; unit tests defined |
| Partial solver failure | Failed case outcome can coexist with successful sibling solutions | Implemented; unit tests defined |
| Non-converged results | Typed `DcPfSolution` retains its original termination | Implemented; unit tests defined |
| Complete outcome coverage | Missing, duplicate, and unknown case outcomes rejected | Implemented; unit tests defined |
| Structured failure records | Bounded message, failure kind (including incomplete measurement payloads), optional diagnostic code; validated JSON round-trip | Implemented; unit tests defined |

The unit tests are defined but have not been executed in this environment. No Rust tests, formatting, Clippy, schema checks, or workflow results are claimed.

## 3. GridFM data-generation requirements

The GridFM adapter must preserve separate identities for source case, load scenario, dataset scenario index, contingency ID and position, and equipment `ComponentId`. Detailed column/axis semantics and acceptance requirements are in [gridfm-dc-contingency-dataset-requirements.md](gridfm-dc-contingency-dataset-requirements.md).

Important semantic distinctions to verify numerically:

- PowerIO bus net active injection is not GridFM's aggregated `Pg_dc`.
- PowerIO's optional generator dispatch must not be invented when unavailable.
- GridFM `pf_dc` / `pt_dc` signs must be mapped deliberately from PowerIO's terminal-flow convention.
- Outaged branch rows must remain on the stable element axis; failed cases must not silently disappear.

No PowerIO dataset schema or GridFM Parquet field belongs in `powerio-prob`.

## 4. Independent consumer qualification matrix

The shared API must be exercised by actual consumers, not merely by mocks or source inspection.

| Qualification | GridFM / PowerModels.jl | Tellegen | Shared acceptance |
|---|---|---|---|
| Construct exact prepared case from PowerIO input | Pending | Pending against new shared API | Both pass |
| Use persistent equipment IDs, not display names/row positions | Pending | Pending against new shared API | Both pass |
| Duplicate names with distinct stable IDs | Pending | Pending against new shared API | Both pass |
| Reverse result delivery order | Pending | Pending against new report | Same report ordering |
| Reject swapped/wrong same-name result | Pending | Pending against new report | Rejected |
| Unknown/unresolved action | Pending | Pending against new input/report | Preserved as typed failure |
| Islanding case | Pending | Pending against new report | Explicit failure outcome |
| Non-convergence and solver failure | Pending | Pending against new report | Typed solution/failure preserved |
| Successful sibling retained after failure | Pending | Pending against new report | No sibling loss |
| Exact solution-to-input ownership | Pending | Pending against new report | Exact case owner verified |
| Stable bus/branch/generator measurement axes | Pending | Pending | IDs and ordering agree |
| Numerical comparison and explicit tolerances | Pending | Pending | Reported with solver versions |

The existing PowerIO solver-free outage-preparation example and Tellegen's existing replay tests are useful baselines, but neither proves that a new `DcContingencyReport` is consumed by both independent consumers.

## 5. Current consumer branches and interface boundary

- Tellegen fork branch: `BurhanAbdullah/tellegen:test/dc-contingency-prob-api`.
  The new integration test constructs and solves the PowerIO contingency inputs
  through Tellegen's DC solver, then assembles the Rust `DcContingencyReport`
  with exact case-owned solutions. It is pinned to one exact PowerIO feature
  commit. CI has not yet produced a result for the latest branch head.
- PowerIO.jl fork branch: `BurhanAbdullah/PowerIO.jl:test/dc-contingency-prob-api`.
  Its downstream harness uses only the existing Julia binding API, prepares
  independent DC inputs, maps stable component IDs to the originating module's
  PowerModels rows, and runs PowerModels.jl 0.21.6. It checks duplicate labels,
  explicit positions, reverse result delivery, result/input association, an
  unresolved action, an islanding control, and numerical sensitivity to a
  deliberately swapped same-name outage. It does **not** construct the Rust
  `DcContingencyReport` from Julia: Sam's #982 direction keeps Julia bindings
  and PowerIO IR unchanged in this proposal. This is a parallel consumer
  qualification of equivalent prepared inputs and mapping semantics, not proof
  of direct cross-language report ingestion.
- GridFM: source and schema requirements have been documented, but there is no
  user-owned GridFM/DataKit fork available in the connected GitHub workspace and
  no write permission on `gridfm/gridfm-datakit`. No GridFM adapter or dataset
  generation run is claimed. This gate remains open.

The Rust and Julia workflows are queued/pending at the time of this document
revision. Until their exact branch heads finish with passing job results, these
consumer branches are implementation artifacts only, not qualification passes.


## 6. Required executable checks

Run in a checkout with the exact branch head and record the output:

```bash
cargo fmt --all -- --check
cargo test -p powerio-prob
cargo test -p powerio --test dc_contingency
cargo clippy -p powerio-prob --all-targets --all-features -- -D warnings
```

Then run the GridFM/PowerModels.jl and Tellegen consumer experiments from their own repositories, pinning the PowerIO and consumer commits. Use the same normalized case fixture and record solver versions, source digest, outage IDs, stable component axes, measurements, tolerances, and terminal outcomes.

The repository's full Rust/Julia/C/Python CI matrix must also pass on the proposed commit. A workflow that did not run is not a pass.

## 7. Merge and review gate

Do not open an upstream PR or tag Sam for API review until:

1. Rust checks and the full relevant CI matrix have actually passed.
2. Both independent consumer paths use the same shared contract.
3. Identity, ordering, input/result ownership, partial-failure, and lifecycle tests pass in both consumers.
4. Numerical comparisons and known sign/dispatch differences are reported honestly.
5. The branch remains limited to `powerio-prob` plus documentation, without an unrequested facade or IR expansion.

Sam's review should validate the proposed data boundary after these gates are complete, not substitute for them.
