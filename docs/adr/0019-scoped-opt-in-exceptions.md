# ADR 0019: Scoped exceptions for opt-in rules

## Status

Accepted

## Decision

An optional rule exception names an enabled opt-in rule, exact normalized workspace-relative source file, exact import specifier, and a nonempty reason. It suppresses only that one rule for matching source import records. Reject duplicate matches, invalid paths, unknown or disabled rules and malformed entries. The existing hard rules are never suppressed, even if they report the same import. Default configuration contains no exceptions.

## Context and consequences

This permits incremental adoption without global weakening or wildcard-based exclusions. The policy does not evaluate production authorization and does not introduce warning severity until all CLI and adapter reporting consumers can represent it consistently. A reason is configuration metadata, not proof of approval. The scanner and graph audit continue to report observed imports even when the optional rule is excepted.
