const test = require("node:test");
const assert = require("node:assert/strict");
const { execSync } = require("node:child_process");
const { resolve, join, dirname } = require("node:path");
const { setTimeout: delay } = require("node:timers/promises");
const { mkdir, mkdtemp, writeFile, rm } = require("node:fs/promises");
const { tmpdir } = require("node:os");
const { findRoot, findLauncher, decodeReport, runCheck, createScheduler, publishDiagnostics, dependencyPreview } = require("./diagnostics.cjs");
const { activate } = require("./extension.cjs");

test("discovers nested workspace and launcher without crossing folder", () => {
  const limit = resolve("workspace");
  const root = join(limit, "packages", "example");
  const file = join(root, "src");
  const config = join(root, "boundra.config.json");
  const launcher = join(limit, "node_modules", "boundra", "bin", "boundra.mjs");
  const exists = path => [config, launcher].includes(path);
  assert.equal(findRoot(file, limit, exists), root);
  assert.equal(findRoot(root, root, exists), root);
  assert.equal(findRoot(root, root, () => false), undefined);
  assert.equal(findLauncher(root, limit, exists), launcher);
  assert.equal(findRoot(dirname(limit), limit, exists), undefined);
  assert.equal(findLauncher(root, root, exists), undefined);
});

test("maps line diagnostics and rejects malformed or out-of-workspace locations", () => {
  const root = resolve("workspace");
  const violation = { file: "src/main.ts", line: 8, rule: "BR-005", message: "invalid import", suggestion: "use public API" };
  const report = JSON.stringify({ status: "failed", violations: [violation] });
  assert.deepEqual(decodeReport(root, report, 1).diagnostics, [{ ...violation, file: join(root, "src", "main.ts") }]);
  assert.deepEqual(decodeReport(root, JSON.stringify({status: "passed", violations: []}), 0).diagnostics, []);
  assert.throws(() => decodeReport(root, JSON.stringify({ status: "failed", violations: [{...violation, file: "../outside.ts"}] }), 1));
  assert.throws(() => decodeReport(root, report, 0));
  assert.throws(() => decodeReport(root, JSON.stringify({status: "failed", violations: []}), 1));
  assert.deepEqual(decodeReport(root, JSON.stringify({status: "error", errors: [{code: "PROJECT-001", message: "bad config", suggestion: "fix config"}]}), 2).errors, ["PROJECT-001: bad config\nfix config"]);
});

