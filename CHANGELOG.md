# Changelog

All notable changes to Boundra are documented in this file.

The format follows Keep a Changelog and versions follow Semantic Versioning.

## [Unreleased]


## [0.13.2] - 2026-12-10

### Fixed

- Restore fresh Windows x64 npm CLI installs when the release ZIP stores the executable at its root.

### Documentation

- Describe scanned file types, import forms, and the limits of the minimum-domain check in all four CLI references.

## [0.13.1] - 2026-12-09

### Fixed

- Show the cause and recovery steps first in the development Error View, with the host or system color scheme.
- Distinguish CLI launch failures, invalid scan output, and reported boundary violations.
- Track diagnostics for each open URI in the standalone LSP preview.

## [0.13.0] - 2026-12-02

### Added

- Apply reviewed dependency declarations as a batch with `boundra audit --dependency-plan --apply`. The command verifies manifest ownership and access controls before staging content.

## [0.12.1] - 2026-12-02

### Fixed

- Resolve unambiguous directory aliases to their scanned index files in boundary checks and dependency queries.

## [0.12.0] - 2026-12-02

### Added

- Preview missing manifest dependencies with `boundra audit --dependency-plan`. Review the import evidence for each proposed relationship before making a change.

### Changed

- Use shared workspace and import analysis for boundary checks, dependency audit queries, and doctor.

### Fixed

- Resolve TypeScript aliases and source-relative imports when `paths.domains` is the workspace root.

## [0.11.0] - 2026-12-02

### Added

- Save a self-contained dependency audit as HTML with search, filters, evidence, and optional cycle details.
- Print a reviewable GitHub Actions workflow for pnpm projects with `boundra ci-template`.
- Add opt-in BR-011 for transitive domain denials and BR-012 for domain source layout.

### Changed

- Compile scan ignore patterns once per traversal while preserving match behavior.

## [0.10.1] - 2026-12-02

### Fixed

- Preserve dependency evidence and source line numbers after local named exports.

## [0.10.0] - 2026-12-02

### Added

- Add `boundra stats`, `boundra why`, and `boundra diff` for coupling, path evidence, and audit snapshot comparison.
- Allow enabled additional rules to report warnings through `additionalRuleSeverity`.
- Document existing-project adoption, version migration, and the verified Next.js development watcher workflow.

### Fixed

- Keep ambiguous file-cycle targets unresolved when a fallback crosses an unscanned symbolic link.

## [0.9.1] - 2026-12-02

### Fixed

- Keep simultaneous npm CLI launches from reading or overwriting a partially extracted native binary.

## [0.9.0] - 2026-12-01

### Added

- `boundra audit` compares declared and observed domain dependencies with source evidence and scan coverage.
- Add opt-in BR-008 through BR-010 and exact scoped exceptions for enabled additional rules.
- Add optional file-cycle evidence to the dependency audit.

### Changed

- Improve development Error View accessibility, focus restoration, responsive layout and editor feedback.
- Expand multi-domain benchmark coverage without changing default analyzer behavior.

## [0.8.1] - 2026-11-27

### Changed

- Use a local JSON token source for the development diagnostics overlay while preserving rendered styles and package entrypoints.
- Prepare the independently versioned VS Code 0.1.2 pre-release with clearer Marketplace discovery and installation guidance.

## [0.8.0] - 2026-11-25

### Added

- inspect direct and indirect domain consumers with `impact <domain>` in text or JSON
- add workspace doctor, rule explanations, watch mode, migration planning, explicit baselines, changed-file reports, offline graph views, and shell completions
- support declarative additive domain restrictions and GitHub/SARIF reporting
- provide an ESLint adapter and read-only architecture MCP and LSP previews

### Fixed

- improve Vite diagnostics reconfiguration and HTTP consumer conformance coverage
- prepare the independently versioned VS Code 0.1.1 pre-release with lifecycle regressions and Marketplace setup guidance

## [0.7.0] - 2026-11-25

### Added

- optional `check-boundaries --min-domains <n>` coverage gate for CI with structured `COVERAGE-001` diagnostics
- generate localized public reference guides and agent-readable documentation from the authoritative sources

### Changed

- move canonical repository metadata, CLI release downloads, and documentation to Oddmash/boundra without renaming the npm package

- index discovered domain roots for boundary analysis and coverage reporting instead of repeatedly scanning every root
- sort source paths for deterministic diagnostic output
- redesign the website's boundary inspection animation to show the source, rule and verdict using one synchronized flow

### Fixed

- normalize case-insensitive HTTP content-type overrides and avoid delaying bounded error diagnostics on pending stream cancellation
- preserve Vite diagnostics for failed or malformed CLI checks
- cover empty boundary and runtime diagnostic summaries with exact regression assertions

## [0.6.0] - 2026-09-14

