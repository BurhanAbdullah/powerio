# DC contingency consumer qualification

**Status:** prototype implemented in `powerio-prob`; the PowerModels.jl equivalent-input harness has passed, while PowerIO CI and Tellegen CI are queued and GridFM remains unqualified.  
**Branch:** `BurhanAbdullah/powerio:feat/dc-contingency-prob-api-current`  
**Base:** `eigenergy/powerio` `deec64a6e0927f38d7d4690d04c0eeac5abfd543`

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

The unit tests are defined, but the exact current PowerIO feature head has not yet produced job records in GitHub Actions. No Rust test, formatting, Clippy, schema, or workflow pass is claimed for that head. The base-input lifetime regression is included alongside the case-input lifetime test.

## 3. GridFM data-generation requirements

The GridFM adapter must preserve separate identities for source case, load scenario, dataset scenario index, contingency ID and position, and equipment `ComponentId`. Detailed column/axis semantics and acceptance requirements are in [gridfm-dc-contingency-dataset-requirements.md](gridfm-dc-contingency-dataset-requirements.md).

Important semantic distinctions to verify numerically:

- PowerIO bus net active injection is not GridFM's aggregated `Pg_dc`.
- PowerIO's optional generator dispatch must not be invented when unavailable.
- GridFM `pf_dc` / `pt_dc` signs must be mapped deliberately from PowerIO's terminal-flow convention.
- Outaged branch rows must remain on the stable element axis; failed cases must not silently disappear.

No PowerIO dataset schema or GridFM Parquet field belongs in `powerio-prob`.

## 4. Independent consumer qualification matrix

The consumers are tested independently. PowerModels.jl uses the existing Julia
binding and equivalent prepared inputs; it does not ingest the Rust
`DcContingencyReport` directly because Sam's #982 decision keeps bindings and
the PowerIO IR unchanged. Tellegen directly consumes the Rust
`DcContingencyInstance` and assembles the Rust report.

| Qualification | GridFM / DataKit | Tellegen | PowerModels.jl | Shared acceptance |
|---|---|---|---|---|
| Construct prepared post-outage inputs | Pending: no adapter/fork run | Implemented in test; CI queued | Passed using existing binding and equivalent prepared inputs | All real paths pass |
| Persistent equipment identity | Requirements documented; run pending | Implemented in test; CI queued | Passed for mapped bus/branch rows | No display-name/row-index identity |
| Duplicate labels with distinct IDs | Requirements documented; run pending | Implemented in test; CI queued | Passed in equivalent-input harness | Cases remain distinct |
| Reverse result delivery / request position | Requirements documented; run pending | Implemented in test; CI queued | Passed in equivalent-input harness | Request order restored |
| Wrong or swapped same-name case | Requirements documented; run pending | Implemented in test; CI queued | Passed negative control | Mismatch rejected |
| Unresolved equipment | Requirements documented; run pending | Implemented in test; CI queued | Passed control case | Explicit failure retained |
| Islanding | Requirements documented; run pending | Implemented as explicit Tellegen failure; CI queued | Passed islanding control | Explicit failure retained |
| Non-convergence / solver failure | Requirements documented; run pending | Solver-failure handling in report; CI queued | No shared-report claim | Typed result/failure retained |
| Successful sibling survives failure | Requirements documented; run pending | Implemented in test; CI queued | Passed equivalent-input case set | No sibling loss |
| Exact solution-to-input ownership | Requirements documented; run pending | Exact `Arc` owner checked in test; CI queued | Module/input equivalence checked; no cross-language Arc claim | Exact identity where a shared owner exists |
| Measurement axes and numerical checks | Column/sign mapping documented; run pending | Case9 angles/flows compared with tolerances; CI queued | PowerModels numerical checks passed | Versions and tolerances recorded |

### Current branch and CI evidence

- **PowerIO candidate:** `BurhanAbdullah/powerio:feat/dc-contingency-prob-api-current`
  at `caf15624908d1724e800b94c7ac58916de34ea29`, based on upstream
  `deec64a6e0927f38d7d4690d04c0eeac5abfd543`. The Rust, Julia-binding and
  Python workflows are queued without job records. This is not a CI pass.
- **Tellegen consumer:** `BurhanAbdullah/tellegen:test/dc-contingency-prob-api-current`
  at `ac081802f6106cba023e15f83095ff2a874d57b4`, based on upstream
  `fe0b5cbbc376801324a4e59f2ccedb37ac510cc1`. Its CI is queued without job
  records. This is not a consumer qualification pass yet.
- **PowerModels.jl consumer:** `BurhanAbdullah/PowerIO.jl:test/dc-contingency-prob-api`
  at `f87dd46502e2cac0e4e9519b4f356982bb2d9ecf`, based on upstream
  `f4c33f03f4a707c601049859a18518233638a036`. Its Julia 1.10, current Julia
  and documentation jobs completed successfully in run `52906069843`.
  The diff adds only a test harness and test-workflow wiring; `src/` and the
  public Julia binding are unchanged.
- **GridFM / DataKit:** source/schema requirements are documented, but no
  user-owned DataKit fork or executable adapter is available in the connected
  GitHub workspace. No dataset generation or GridFM consumer pass is claimed.

A queued, cancelled, stale, or jobless workflow is not a pass. The PowerModels.jl
success qualifies an independent equivalent-input consumer path, not direct
cross-language consumption of the Rust report.

## 6. Required executable checks

Run in a checkout with the exact branch head and record the output:

```bash
cargo fmt --all -- --check
cargo test -p powerio-prob
cargo test -p powerio --test dc_contingency
cargo clippy -p powerio-prob --all-targets --all-features -- -D warnings
```

The PowerModels.jl equivalent-input harness has passed. Re-run it after any interface change; complete the current Tellegen consumer run and a real GridFM/DataKit adapter run before claiming all consumers qualified. Use the same normalized case fixture and record solver versions, source digest, outage IDs, stable component axes, measurements, tolerances, and terminal outcomes.

The repository's full Rust/Julia/C/Python CI matrix must also pass on the proposed commit. A workflow that did not run is not a pass.

## 7. Merge and review gate

Do not open an upstream PR or tag Sam for API review until:

1. Rust checks and the full relevant CI matrix have actually passed.
2. Tellegen consumes the shared Rust contract directly, and the independent
   PowerModels.jl path validates equivalent prepared-input, identity, ordering,
   failure and numerical semantics through the unchanged Julia binding. A
   direct cross-language report API is outside this proposal because Sam's
   #982 decision keeps bindings and the PowerIO IR unchanged.
3. Identity, ordering, input/result ownership, partial-failure, and lifecycle tests pass in both consumers.
4. Numerical comparisons and known sign/dispatch differences are reported honestly.
5. The branch remains limited to `powerio-prob` plus documentation, without an unrequested facade or IR expansion.

Sam's review should validate the proposed data boundary after these gates are complete, not substitute for them.