test("executes an asynchronous local launcher and retains violation exit status", async () => {
  const root = await mkdtemp(join(tmpdir(), "boundra-editor-"));
  try {
    const launcher = join(root, "launcher.mjs");
    await writeFile(launcher, `process.stdout.write(JSON.stringify({status: "failed", violations: [{file:"test.ts",line:2,rule:"BR-005",message:"invalid",suggestion:"fix"}]})); process.exitCode = 1;`);
    const result = await runCheck(root, launcher, new AbortController().signal);
    assert.equal(result.diagnostics[0].file, join(root, "test.ts"));
    assert.equal(result.diagnostics[0].line, 2);
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("coalesces, cancels and discards outdated scans", async () => {
  const requests = [];
  const published = [];
  const scheduler = createScheduler(signal => new Promise(resolve => requests.push({signal, resolve})), result => published.push(result), 5);
  scheduler.schedule(); scheduler.schedule();
  await delay(30);
  assert.equal(requests.length, 1);
  scheduler.schedule();
  assert.equal(requests[0].signal.aborted, true);
  await delay(30);
  assert.equal(requests.length, 2);
  requests[0].resolve("old"); requests[1].resolve("new");
  await delay(10);
  assert.deepEqual(published, ["new"]);
  scheduler.schedule();
  scheduler.dispose();
  await delay(30);
  assert.equal(requests.length, 2);
});

test("replaces all published diagnostics including deleted files", () => {
  const collection = new Map();
  const publish = files => publishDiagnostics(collection, files.map(file => ({file})), file => file, item => item.file);
  publish(["deleted.ts", "kept.ts"]);
  assert.deepEqual([...collection.keys()], ["deleted.ts", "kept.ts"]);
  publish(["kept.ts"]);
  assert.deepEqual([...collection.keys()], ["kept.ts"]);
  publish([]);
  assert.equal(collection.size, 0);
});

test("does not activate in untrusted workspaces and disposes removed workspace roots", async () => {
  const untrusted = { workspace: { isTrusted: false } };
  assert.doesNotThrow(() => activate({ subscriptions: [] }, untrusted));
  const root = await mkdtemp(join(tmpdir(), "boundra-editor-lifecycle-"));
  try {
    await writeFile(join(root, "boundra.config.json"), "{}");
    const disposable = () => ({ dispose() {} });
    let folderChanged;
    let collections = 0;
    let disposed = 0;
    const folder = { uri: { scheme: "file", fsPath: root } };
    const virtual = { uri: { scheme: "virtual", fsPath: root } };
    const event = () => disposable();
    const context = { subscriptions: [] };
    const vscode = {
      workspace: {
        isTrusted: true, workspaceFolders: [virtual, folder], getWorkspaceFolder: () => folder,
        createFileSystemWatcher: () => ({ ...disposable(), onDidChange: event, onDidCreate: event, onDidDelete: event }),
        onDidSaveTextDocument: event, onDidCreateFiles: event, onDidDeleteFiles: event, onDidRenameFiles: event,
        onDidChangeWorkspaceFolders: listener => { folderChanged = listener; return disposable(); },
      },
      window: { createOutputChannel: disposable, onDidChangeActiveTextEditor: event },
      commands: { registerCommand: event },
      CodeActionKind: { QuickFix: "quickfix" },
      languages: { registerCodeActionsProvider: event, createDiagnosticCollection() { collections += 1; return { dispose() { disposed += 1; } }; } },
    };
    activate(context, vscode);
    assert.equal(collections, 1, "virtual folder must not create diagnostics or schedule the CLI");
    folderChanged({ removed: [folder], added: [] });
    assert.equal(disposed, 1);
    folderChanged({ removed: [], added: [folder] });
    assert.equal(collections, 2);
    folderChanged({ removed: [folder], added: [] });
    assert.equal(disposed, 2);
    for (const entry of context.subscriptions) entry.dispose();
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("dependency action previews only validated Boundra BR-006 declarations", () => {
  const valid = {source: "Boundra", code: "BR-006", message: "domain 'billing' imports undeclared dependency 'order'\nrun boundra add-dependency"};
  assert.deepEqual(dependencyPreview(valid), {source: "billing", target: "order"});
  for (const diagnostic of [
    {...valid, source: "Other"},
    {...valid, code: "BR-004"},
    {...valid, message: "domain 'billing; invalid' imports undeclared dependency 'order'"},
    {...valid, message: "domain 'billing' imports undeclared dependency 'billing'"},
  ]) assert.equal(dependencyPreview(diagnostic), undefined);
});

test("preview code action stays tied to the diagnostic workspace", { timeout: 10000 }, async () => {
  const root = await mkdtemp(join(tmpdir(), "boundra-preview-"));
  const context = { subscriptions: [] };
  try {
    const nested = join(root, "nested");
    const config = join(nested, "boundra.config.json");
    const launcher = join(root, "node_modules", "boundra", "bin", "boundra.mjs");
    await mkdir(nested);
    await mkdir(dirname(launcher), { recursive: true });
    await writeFile(join(root, "boundra.config.json"), "{}");
    await writeFile(config, "{}");
    const violation = {
      file: "main.ts", line: 1, rule: "BR-006",
      message: "domain 'billing' imports undeclared dependency 'order'",
      suggestion: "declare the dependency",
    };
    await writeFile(launcher, `if (process.argv[2] === "check-boundaries") {
  console.log(${JSON.stringify(JSON.stringify({ status: "failed", violations: [violation] }))});
  process.exitCode = 1;
} else {
  console.log(JSON.stringify(process.argv.slice(2)));
}
`);
    const disposable = () => ({dispose(){}});
    const event = () => disposable();
    const folder = {uri:{scheme:"file",fsPath:root}};
    const uri = {scheme:"file",fsPath:join(nested,"main.ts")};
    const commands = new Map();
    const copied = [];
    const lines = [];
    let provider;
    let prompts = 0;
    const collection = new Map();
    let publish;
    const published = new Promise(resolve => { publish = resolve; });
    const vscode = {
      workspace: {isTrusted:true,workspaceFolders:[], getWorkspaceFolder:()=>folder,
        createFileSystemWatcher:()=>({...disposable(),onDidChange:event,onDidCreate:event,onDidDelete:event}),
        onDidSaveTextDocument:event,onDidCreateFiles:event,onDidDeleteFiles:event,onDidRenameFiles:event,onDidChangeWorkspaceFolders:event},
      window: {createOutputChannel:()=>({...disposable(),appendLine:line=>lines.push(line),show(){}}),
        activeTextEditor:{document:{uri}},onDidChangeActiveTextEditor:event,
        showInformationMessage:async()=>{prompts += 1; return "Copy command";}},
      commands:{registerCommand(name,handler){commands.set(name,handler);return disposable()}},
      languages:{
        registerCodeActionsProvider(_selector, value){provider=value;return disposable()},
        createDiagnosticCollection:()=>({
          ...disposable(),
          clear:()=>collection.clear(),
          get:file=>collection.get(file.fsPath),
          set(file, diagnostics){collection.set(file.fsPath, diagnostics); publish(diagnostics[0]);},
        }),
      },
      Uri:{file: fsPath=>({scheme:"file",fsPath})},
      Range:class {},
      Diagnostic:class {constructor(range,message){this.range=range;this.message=message}},
      DiagnosticSeverity:{Error:0},
      CodeActionKind:{QuickFix:"quickfix"}, CodeAction:class {constructor(title,kind){this.title=title;this.kind=kind}},
      env:{clipboard:{writeText:async value=>copied.push(value)}},
    };
    activate(context,vscode);
    const diagnostic = await published;
    const actions=provider.provideCodeActions({uri},null,{diagnostics:[diagnostic]});
    assert.equal(actions.length,1);
    assert.equal(actions[0].command.command,"boundra.previewDependency");
    await commands.get("boundra.previewDependency")(...actions[0].command.arguments);
    assert.deepEqual(copied, ['node "../node_modules/boundra/bin/boundra.mjs" add-dependency billing/order']);
    assert.deepEqual(JSON.parse(execSync(copied[0], {
      cwd: nested, encoding: "utf8", env: { PATH: dirname(process.execPath), SystemRoot: process.env.SystemRoot },
    })), ["add-dependency", "billing/order"]);
    assert.match(lines[0],/Preview only/);
    assert.equal(provider.provideCodeActions({uri:{scheme:"file",fsPath:join(dirname(root),"outside.ts")}},null,{diagnostics:[diagnostic]}).length,0);
    const invoke = () => commands.get("boundra.previewDependency")(...actions[0].command.arguments);
    vscode.workspace.isTrusted = false;
    await invoke();
    vscode.workspace.isTrusted = true;

    const replacement = join(nested, "node_modules", "boundra", "bin", "boundra.mjs");
    await mkdir(dirname(replacement), { recursive: true });
    await writeFile(replacement, "");
    assert.deepEqual(provider.provideCodeActions({uri}, null, {diagnostics:[diagnostic]}), []);
    await invoke();
    await rm(replacement);

    await rm(config);
    await invoke();
    assert.equal(prompts, 1, "a stale action must not offer to preview in the parent");
    assert.equal(lines.length, 2);
    assert.equal(copied.length, 1);
    assert.deepEqual(provider.provideCodeActions({uri},null,{diagnostics:[diagnostic]}), []);
  } finally {
    for (const item of context.subscriptions) item.dispose();
    await rm(root, { recursive: true, force: true });
  }
});
