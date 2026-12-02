const { runTests } = require("@vscode/test-electron");
const { execFileSync } = require("node:child_process");
const { mkdir, mkdtemp, rm, writeFile } = require("node:fs/promises");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");

async function main() {
  const root = await mkdtemp(join(tmpdir(), "boundra-lsp-vscode-"));
  try {
    const workspace = join(root, "workspace");
    const extension = join(root, "probe");
    await Promise.all([mkdir(workspace), mkdir(extension)]);
    const cli = resolve(__dirname, "../../target/debug/boundra");
    execFileSync(cli, ["init", "--root", workspace, "--name", "lsp-vscode"]);
    execFileSync(cli, ["create-domain", "order", "--root", workspace]);
    await Promise.all([
      writeFile(join(workspace, "domains/order/client/a.ts"), "import '../server/public';\n"),
      writeFile(join(extension, "extension.cjs"), "exports.activate = () => {};\n"),
      writeFile(join(extension, "package.json"), JSON.stringify({
        name: "boundra-lsp-probe",
        publisher: "boundra-local-test",
        version: "0.0.1",
        private: true,
        engines: { vscode: "^1.82.0" },
        main: "./extension.cjs",
        activationEvents: ["onLanguage:typescript"],
        capabilities: { untrustedWorkspaces: { supported: true } },
      })),
    ]);
    await runTests({
      version: "1.95.3",
      vscodeExecutablePath: process.env.BOUNDRA_VSCODE_PATH,
      extensionDevelopmentPath: extension,
      extensionTestsPath: join(__dirname, "vscode-test.cjs"),
      extensionTestsEnv: {
        BOUNDRA_CLI_PATH: cli,
        BOUNDRA_NODE_PATH: process.execPath,
        BOUNDRA_LSP_SERVER: join(__dirname, "server.cjs"),
        BOUNDRA_LSP_CLIENT_MODULE: require.resolve("vscode-languageclient/node"),
      },
      launchArgs: [
        workspace, "--user-data-dir", join(root, "profile"),
        "--extensions-dir", join(root, "extensions"),
        "--disable-extensions", "--skip-welcome", "--skip-release-notes",
      ],
    });
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
