# CLI Spec v1

## 1. Commands

Global information flags:

- `--help`, `-h`
- `--version`, `-V`

Use `boundra <command> --help` (or `-h`) for command-specific usage.

### 1.0 `init`

Initialize a Boundra workspace without overwriting application files.

Generated targets:
- `boundra.config.json`
- configured `apps/` and `domains/` directories

Options:
- `--root <path>` (default: `.`)
- `--name <kebab-case>` (default: root directory name)

Behavior:
- an existing `boundra.config.json` fails with `PROJECT-003`
- existing directories are preserved
- generated config is immediately accepted by `check-boundaries`

### 1.1 `create-domain <name>`

Create a domain scaffold.

Input rules:
- `<name>` must be `kebab-case`.

Generated targets:
- `<paths.domains>/[<parent-path>/]<name>/client/`
- `<paths.domains>/[<parent-path>/]<name>/server/`
- `<paths.domains>/[<parent-path>/]<name>/shared/`
- `<paths.domains>/[<parent-path>/]<name>/mcp/`
- `<paths.domains>/[<parent-path>/]<name>/tests/`
- `<paths.domains>/[<parent-path>/]<name>/<domain.manifestFile>`

Options:
- `--root <path>` (default: `.`)
- `--path <parent-path>` (default: empty; relative to `paths.domains`)

`--path` accepts one or more kebab-case directory segments, for example
`create-domain order --path commerce/core`. It rejects absolute paths, `.` and
`..` segments, and a domain name that already exists at another root.

### 1.2 `check-boundaries`

Analyze imports and detect boundary rule violations.

Resolution inputs:

- relative and workspace-relative imports
- root/relative-extends `tsconfig.json` `compilerOptions.paths`
- root `package.json#imports` local string mappings, including one `*` pattern

Resolving a package import alias makes existing boundary rules visible through
that alias. It does not guarantee that a deployment platform includes the
target source file in its server artifact.

Options:
- `--root <path>` (default: `.`)
- `--format text|json|github|sarif` (default: `text`)
- `--min-domains <positive integer>` (optional; also accepts `--min-domains=<n>`)

Coverage reporting:
- `paths.domains` is analyzed independently from `paths.apps`.
- Domains are discovered recursively by the configured manifest filename.
- JSON metadata includes `scanned_file_count` and `analyzed_domain_count`.
  `analyzed_domain_count` counts unique domains that contain at least one source
  file included by the configured scan, not merely loaded manifests.
- Text output warns when no source files or no domains were analyzed.
- Text output reports scanned file and analyzed domain counts for every completed scan.

- If `--min-domains` is set and the scan has no violations but covers fewer than
  the requested number of domains, the command returns `COVERAGE-001` and exit
  code 2. JSON uses the existing structured error shape with actual and expected
  coverage counts in context. If violations exist, they retain priority and exit
  code 1. Without the option, existing behavior and output remain unchanged.

CI reporting formats preserve the same exit codes. `github` emits GitHub Actions
annotations (run from the analyzed repository root). `sarif` emits a SARIF 2.1.0
document with scan-root-relative locations, rule IDs and invocation status;
redirect stdout to a report file for external tooling.


#### What the scan covers

