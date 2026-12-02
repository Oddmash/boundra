# Boundary Performance

Boundra performance claims use a reproducible synthetic workspace rather than
informal observations from small examples.

## Run

```bash
cargo build --release -p boundra-cli
pnpm benchmark:boundaries
pnpm benchmark:boundaries:large
node scripts/benchmark-boundaries.mjs --files 50000 --domains 100 --iterations 5
node scripts/benchmark-boundaries.mjs --files 100000 --domains 100 --iterations 5
```

The default one-domain fixture preserves the existing app-only workload. Set
`--domains` above one to distribute generated files across application and domain
shared layers, with declared cross-domain dependencies. The fixture exercises
manifest loading, import scanning, alias resolution, domain indexing and rule
evaluation. `--files` counts generated consumer modules; each domain contributes
one additional public source file. The benchmark rejects unexpected coverage,
nonzero exit codes, or diagnostics. Fixture creation is excluded from timings.

Reported values:

- first-run wall time (`cold_ms`)
- median subsequent wall time (`warm_median_ms`), averaging the middle two samples for an even count
- individual elapsed samples (`samples_ms`), domain count and actual scanned file count
- maximum observed resident set size (`max_rss_mb`) where `/usr/bin/time`
  exposes it
- operating system, architecture, Node version, file count, and iterations

## Regression Gate

CI runs a 1,000-file smoke benchmark with deliberately broad ceilings. The
gate is intended to catch catastrophic regressions, not normal runner variance.
Release decisions should compare repeated results on the same environment.

## Incremental scan experiment (2026-11-25)

Run `cargo test --release -p boundra-cli --test incremental-experiment -- --nocapture`.
The experiment retains exact source contents and extracted imports in memory,
re-enumerates included files each time, and re-evaluates rules against the
current project model. It compares complete import records, coverage and
violations after source edits, file addition/deletion, alias/manifest updates,
and ignore configuration changes in a 1,000-file two-domain synthetic workspace.

Four local release-mode samples (`darwin-arm64`) gave full/cached warm times
of approximately 16.7–19.0 ms / 16.5–20.0 ms and one-edit times of
16.3–20.6 ms / 16.5–21.7 ms. These measurements exclude project loading and
startup. The candidate did not demonstrate a consistent improvement, so the
cache remains test-only and is not enabled in the published CLI. Future
evaluation should measure a real workspace and memory impact before any rollout.

## Current Baseline

Local baseline captured on 2026-07-03 (`darwin-arm64`, Node 24.14.0):

| Files | Cold | Warm median | Peak RSS |
| ---: | ---: | ---: | ---: |
| 1,000 | 20.74 ms | 18.92 ms | 2.55 MB |
| 10,000 | 163.32 ms | 164.20 ms | unavailable in sandbox |

Run the benchmark again on each release candidate and record materially changed
results in the matching release note. Do not compare different hardware as if
the results were equivalent. Linux CI reports peak RSS through `/usr/bin/time`.

For environments that cannot read process resource usage, pass `--no-rss` to
measure wall time without invoking `/usr/bin/time`. RSS is then reported as
null; do not use this mode for memory regression comparisons.

The compiled ignore matcher precomputes pattern boundary strings once per scan. Run `cargo test --release -p boundra-parser compare_ignore_matcher_performance -- --ignored --nocapture` for isolated CPU comparison, and `BOUNDRA_PROFILE_FILES=10000 cargo test --release -p boundra-cli --test analysis-profile -- --ignored --nocapture` for project-load, scan/extraction and rule-evaluation timings. On a darwin-arm64 local synthetic run (100 domains, 10,000 modules), the warm scan median changed from 416.28 ms to 378.47 ms; a separate 100,000-path comparison that included path normalization on both sides measured median matcher times of 152.5 ms before compilation and 31.6 ms after compilation, with identical ignore decisions. These are exploratory samples, not a portable end-to-end speed guarantee or RSS claim.
