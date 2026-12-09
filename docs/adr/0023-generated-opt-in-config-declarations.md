# ADR 0023: Generated optional-rule declarations

Status: Accepted

The optional-rule severity values and scoped-exception fields are declared in both Rust and TypeScript. Recent changes in #225 and #238 edited both declarations and the drift checker. A shared source now generates the two language declarations so future changes to these values start with one edit.

The Rust validator uses `crates/core/src/opt-in-config.generated.rs` and the TypeScript package uses `packages/config/src/opt-in-config.generated.ts`. These files were produced with contract compiler `v0.2.0-dev`. Commit both outputs together. A clean Boundra checkout uses the committed files and needs only its existing Rust and Node toolchains.

For regeneration, use the versioned `opt-in-rules.gyeol` contract with SHA-256
`ec9947df78f67771b0111e106b2f4d53f4da44bb0fe26d6c5968f9aa8230e12a` at this checkpoint.
Generate `RuleSeverity` and `RuleException` in that order for each target. The Rust names are
`RuleSeverity` and `RawRuleException`, and the TypeScript names are `BoundraRuleSeverity`
and `BoundraRuleException`. Regenerate into a temporary directory and compare both outputs
with the committed files. Changes to either shared declaration should request both outputs
from the contract maintainer.

The native validator continues to enforce the config rules and defaults. The TypeScript package retains the `BoundraRuleException` export. The drift check compares the same 31 fields at the time of adoption, including the generated declarations.

## Verification and rollback

Run `pnpm install --frozen-lockfile` and `pnpm verify-example` from the repository root. The suite runs the cross-language drift check, the shared config fixture, the opt-in rule tests and the order-billing example.

To switch back, revert the commit that introduced both generated files and their imports in one change. Run `pnpm verify-example` against the reverted tree before integrating the rollback.
