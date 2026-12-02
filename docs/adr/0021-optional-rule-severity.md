# ADR 0021: Severity for enabled optional rules

## Status

Accepted

## Decision

`checkBoundaries.additionalRuleSeverity` maps enabled optional rule IDs to
`error` or `warning`. The default is `error`. Built-in hard rules retain their
existing behavior. Exact exceptions suppress a matching diagnostic before any
severity is applied.

Warnings use GitHub and SARIF warning levels and a separate optional
`warnings` array in JSON. Existing `violations`, `meta.violation_count`,
status, and exit codes continue to represent errors. Existing editor and ESLint
consumers continue to read their supported error diagnostics. An independent
coverage failure still fails the scan.
