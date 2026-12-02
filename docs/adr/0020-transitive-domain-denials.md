# ADR 0020: Opt-in transitive domain denials

## Status

Accepted

## Decision

BR-011 checks the existing `denyDomainDependencies` policy against observed
cross-domain imports. It reports one shortest path of at least two domain
hops per limited source and denied target. Equal paths are ordered by domain
name and the diagnostic references the first import on the selected path.
BR-007 still checks direct imports independently.

Use the existing source scan and lexical resolver. Exclude declared-only
relationships, unresolved imports and same-domain edges. This is domain-level
reachability, so consecutive hops can come from different source files within
an intermediate domain. It covers the same import kinds as existing rules.

BR-011 is disabled by default. An explicit exception applies to an exact first
source-file/import pair. A path can still be reported through another matching
import or an alternative first hop.
