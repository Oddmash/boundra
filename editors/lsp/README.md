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

The protocol test exercises fragmented framing, initialization, changed saved files, close, root rejection and graceful shutdown against the real native CLI. Run it with `BOUNDRA_CLI_PATH=/absolute/path/to/boundra node --test editors/lsp/server-test.cjs` and record the reported initial and refresh latency. The small local native fixture measured approximately 165 ms for initial and save-to-clear diagnostics; this is not a large-project benchmark. The dedicated CI workflow also exercises Neovim's actual built-in LSP client; the local environment does not have Neovim installed.

The VS Code smoke test starts a separate language client in a development host. It checks that opening a file publishes BR-001, an unsaved edit leaves that diagnostic in place, and saving the correction clears it. Both editor smoke tests run in the preview CI. To run the VS Code test locally, build the CLI and install the same locked dependencies as CI:

```sh
cargo build --locked -p boundra-cli
npm ci --prefix editors/lsp/vscode-tools --ignore-scripts --no-audit --no-fund
NODE_PATH="$PWD/editors/lsp/vscode-tools/node_modules" node editors/lsp/run-vscode-test.cjs
```

Set `BOUNDRA_VSCODE_PATH` to an existing VS Code executable to test that host in an isolated profile. On Linux, use `xvfb-run -a` if there is no display.

Before offering this as a supported integration, verify cancellation during a large scan on representative clients and validate Cursor independently. Compare p50/p95 save-to-diagnostic latency and native process counts on small and large projects against the current VS Code extension before deciding whether to migrate.
