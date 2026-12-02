# ADR 0022: Opt-in domain source layout

## Status

Accepted

## Decision

BR-012 reports scanned files within a discovered domain when their layer is
unknown. It uses the existing deepest-domain and layer resolver, including the
compact single-layer convention for root-level files. It applies to files with
or without imports. Unscanned and out-of-domain files are outside this rule.

The diagnostic points to line 1 and uses `<file-layout>` in the import field
to identify structural evidence. An exact exception uses that same value as
its `importPath`. Existing layout and rule requirements stay opt-in.
