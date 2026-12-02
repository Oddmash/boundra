const { dirname, relative, sep } = require("node:path");
const { inside, findRoot, findLauncher, runCheck, createScheduler, publishDiagnostics, dependencyPreview } = require("./diagnostics.cjs");

function activate(context, vscode = require("vscode")) {
  if (!vscode.workspace.isTrusted) return;
  const output = vscode.window.createOutputChannel("Boundra");
  const roots = new Map();
  const diagnosticWorkspaces = new WeakMap();
  const schedule = (uri, directory = false) => {
    if (!uri || uri.scheme !== "file" || !vscode.workspace.isTrusted) return;
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder) return;
    const limit = folder.uri.fsPath;
    const root = findRoot(directory ? uri.fsPath : dirname(uri.fsPath), limit);
    if (!root) {
      for (const [key, state] of roots) if (inside(key, uri.fsPath)) state.scheduler.schedule();
      return;
    }
    let state = roots.get(root);
    if (!state) {
      const collection = vscode.languages.createDiagnosticCollection("boundra");
      const scheduler = createScheduler(async signal => {
        if (!findRoot(root, root)) throw new Error("Boundra workspace config is missing.");
        const launcher = findLauncher(root, limit);
        if (!launcher) throw new Error("Install boundra in this workspace to enable diagnostics.");
        return { ...await runCheck(root, launcher, signal), launcher };
      }, result => {
        publishDiagnostics(collection, result.diagnostics, file => vscode.Uri.file(file), item => {
          const range = new vscode.Range(item.line - 1, 0, item.line - 1, 0);
          const diagnostic = new vscode.Diagnostic(range, `${item.message}\n${item.suggestion}`, vscode.DiagnosticSeverity.Error);
          diagnostic.source = "Boundra";
          diagnostic.code = item.rule;
          if (item.rule === "BR-006") diagnosticWorkspaces.set(diagnostic, { root, launcher: result.launcher });
          return diagnostic;
        });
        for (const error of result.errors) output.appendLine(`[${root}] ${error}`);
      });
      state = { scheduler, collection };
      roots.set(root, state);
    }
    state.scheduler.schedule();
  };
  const previewWorkspace = (uri, diagnostic) => {
    if (!uri || uri.scheme !== "file" || !vscode.workspace.isTrusted) return;
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder || !inside(folder.uri.fsPath, uri.fsPath)) return;
    const workspace = diagnosticWorkspaces.get(diagnostic);
    if (!workspace) return;
    const { root, launcher } = workspace;
    if (root !== findRoot(dirname(uri.fsPath), folder.uri.fsPath)
        || launcher !== findLauncher(root, folder.uri.fsPath)) return;
    const current = roots.get(root)?.collection.get(uri);
    if (current?.includes(diagnostic)) return workspace;
  };
  const provider = {
    provideCodeActions(document, _range, actionContext) {
      return actionContext.diagnostics.flatMap(diagnostic => {
        if (!previewWorkspace(document.uri, diagnostic)) return [];
        const preview = dependencyPreview(diagnostic);
        if (!preview) return [];
        const action = new vscode.CodeAction(`Preview declaration: ${preview.source} → ${preview.target}`, vscode.CodeActionKind.QuickFix);
        action.diagnostics = [diagnostic];
        action.command = { command: "boundra.previewDependency", title: action.title, arguments: [document.uri, diagnostic] };
        return [action];
      });
    },
  };
  context.subscriptions.push(vscode.languages.registerCodeActionsProvider({ scheme: "file" }, provider, {
    providedCodeActionKinds: [vscode.CodeActionKind.QuickFix],
  }));
  context.subscriptions.push(vscode.commands.registerCommand("boundra.previewDependency", async (uri, diagnostic) => {
    const workspace = previewWorkspace(uri, diagnostic);
    const preview = dependencyPreview(diagnostic);
    if (!workspace || !preview) return;
    const { root, launcher } = workspace;
    // Launcher discovery only walks ancestors and appends the fixed package path.
    const launcherPath = relative(root, launcher).split(sep).join("/");
    const command = `node "${launcherPath}" add-dependency ${preview.source}/${preview.target}`;
    const message = `Preview only: add '${preview.target}' to '${preview.source}' dependsOn in ${root}. Inspect the dependency and current diagnostic before running the command.`;
    output.appendLine(message);
    output.appendLine(`Run from the Boundra root: ${command}`);
    output.show(true);
    const choice = await vscode.window.showInformationMessage(message, "Copy command");
    if (choice === "Copy command" && previewWorkspace(uri, diagnostic) === workspace) {
      await vscode.env.clipboard.writeText(command);
    }
  }));
  const relevant = uri => !/[\\/](?:node_modules|\.git|\.next|\.turbo|dist|build|target|coverage)[\\/]/.test(uri.fsPath) && schedule(uri);
  const watcher = vscode.workspace.createFileSystemWatcher("**/*.{ts,tsx,js,jsx,mts,cts,mjs,cjs,svelte,json,jsonc}");
  context.subscriptions.push(output, watcher, watcher.onDidChange(relevant), watcher.onDidCreate(relevant), watcher.onDidDelete(relevant),
    vscode.workspace.onDidSaveTextDocument(document => relevant(document.uri)),
    vscode.workspace.onDidCreateFiles(event => event.files.forEach(relevant)),
    vscode.workspace.onDidDeleteFiles(event => event.files.forEach(relevant)),
    vscode.workspace.onDidRenameFiles(event => event.files.forEach(file => { relevant(file.oldUri); relevant(file.newUri); })),
    vscode.window.onDidChangeActiveTextEditor(editor => schedule(editor?.document.uri)),
    vscode.workspace.onDidChangeWorkspaceFolders(event => {
      for (const folder of event.removed) for (const [root, state] of roots) if (inside(folder.uri.fsPath, root)) {
        state.scheduler.dispose(); state.collection.dispose(); roots.delete(root);
      }
      for (const folder of event.added) schedule(folder.uri, true);
    }),
    vscode.commands.registerCommand("boundra.checkWorkspace", () => {
      if (vscode.window.activeTextEditor) schedule(vscode.window.activeTextEditor.document.uri);
      else for (const folder of vscode.workspace.workspaceFolders ?? []) schedule(folder.uri, true);
      output.show(true);
    }),
    { dispose() { for (const state of roots.values()) { state.scheduler.dispose(); state.collection.dispose(); } roots.clear(); } });
  for (const folder of vscode.workspace.workspaceFolders ?? []) schedule(folder.uri, true);
  schedule(vscode.window.activeTextEditor?.document.uri);
}

module.exports = { activate };
