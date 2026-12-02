# Boundra language-server evaluation

This experimental stdio adapter evaluates whether the existing native boundary diagnostics can be reused across language-server clients. It does not replace the VS Code Marketplace extension and is not published as a supported editor integration.

Run after building `boundra-cli`:

```sh
node editors/lsp/server.cjs --root /absolute/trusted/workspace --cli /absolute/path/to/boundra
```

The server uses one explicitly selected, trusted workspace and one explicitly selected native CLI. It rejects a mismatched initialization root, ignores documents outside the root, and does not accept executable paths or root changes from client requests. Never start it for a workspace you do not trust. It uses the same report decoding and coalescing/cancellation scheduler as the existing VS Code adapter.

## Lifecycle and document synchronization

- LSP 3.17 framed JSON-RPC over stdio, explicit single root, UTF-16 positions.
- Initialize and shutdown requests, exit notification, document open/save/close. Only disk-backed files are analyzed. Unsaved edits, virtual documents, completion, hover, code actions and multiple roots are out of scope.
- Open or save schedules a debounced full project scan. A newer event aborts the previous scan and suppresses stale results. Diagnostics are published per open document URI, including when two URIs refer to the same file. Closing a document clears its own diagnostics. Invalid reports log an error instead of creating a false success state.
- Diagnostics use zero-based lines and column zero because the CLI does not expose columns. Full project checks remain required in CI.

## Evaluation and migration gates

The protocol suite exercises framing, initialization and root rejection, saved files, close, and shutdown. Run it with `BOUNDRA_CLI_PATH=/absolute/path/to/boundra node --test editors/lsp/server-test.cjs` to include the real native CLI and log diagnostic latency. A controlled scan test also verifies that a save aborts a superseded scan, shutdown aborts the active scan, and late results cannot clear a current diagnostic or republish one for a closed URI.

The VS Code smoke test starts a separate language client in a development host. It checks that opening a file publishes BR-001, an unsaved edit leaves that diagnostic in place, and saving the correction clears it. Preview CI runs this check and exercises Neovim's built-in LSP client. On December 2, 2026, the same extension host test passed locally in VS Code 1.146.0 and Cursor 3.31.15. To run the test locally, build the CLI and install the same locked dependencies as CI:

```sh
cargo build --locked -p boundra-cli
npm ci --prefix editors/lsp/vscode-tools --ignore-scripts --no-audit --no-fund
NODE_PATH="$PWD/editors/lsp/vscode-tools/node_modules" node editors/lsp/run-vscode-test.cjs
```

Set `BOUNDRA_VSCODE_PATH` to an existing VS Code or Cursor executable to test that host in an isolated profile. On Linux, use `xvfb-run -a` if there is no display.

### Save latency and process count

Measured on macOS arm64 in the VS Code 1.146.0 extension host, with Boundra
v0.13.0 for both paths. Each run used a fresh editor profile and 16 serial
saves alternating between a clean file and BR-001. The larger fixture added
500 TypeScript files under the same domain. Timing started immediately before
the editor's save and ended when its diagnostics matched. The existing
extension used the npm launcher. The LSP preview spawned the same binary
directly. Both used a shell wrapper to count native scan invocations.

| VS Code diagnostics path | Extra TypeScript files | p50 | p95 | Native scans per 16 saves |
| --- | ---: | ---: | ---: | ---: |
| Current extension | 0 | 346.0 ms | 555.4 ms | 16 |
| Current extension | 500 | 355.7 ms | 748.9 ms | 16 |
| Stdio preview | 0 | 179.8 ms | 270.8 ms | 16 |
| Stdio preview | 500 | 184.5 ms | 216.4 ms | 16 |

In a separate overlapping-save probe with 20,000 extra TypeScript files,
both VS Code and Cursor terminated the already-running native scan before
the replacement scan started. The cancelled scan preserved the previous
diagnostic, and the replacement moved it to the expected new line. This
probe measured 25 ms and 107 ms from the superseding save to process exit,
respectively, on this machine.

Keep the current Marketplace extension as the supported integration. It handles
workspace discovery, file watchers and dependency preview actions that the LSP
preview does not provide. The sample above measures serial saves in one
workspace and includes the launcher cost. Before switching the default,
repeat overlapping-save measurements on real projects and establish parity
for the existing editor workflows.
