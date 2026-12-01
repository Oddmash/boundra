# ADR 0018: Additive opt-in boundary rules

## Status

Accepted

## Context

Existing applications rely on BR-001 through BR-007 and their diagnostic and exit-code contracts. Additional architecture constraints must not make an existing clean project fail merely by upgrading.

## Decision

Use `checkBoundaries.additionalRules` as an explicit list of additional rule IDs. The default is empty. Reject duplicate and unknown IDs during project validation. The initial supported IDs are BR-008 (domain to application), BR-009 (domain implementation to domain tests), and BR-010 (workspace package to domain internals).

These rules report ordinary error-level boundary violations and do not disable or override existing rules. Use the current resolver and discovered domain roots, not guessed paths or runtime import execution. A configured application root of `.` retains the existing exclusion of domain and package roots.

## Consequences

Existing behavior and output schemas remain unchanged unless rules are enabled. Rule severity profiles, scoped exceptions, structural checks of files without imports and transitive analysis are separate follow-up work. Lexical resolution is not a proof of runtime isolation.

The Rust core and rules crates are marked `publish = false` and are internal implementation crates. New enum variants and config struct fields affect internal Rust source matches and literals; the supported CLI and TypeScript configuration contracts remain additive.
