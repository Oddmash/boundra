const assert = require("node:assert/strict");
const { performance } = require("node:perf_hooks");
const { setTimeout: delay } = require("node:timers/promises");
const vscode = require("vscode");
const { LanguageClient } = require(process.env.BOUNDRA_LSP_CLIENT_MODULE);

async function waitFor(condition, description) {
  const deadline = performance.now() + 12000;
  while (!condition()) {
    assert.ok(performance.now() < deadline, description);
    await delay(20);
  }
}

exports.run = async function () {
  const [root] = vscode.workspace.workspaceFolders;
  const client = new LanguageClient("boundra-lsp-probe", "Boundra LSP smoke test", {
    command: process.env.BOUNDRA_NODE_PATH,
    args: [
      process.env.BOUNDRA_LSP_SERVER, "--root", root.uri.fsPath,
      "--cli", process.env.BOUNDRA_CLI_PATH,
    ],
  }, {
    documentSelector: [{ scheme: "file", language: "typescript" }],
    workspaceFolder: root,
  });
  await client.start();
  try {
    const file = vscode.Uri.joinPath(root.uri, "domains/order/client/a.ts");
    const getDiagnostic = () => vscode.languages.getDiagnostics(file)
      .find(item => item.code === "BR-001" && item.source === "Boundra");
    const openedAt = performance.now();
    const document = await vscode.workspace.openTextDocument(file);
    await waitFor(getDiagnostic, "opening the document did not publish BR-001");
    assert.equal(getDiagnostic().range.start.line, 0);
    console.log(`VS Code ${vscode.version} initial diagnostic: ${Math.round(performance.now() - openedAt)} ms`);

    const edit = new vscode.WorkspaceEdit();
    edit.replace(file, document.lineAt(0).range, "export {};");
    assert.equal(await vscode.workspace.applyEdit(edit), true);
    assert.equal(document.isDirty, true);
    await delay(400);
    assert.ok(getDiagnostic(), "unsaved edits must preserve disk-backed diagnostics");

    const savedAt = performance.now();
    assert.equal(await document.save(), true);
    await waitFor(() => !getDiagnostic(), "saving the correction did not clear BR-001");
    console.log(`VS Code save-to-clear: ${Math.round(performance.now() - savedAt)} ms`);
  } finally {
    await client.stop();
  }
};
