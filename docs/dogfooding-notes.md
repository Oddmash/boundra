# Dogfooding Notes

## 2026-12-02: VueUse workspace adoption

The pilot installed Boundra v0.13.0 from npm and ran it against a disposable
checkout of [VueUse at 6680e57](https://github.com/vueuse/vueuse/tree/6680e578f1499c2071dcbf2c8e94dd0aa235745c).
It added one workspace config and two manifests, for `packages/core` and
`packages/shared`. Both manifests declared their existing `index.ts` as the
public shared entry point. Boundra used VueUse's existing `@vueuse/shared`
TypeScript alias unchanged. The scan covered 720 files and analyzed both
pilot domains. The pilot covered boundary analysis of these two packages.

The first report showed 174 BR-006 findings for the undeclared `core → shared`
edge and one BR-004 finding for a test's relative import of `shared/useCounter`.
The package root already exports `useCounter`. Both `boundra why core shared`
and the dependency plan listed 175 import sites. The plan required manual
review of the internal import. Running batch apply at this point returned
exit code 2 and left the manifest byte-for-byte unchanged.

In the disposable checkout, using `@vueuse/shared` for that one test import
made the edge eligible for application. After reviewing the plan and applying
it, `check-boundaries --min-domains 2` returned zero violations at the same
coverage. Seven warm runs through the npm launcher had a median of 169.6 ms
on macOS arm64. The test import was restored and the tracked VueUse files
matched the pinned commit. The pilot did not run VueUse's build or browser
tests. Published v0.12.1 and v0.13.0 also returned byte-identical JSON
and identical exit codes on both the clean and the original violating
configuration.

## 2026-12-02: Pinia workspace adoption

The pilot used the published Boundra v0.12.0 npm package with
[Pinia at 990d5a1](https://github.com/vuejs/pinia/tree/990d5a173887c8c4da8317142a47dcda1e502038).
A disposable checkout added one Boundra config pointing to `packages` and one
manifest each for `packages/pinia` and `packages/testing`. The manifests
declared the packages' `src/index.ts` files as public. The default check
scanned 125 files and analyzed both pilot domains. Vue single-file components
are outside that default scan.

The existing bare `pinia` alias points to `packages/pinia/src`. TypeScript
resolves the directory to its index file. Boundra retained the directory as
the target, which produced six BR-004 findings and a dependency plan that
required manual review. [Issue #274](https://github.com/Oddmash/boundra/issues/274)
tracks the directory lookup.

In the disposable checkout, pointing the same alias directly to
`packages/pinia/src/index.ts` changed all six findings to BR-006 for the
single missing `testing → pinia` declaration. The dependency plan and
`boundra why testing pinia` reported the same six source imports. After a
dry run and explicit application of that declaration, the check completed
with zero diagnostics. The median of seven warm CLI launcher runs was
29.9 ms on macOS arm64. The alias change was restored and tracked upstream
files matched the original checkout. This pilot covered boundary scanning,
with Vue component analysis and the upstream application build outside its scope.

## 2026-07-21: Framework Layout and Dependency Integrity Audit

### Findings

- `paths.domains` controlled manifest loading but the rule engine still assumed
  a root `domains/` folder.
- `.svelte` was supported only when manually configured and did not trigger the
  Vite boundary overlay.
- generated framework aliases in an extended `tsconfig.json` were invisible to
  boundary resolution.
- cross-domain public imports could bypass `dependsOn`, and manifest cycles were
  accepted.

### Resolution

- propagate configured app, domain, and package roots into boundary checks
- include Svelte in scanner and Vite defaults
- resolve relative TypeScript config inheritance with alias overrides
- add BR-006 for undeclared public imports
- reject dependency cycles during project loading and before `add-dependency`
  writes a new edge

## 2026-07-10: Real Repository Parser and Performance Audit

### Scope

Boundra was run against a clean Git snapshot of a local four-app Next.js
monorepo containing 773 tracked TypeScript and JavaScript files. Import
extraction was compared by file and module path with the repository's
TypeScript 6 `preProcessFile` output.

The same release CLI was also measured against the real snapshot and the
existing synthetic 1,000-file and 10,000-file fixtures.

### Findings

- TypeScript reported 2,605 raw entries, including four duplicate module
  augmentation references. Boundra reported 2,601 raw imports after fixes.
- After de-duplicating by source file and module path, both scanners produced
  the same 2,559 entries: zero missing imports and zero extra imports.
- Four dynamic imports with interpolated template paths were initially treated
  as static paths. Boundra now ignores interpolated templates while retaining
  static template literal imports.
- A normal commented `tsconfig.json` initially failed strict JSON parsing.
  Boundra now parses TypeScript configuration as JSONC, including comments and
  trailing commas.
- The populated working tree initially produced 11,993 imports because Next,
  Turbo, and agent worktree output was scanned. Default ignores for `.next`,
  `.turbo`, and `.claude/worktrees` reduced that to 2,605; the four entries
  beyond the clean snapshot came from generated `next-env.d.ts` files.

### Performance

Measured on macOS arm64 with Node.js 24.14.0 and the release CLI:

- real 773-file snapshot: 30-40 ms, maximum RSS 3.98 MB
- synthetic 1,000 files: 22.49 ms cold, 19.62 ms warm median, 2.59 MB maximum RSS
- synthetic 10,000 files: 178.12 ms cold, 244.19 ms warm median, 5.97 MB maximum RSS

All runs completed with zero boundary violations in their valid fixtures.

### Decision

Keep the lightweight parser for the current stabilization phase. The real
repository exposed narrow compatibility issues that were fixed without an AST
backend, while normalized import coverage matched TypeScript exactly and the
10,000-file fixture remained below 250 ms warm median.

Reconsider SWC or another full parser only when a broader real-repository corpus
shows syntax-related false negatives, or when new analysis requires AST
semantics that the import scanner cannot represent safely.

## 2026-07-01: Promote the Dogfood Slice to a Public Example

The completed dogfood slice now has stable contracts, runtime behavior, and CI
coverage. It is no longer only an internal fixture, so it lives at
`examples/order-billing` as a self-contained Boundra project.

The repository reserves `apps/` for real deployable products such as a web,
admin, or API application. Example verification still exercises the same
route/query/mutation flow, boundary rules, and domain graph through the example
project root.

## 2026-07-01: Repeatable TypeScript Dogfood Slice

### Goal

Turn the temporary sandbox validation into a committed, repeatable TypeScript
consumer flow. This slice must validate generated contracts with the TypeScript
compiler, not only with Rust fixture assertions.

### Scope

- add the minimum pnpm workspace and TypeScript configuration
- create `order` and `billing` through `create-domain`
- generate one route, query, and mutation through the Boundra CLI
- consume generated public contracts from `examples/order-billing`
- declare `billing -> order` in the billing manifest
- keep the app framework-neutral; do not add Next.js, React, an ORM, or a new
  runtime abstraction

### Acceptance Criteria

The slice is complete when all of the following commands pass against committed
files:

```bash
pnpm typecheck
cargo test --workspace
cargo run -p boundra-cli -- check-boundaries --root examples/order-billing --format json
cargo run -p boundra-cli -- graph-domains --root examples/order-billing --format json
```

The graph output must contain `billing -> order`, generated contracts must be
registered in each domain manifest, and the example must import contracts
through their declared public API paths.

### Learning Target

Record concrete friction around generated placeholder types, runtime helpers,
manifest edits, and public API imports. Use those observations as input to the
schema-backed codegen specification instead of choosing a schema model in
advance.

### Result

The committed slice passes all acceptance commands:

- the TypeScript compiler resolves generated contracts and `boundra`
- `examples/order-billing` consumes the three manifest-declared shared contracts
- a billing server workflow imports an order contract through its declared
  public API without a BR-004 violation
- the graph contains the `billing -> order` edge
- `pnpm verify-example` repeats the complete local and CI validation path

### Observed Friction

- `dependsOn` still requires a manual manifest edit; there is no CLI workflow
  for declaring a domain dependency
- generated input and result types are `Record<string, never>`, so they prove
  wiring but cannot model a useful feature yet
- generated query and mutation hooks are compile-safe placeholders rather than
  executable client adapters
- consumers import manifest-listed contract files directly because generation
  does not maintain a shared public barrel

### Next Decision

Define schema-backed codegen from these constraints. The specification must
choose the contract source of truth, generated-file ownership, and public export
strategy before implementation. Separately specify how domain dependencies are
added without manual manifest editing.

### Resolution

The follow-up framework slice resolved the four observed gaps:

- contracts now use Zod input/result schemas with inferred TypeScript types
- `boundra` validates client transport and server handler boundaries
- generated query/mutation files are executable framework-neutral client
  adapters
- generation maintains `shared/public.ts` exports
- `add-dependency <domain>/<dependency>` updates `dependsOn` idempotently
- CLI and runtime failures now expose stable codes and recovery suggestions

The dogfood command executes valid route/query/mutation flows and verifies an
invalid input produces `RUNTIME-001`.

## 2026-07-21 Presence Integration

### What Was Tested

- adopted Boundra in a SvelteKit image-analysis application
- declared four existing domains and replaced internal app imports with public APIs
- wrapped a multipart image-analysis mutation with client and server runtime validation
- enabled the Vite overlay and boundary checks in the normal project workflow

### Observed Friction

- each analysis call needs its own `AbortSignal`, but `BoundraClient` could not
  pass call context to a transport
- wrapping intentional fetch cancellation as `RUNTIME-003` made UI cancellation
  indistinguishable from a network failure
- multipart encoding belongs in the application adapter and does not require a
  framework-owned serializer

### Resolution

- add optional `BoundraCallOptions` to query and mutation calls
- forward call options to custom transports and `AbortSignal` to HTTP fetch
- preserve intentional cancellation instead of wrapping it as a transport failure

## 2026-06-16

### What Was Tested

Created a temporary sandbox flow to verify Boundra as a framework workflow before committing any example app:

- created `order` and `billing` domains with `create-domain`
- generated:
  - `billing/create-invoice` route
  - `order/get-order` query
  - `order/submit-order` mutation
- consumed generated contracts from an app-like `apps/sandbox` location
- added `@domains/*` and `boundra` path aliases in a temporary root `tsconfig.json`
- set `billing` to depend on `order`
- ran:
  - `cargo test`
  - `check-boundaries --format json`
  - `graph-domains --format json`
  - `graph-domains --format mermaid`

### Result

The first dogfooding pass looked healthy:

- generated contracts imported `boundra` helper types correctly
- generated shared contracts were registered in `domain.json` `publicApi.shared`
- sandbox app code could import generated contracts through `@domains/*`
- `check-boundaries` passed with no violations
- `graph-domains` showed `billing -> order`

### Decision

Do not commit the temporary sandbox app or sample domains yet.

Reason:

- they are validation artifacts, not official examples
- the TypeScript app/tooling setup is not established yet
- committing them now would blur the line between dogfood, fixture, and product example

Keep the learning, discard the temporary files unless they become a deliberate fixture or example later.

### Why Some Crates Are Empty

The following crates are intentionally present as placeholders:

- `crates/analyzer`
- `crates/codegen`
- `crates/graph`

They are empty because the current MVP keeps orchestration simple:

- graph output currently lives inside `boundra-cli`
- code generation currently lives inside `boundra-cli`
- analyzer responsibilities are currently split between `parser`, `rules`, and `core`

This avoids premature crate boundaries while the APIs are still changing.

Move code into these crates only when:

- the logic becomes large enough to reuse outside the CLI
- CLI code becomes hard to maintain
- there is a stable public Rust API to expose
- dogfooding proves the boundary is worth the extra crate complexity

Until then, the empty crates are roadmap markers, not missing implementation.