The following behavior was verified with the published Boundra v0.13.1 CLI on
macOS arm64. See the [compatibility evidence](https://github.com/Oddmash/boundra/issues/288)
for the test workspaces and results.

| Source or import | Scan behavior |
| --- | --- |
| `.ts`, `.tsx`, `.js`, `.jsx` | The default scan includes these files. |
| `.svelte` | The default scan includes imports in the script section. |
| `.mts`, `.cts`, `.mjs`, `.cjs` | Add these extensions to `checkBoundaries.includeExtensions` alongside the defaults you still need. |
| `.astro`, `.vue` | Outside the default scan. Adding an extension does not enable a parser for that component format. |
| `import("./module")` | The checker can follow the literal path. |
| `import(target)` | The checker cannot determine the target from the variable. |

Use [the pilot workflow](user-guide.md) to inventory the project with
`migrate`, declare the intended `publicApi` paths, and set `--min-domains` to the
number of domains you expect to analyze. Check the scanned file and domain counts
after each change. A passing domain threshold can still leave file types or import
targets outside the scan.

### 1.3 `graph-domains`

Generate a domain dependency graph from domain manifests.

Options:
- `--root <path>` (default: `.`)
- `--format mermaid|json|dot|html` (default: `mermaid`)
- `--output <path>`

Use `boundra graph-domains --format html --output graph.html` to create an offline, searchable dependency view. Open the file in a browser. It shows declared, not observed, dependencies and requires no network or server.

### `completions <bash|zsh|fish>`

Print shell completion scripts generated from CLI help; save and load the script using your shell's normal completion mechanism. Startup files are never modified automatically.

### 1.4 `generate route <domain>/<name>`
### 1.5 `generate query <domain>/<name>`
### 1.6 `generate mutation <domain>/<name>`

Generate contract-centered template files.

Input rules:
- `<domain>` and `<name>` must be `kebab-case`.
- `<domain>` must already exist.

Options:
- `--root <path>` (default: `.`)

Side effects:
- Generated shared contract files are appended to the discovered domain
  manifest under `publicApi.shared`.
- Generated shared contracts are exported from the discovered domain root's
  `shared/public.ts`.
- Generated query and mutation adapters are exported idempotently from the
  discovered domain root's `client/public.ts`.
- Generation restores generated files, the manifest, and public barrels when a
  public API update fails, so retrying does not encounter partial output.
- Existing `publicApi.shared` entries are preserved and duplicate entries are not added.
- Generated contracts contain input/result schemas and inferred types.
- Generated route files bind a validated server implementation.
- Generated query/mutation files expose framework-neutral async client functions.

### 1.7 `add-dependency <domain>/<dependency>`

Declare that one domain depends on another domain.

Input rules:
- both names must be `kebab-case`
- both domains must already exist
- a domain cannot depend on itself

Options:
- `--root <path>` (default: `.`)
- `--dry-run` validates the same change and shows the manifest path and
  `dependsOn` values before and after. It leaves the workspace untouched.

Side effects when invoked without `--dry-run`:
- append `<dependency>` to the discovered `<domain>` manifest `dependsOn`
- preserve existing dependencies
- do not add duplicates

### 1.8 `generate resource <domain>/<name>`

Generate a contract-only CRUD resource scaffold.

Generated targets:
- `domains/<domain>/shared/contracts/<name>.ts`
- `domains/<domain>/client/resources/<name>.ts`

The shared file owns list/create/update/delete schemas and contracts. The
client file exposes typed functions and is exported idempotently from
`client/public.ts`. Boundra does not generate persistence, HTTP routes, UI, or
ORM code.

### 1.9 `impact <domain>`

Inspect the potential impact of changing a domain's public API using declared
`dependsOn` relationships. This command is read-only and does not scan imports.

Options:
- `--root <path>` (default: `.`)
- `--format text|json` (default: `text`)

The report lists direct consumers and indirect consumers separately, sorted by
domain name and without duplicates. The requested domain is excluded. JSON
contains `domain`, `direct_dependents`, `transitive_dependents` (indirect only),
and `meta` with `command` and `affected_domain_count`. An unknown domain or
invalid project returns exit code 2 and a structured error for JSON requests.
An isolated domain returns a successful empty report. This is a potential
change-impact report, not proof of runtime usage or a replacement for checks.

### 1.10 `doctor`

Check workspace readiness without modifying files. Without `--root`, discover
the nearest `boundra.config.json` in the current directory or its ancestors.
An explicit `--root` is checked exactly.

- `--root <path>` (optional)
- `--format text|json` (default: `text`)

Exit 0 indicates a valid project with analyzed domain sources, exit 1 indicates
empty scan coverage, exit 2 indicates missing or invalid configuration, and
exit 3 indicates scan errors. Successful and empty JSON reports contain
`status`, `root`, `domain_count`, `scanned_file_count`, `analyzed_domain_count`
and `meta.command`. Failures use structured CLI diagnostics. Doctor does not
evaluate boundary violations; run `check-boundaries` separately.

## 2. CLI UX Principles

- Boundary diagnostics include rule code, file, line, import, message, and suggestion.
- Successful scaffolding output includes one summary line plus created paths.
- JSON output keeps a stable schema for CI and AI parsing.
- CLI failures include a stable code, context, and actionable suggestion.
- When JSON is requested, project/config failures are emitted as JSON.

## 3. Machine-Readable Output (JSON)

```json
{
  "status": "failed",
  "violations": [
    {
      "rule": "BR-001",
      "file": "domains/order/client/use-order.ts",
      "line": 12,
      "import": "domains/order/server/order-service",
      "message": "client layer cannot import server layer",
      "suggestion": "move shared contract to shared layer or call through an API boundary"
    }
  ],
  "meta": {
    "command": "check-boundaries",
    "violation_count": 1,
    "scanned_file_count": 24,
    "analyzed_domain_count": 2
  }
}
```

## Explicit violation baseline

`boundra baseline create [--root <path>]` prints a versioned JSON snapshot to
stdout. Redirect it to a file intentionally; existing files are never modified
by the CLI. `boundra baseline check --baseline <path> [--root <path>]
[--format text|json]` performs a full scan and classifies new, existing and
resolved violations. A fingerprint consists of the rule, relative source file,
and import specifier, with occurrence counts. Line changes are ignored; renames
are conservatively treated as new violations and resolved old entries.
Exit 0 permits existing violations only, 1 indicates new violations, and 2
rejects malformed baselines, failed scans or decreased analyzed domain coverage.
The standard `check-boundaries` command is unchanged and never uses a baseline implicitly.

## Read-only migration planning

`boundra migrate [--root <path>] [--from <relative-path>] [--format text|json]`
inspects direct child directories of an explicitly selected source or a unique
conventional directory (`domains`, `src/domains`, `features`, `src/features`).
The plan lists candidate names, detected layer directories, manifest presence,
source coverage, unique import specifiers and warnings. It skips unsupported
names, empty candidates and symbolic-link candidates. Ambiguous layouts and
invalid paths fail with exit code 2. No configuration, manifest or source file
is created, modified or moved. Review all candidates before adoption.

## Changed-file reporting

`boundra check-changed --base <ref> [--root <path>] [--format text|json]`
resolves the explicit Git base and reports focused and other violations from a
complete workspace scan. It includes staged, unstaged and untracked paths;
deletions, renames and non-source changes conservatively focus the full result.
Exit 1 still means any full-scan violation, including unchanged files. Invalid
Git references or failed/empty scans return 2. Nothing is modified.

## 4. Rule explanations

`boundra explain BR-001 [--format text|json]` explains a built-in boundary
rule without loading a workspace. Rule codes BR-001 through BR-012 are accepted
case-insensitively. Text includes the cause, valid and invalid examples, and
resolution guidance. JSON contains `rule`, `title`, `description`, `reason`,
`invalid_example`, `valid_example`, `suggestion`, and `meta.command`. Unknown
rules and invalid options return exit code 2; JSON requests retain structured
errors. This describes the rule, not the result of a project-specific scan.

## 5. Watch mode

`boundra watch [--root <path>] [--format text|json] [--interval-ms <n>]
[--min-domains <n>] [--once]` runs a full boundary check immediately and then
polls with a default 1,500 ms delay (minimum 250 ms). It serializes scans and
emits only changed results, so bursts are coalesced and all source, config,
manifest and alias changes are evaluated without caching. Stop with Ctrl+C.
JSON emits one compact event per line: `event`, `exit_code`, `report` (the
ordinary check output) and `meta.command`. `--once` returns the check exit code;
continuous watch keeps running through violations and configuration errors.

## Observed dependency audit

`boundra audit [--root <path>] [--format text|json]` reports cross-domain import
relationships alongside manifest declarations. It scans the same included files
and uses the same lexical alias/path resolution as the boundary checker. Each
edge is classified as `declared_and_observed`, `declared_only` or `observed_only`.
Observed edges include workspace-relative source file, line, import specifier
and normalized target path. The report includes total scanned files and per-domain
source coverage. A declared-only edge is not proof that a dependency is unused;
ignored files, unsupported aliases/import syntax and non-source dependencies may
not appear in the scan. Resolved target paths are lexical evidence, not proof of
file existence, build/runtime resolution or authorization. Same-domain imports
and external or unclassified targets are excluded from the edge set.

Output is deterministic and read-only. Exit 0 indicates a completed report, even
with dependency drift; exit 2 indicates invalid configuration or options, and
exit 3 indicates a failed scan. Use `check-boundaries` separately for enforcement.
Existing `graph-domains` and `impact` remain declared-only and unchanged.

### Optional file-cycle report

`boundra audit --file-cycles [--root <path>] [--format text|json]` also reports
strongly connected groups of scanned source files, including self-imports.
File targets use the existing workspace alias resolver, then an exact scanned
path or a unique extension/index candidate from the configured extensions. A
fallback remains unresolved if an existing file outside the scan could also
match the import. Unscanned symbolic links or candidates reached through such links
also keep the fallback unresolved without probing the link destination. Relative
imports that leave the workspace are unresolved.
Ambiguous and unresolved or external import records are counted but never
invented as edges. The report includes the source import lines for each internal
edge in a cyclic group. Type-only and runtime import references are not
separated by the existing parser; this is source dependency evidence, not a
runtime cycle diagnosis. The group algorithm is iterative and linear in the
number of graph vertices and edges after resolution and ordering. Findings are
read-only; the exit code and normal audit output are unchanged.

### Optional rule severity

Optional rule warnings appear in text, GitHub annotations and SARIF. JSON
includes a `warnings` array only when present. Warnings do not enter
`violations`, change `meta.violation_count`, or cause a failing exit on their
own. The scan's coverage requirement still applies.

### Read-only architecture queries

- `boundra stats [--root <path>] [--format text|json]` summarizes scan coverage,
  relationship classifications, and incoming/outgoing declared and observed
  coupling per domain. A relationship that is both declared and observed
  contributes to each respective count.
- `boundra why <from> <to> [--root <path>] [--format text|json]` shows one
  shortest directed domain path over the union of declared and observed edges,
  including each step's classification and source evidence. Equal-length paths
  are resolved by domain name. A missing path is a successful result with an
  empty path. Unknown domains produce an input error.
- `boundra diff <before-audit.json> <after-audit.json> [--format text|json]`
  compares two reports saved with `boundra audit --format json`. It lists added
  or removed domains and changes to the presence or classification of domain
  edges. Import line movement, evidence-only edits, coverage-only changes and
  optional file-cycle data do not change the diff. Snapshots must retain the
  metadata produced by `audit`, including the scan coverage fields. Snapshot
  paths are relative to the current directory unless absolute.

These queries are read-only. A completed report exits 0 regardless of findings.
Invalid commands, snapshots, configuration or domain names exit 2, and failures
to scan live sources exit 3. Paths and counts reflect audit coverage and lexical
resolution. Use `check-boundaries` for enforcement and `impact` for its existing
declared-graph contract.

### Offline dependency report

Save a standalone report with `boundra audit --format html --file-cycles > audit.html`.
Open the file in a browser to search domain names, filter relationship kinds, and
expand a relationship to see source evidence. Domain coverage shows files scanned
and observed incoming/outgoing relationship counts. The optional cycle section
reports ambiguous and unresolved or external file imports separately from domain
relationships. No network connection is needed. Text and JSON remain available
for terminal and automation workflows.

### GitHub Actions template

Run `boundra ci-template` to print a GitHub Actions workflow for a pnpm project.
The repository must declare pnpm in `packageManager`, commit its lockfile, and
install Boundra as a project dependency. The workflow checks the project on
pull requests and requires at least one scanned domain. Save the output under
`.github/workflows/` after reviewing it. The command writes only to stdout.

### Dependency declaration reconciliation

Run `boundra audit --dependency-plan [--root <path>] [--format text|json]` to
review observed edges missing from domain manifests. The plan identifies edges
that use a target's public API and rejects candidate edges with internal paths,
explicit policy denials, or cycles against the declarations planned so far.
Candidates are evaluated in source/target name order. A cycle rejection means
the edge is incompatible with the earlier choices in that plan.

A plan writes no files. Text output names the audited workspace and instructs
you to run the shown `add-dependency` command from that directory. JSON
includes the absolute `workspace_root` and an `apply_args` array for each
proposed edge. Pass that array as separate CLI arguments, including its
absolute `--root`. If the root cannot be represented as UTF-8, both JSON
fields are null.

The declaration command revalidates the current project. Re-run the audit after
changing source or configuration. The plan rejects both HTML output and
`--file-cycles`. Use ordinary audit mode for those reports. The plan only
proposes missing declarations supported by scan evidence.

For a workspace alias that lands on a directory, the boundary checker and
dependency queries can use a single scanned `index.ts`, `index.tsx`,
`index.js`, or `index.jsx` file when there is no
competing file, directory package metadata, or symlink. A query shows the
resolved index path in its evidence. The commands keep the lexical path when the
directory itself is already public or the directory lookup is uncertain.

After reviewing a plan, run `boundra audit --dependency-plan --apply` to apply
the currently proposed declarations as a batch. The command refuses the batch
when any edge requires manual review or when the manifest graph has changed
since planning. Boundra manifest writers lock the workspace coordination
file `.boundra-dependency.lock` during writes. The operating system releases
the lock when the command exits, including after interruption. Keep the
empty coordination file in place so concurrent commands use the same lock.
A writer with read access to an existing coordination file can lock it on
supported filesystems without modifying its permissions. Wait for an active
writer to finish before retrying.

The command first checks that the caller can open each original for writing
and that the staged files can retain the originals' ownership and access
controls. It stops before writing manifest contents when
these controls cannot be matched. This can occur with a custom ACL or a
filesystem that cannot report the necessary access metadata.

After that preflight, the command stages the original and replacement bytes.
If a replacement fails, it restores earlier changes when both their contents
and access controls still match. When a restore fails, the diagnostic gives
the retained original file path for manual recovery. Avoid editing manifests
with external tools during a batch. A successful repeat has zero pending
declarations.