### Added

- recursive manifest-backed domain discovery below `paths.domains`
- stable manifest-name-to-domain-root mapping for nested domain layouts
- `create-domain --path <parent-path>` for safe nested domain scaffolding
- root `package.json#imports` resolution for exact aliases and single-wildcard patterns

### Changed

- use discovered domain roots for boundary analysis, coverage reporting, code
  generation, dependency updates, and graph inputs
- treat directories without the configured domain manifest as organizational
  groups instead of implicit domains
- document the boundary between alias validation and deployment artifact tracing

### Fixed

- reject duplicate domain names deterministically across nested roots
- prevent nested domain creation through symlinked child paths
- reject package import alias targets that escape the workspace
- preserve exact alias matching so similarly prefixed imports do not resolve accidentally

## [0.5.0] - 2026-08-28

### Added

- public `boundra/config` package subpath for typed configuration authoring
- `BoundraConfig` TypeScript types aligned with configuration fields currently
  consumed by the Rust project model
- `defineConfig()` identity helper with literal inference preservation
- dedicated config type/runtime tests and clean-room verification of the packed
  `boundra/config` named export
- configuration authoring documentation

### Changed

- include the config TypeScript surface in the published `boundra` package build
- document `packages/config` as the framework-neutral configuration authoring
  surface while keeping native CLI discovery on `boundra.config.json`

## [0.4.0] - 2026-08-28

### Added

- framework-neutral browser development error view through `boundra/ui`
- configurable BR-003 capability classification for external dependencies,
  workspace packages, and application paths
- configurable shared-layer denied capabilities with backward-compatible defaults
- fixture-driven parser correctness corpus for exact source, line, and import-path
  regression coverage

### Changed

- reuse the shared development error view renderer from the Vite adapter
- support explicit runtime and boundary reporting for Next.js and other browser
  hosts

### Fixed

- improve Svelte import scanning by masking markup while preserving script blocks
- detect multiple `require()` and dynamic `import()` calls on the same line
- reduce import-parser false positives around comments, strings, method-like calls,
  non-literal imports, escaped paths, and UTF-8 source text

## [0.3.0] - 2026-08-25

### Added

- multi-diagnostic navigation for runtime validation issues and boundary
  violations in the development error view
- safe diagnostic report copying and boundary file navigation through the Vite
  development server

### Changed

- preserve runtime diagnostics independently from boundary re-check state
- support keyboard dismissal, responsive layouts, and accessible diagnostic
  source navigation
- keep the Rust rules engine compatible with the latest Clippy lint set

## [0.2.2] - 2026-08-20

### Added

- boundary scan coverage metadata and empty-scan warnings
- bounded structured HTTP errors with a safe response-header allowlist

### Changed

- avoid BR-003 false positives for generated contract and schema-provider imports
  when the application root is the workspace root
- export generated query, mutation, and resource adapters through the client
  public API without duplicating equivalent exports
- roll back generated files, manifests, and public barrels when generation cannot
  complete

## [0.2.1] - 2026-07-21

### Added

- per-call `AbortSignal` propagation through Boundra clients and transports
- compact root layouts for domains that expose exactly one public API layer

### Changed

- preserve intentional request cancellation instead of wrapping it as `RUNTIME-003`

## [0.2.0] - 2026-07-21

### Added

- BR-006 enforcement for cross-domain public imports missing from `dependsOn`
- Svelte scanning and Vite hot-update diagnostics by default
- relative `tsconfig extends` alias resolution with `baseUrl` support

### Changed

- apply configured app, domain, and package roots throughout boundary analysis
- reject cyclic domain dependency graphs and prevent cycle-producing dependency updates

## [0.1.2] - 2026-07-03

### Added

- BR-005 enforcement for app imports that bypass a domain's declared public API
- provider-neutral validation issues and safe JSON serialization for runtime errors
- a development-only Vite overlay for runtime and boundary diagnostics
- `boundra init` and a checksummed native CLI launcher in the npm package
- a framework-neutral HTTP transport and CRUD resource contract generator
- reproducible 1k/10k-file boundary benchmarks with a CI regression smoke gate

## [0.1.1] - 2026-07-02

### Added

- schema-backed route, query, and mutation contracts
- framework-neutral TypeScript client and server runtime
- BR-001 through BR-004 boundary analysis
- domain scaffolding, dependency graphing, and code generation
- structured CLI diagnostics and machine-readable boundary output
- clean-room packaging verification

### Changed

- publish the TypeScript runtime through the single `boundra` npm package
- distribute the native CLI through checksummed GitHub Release archives
- generate contracts that import runtime APIs from `boundra`

## [0.1.0] - 2026-07-01

Accidental workspace snapshot. This version has no supported runtime exports or
CLI entry point and should not be installed.
