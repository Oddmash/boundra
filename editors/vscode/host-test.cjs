const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { mkdir, symlink, writeFile } = require("node:fs/promises");
const { dirname, join } = require("node:path");
const { setTimeout: delay } = require("node:timers/promises");
const vscode = require("vscode");

async function waitFor(predicate) {
  const deadline = Date.now() + 20000;
  while (!predicate() && Date.now() < deadline) await delay(100);
  assert.ok(predicate(), "timed out waiting for the editor diagnostics");
}

exports.run = async () => {
  assert.ok(vscode.workspace.isTrusted, "the isolated test workspace must be trusted by VS Code");
  const root = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
  assert.ok(root);
  const native = process.env.BOUNDRA_CLI_PATH;
  const runtime = process.env.BOUNDRA_RUNTIME_SOURCE;
  assert.ok(native && runtime);
  await vscode.workspace.getConfiguration("typescript").update("updateImportsOnFileMove.enabled", "never", vscode.ConfigurationTarget.Workspace);
  const cli = (...args) => execFileSync(native, [...args, "--root", root], {encoding: "utf8"});
  cli("init", "--name", "editor-host-fixture");
  cli("create-domain", "order");
  cli("create-domain", "billing");
  await mkdir(join(root, "node_modules"), {recursive: true});
  await symlink(runtime, join(root, "node_modules", "boundra"), process.platform === "win32" ? "junction" : "dir");
  const file = join(root, "domains", "order", "client", "test.ts");
  await mkdir(dirname(file), {recursive: true});
  await writeFile(file, "import '../server/public';\n");
  const uri = vscode.Uri.file(file);
  const extension = vscode.extensions.getExtension("oddmash.boundra-vscode");
  assert.ok(extension, "development extension was not loaded");
  await extension.activate();
  const document = await vscode.workspace.openTextDocument(uri);
  await vscode.window.showTextDocument(document);
  const save = async (text) => {
    const edit = new vscode.WorkspaceEdit();
    edit.replace(uri, new vscode.Range(document.positionAt(0), document.positionAt(document.getText().length)), text);
    assert.ok(await vscode.workspace.applyEdit(edit));
    assert.ok(await document.save());
  };
  await vscode.commands.executeCommand("boundra.checkWorkspace");
  const diagnostics = () => vscode.languages.getDiagnostics(uri).filter(item => item.source === "Boundra");
  await waitFor(() => diagnostics().some(item => item.code === "BR-001" && item.range.start.line === 0));
  await save("export {};\n");
  await waitFor(() => diagnostics().length === 0);
  await save("import '../server/public';\n");
  await waitFor(() => diagnostics().some(item => item.code === "BR-001"));
  const moved = vscode.Uri.file(join(root, "domains", "billing", "server", "test.ts"));
  const rename = new vscode.WorkspaceEdit();
  rename.renameFile(uri, moved);
  assert.ok(await vscode.workspace.applyEdit(rename));
  await waitFor(() => diagnostics().length === 0);
  const movedDiagnostics = () => vscode.languages.getDiagnostics(moved).filter(item => item.source === "Boundra");
  assert.equal(movedDiagnostics().length, 0);
  const movedDocument = await vscode.workspace.openTextDocument(moved);
  await vscode.window.showTextDocument(movedDocument);
  const movedEdit = new vscode.WorkspaceEdit();
  movedEdit.replace(moved, new vscode.Range(movedDocument.positionAt(0), movedDocument.positionAt(movedDocument.getText().length)), "import '../client/public';\n");
  assert.ok(await vscode.workspace.applyEdit(movedEdit));
  assert.ok(await movedDocument.save());
  await waitFor(() => movedDiagnostics().some(item => item.code === "BR-002"));
  const deletion = new vscode.WorkspaceEdit();
  deletion.deleteFile(moved);
  assert.ok(await vscode.workspace.applyEdit(deletion));
  await waitFor(() => movedDiagnostics().length === 0);
  const dependency = vscode.Uri.file(join(root, "domains", "billing", "shared", "dependency.ts"));
  await writeFile(dependency.fsPath, "import '../../order/shared/public';\n");
  const dependencyDocument = await vscode.workspace.openTextDocument(dependency);
  await vscode.window.showTextDocument(dependencyDocument);
  const undeclared = () => vscode.languages.getDiagnostics(dependency)
    .find(item => item.source === "Boundra" && item.code === "BR-006");
  await waitFor(undeclared);
  const actions = await vscode.commands.executeCommand(
    "vscode.executeCodeActionProvider",
    dependency,
    undeclared().range,
    vscode.CodeActionKind.QuickFix.value,
  );
  assert.ok(actions.some(action => action.title === "Preview declaration: billing → order"));
  console.log("Boundra VS Code host test: OK");
};
