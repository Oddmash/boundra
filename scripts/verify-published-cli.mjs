import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const [prefix, expectedVersion] = process.argv.slice(2);
if (!prefix || !expectedVersion) {
  throw new Error("Usage: node scripts/verify-published-cli.mjs <npm-prefix> <version>");
}

const packageRoot = resolve(prefix, "node_modules", "boundra");
const manifest = JSON.parse(readFileSync(join(packageRoot, "package.json"), "utf8"));
assert.equal(manifest.version, expectedVersion);

const root = mkdtempSync(join(tmpdir(), "boundra-published-cli-"));
const env = { ...process.env, BOUNDRA_CACHE_DIR: join(root, "native-cache") };
delete env.BOUNDRA_CLI_PATH;

function run(args, expectedExit = 0) {
  const result = spawnSync(process.execPath, [join(packageRoot, "bin", "boundra.mjs"), ...args], {
    encoding: "utf8",
    env,
    timeout: 90_000,
    windowsHide: true,
  });
  if (result.error) throw result.error;
  assert.equal(result.status, expectedExit, `${args.join(" ")}\n${result.stdout}${result.stderr}`);
  return result.stdout;
}

function check(minDomains, expectedExit) {
  return JSON.parse(run([
    "check-boundaries", "--root", root, "--format", "json", "--min-domains", String(minDomains),
  ], expectedExit));
}

try {
  assert.equal(run(["--version"]).trim(), `boundra ${expectedVersion}`);
  run(["init", "--root", root, "--name", "published-cli"]);
  run(["create-domain", "order", "--root", root]);

  const clean = check(1, 0);
  assert.equal(clean.status, "passed");
  assert.equal(clean.meta.analyzed_domain_count, 1);

  const insufficient = check(2, 2);
  assert.equal(insufficient.status, "error");
  assert.equal(insufficient.errors[0].code, "COVERAGE-001");

  writeFileSync(join(root, "domains", "order", "client", "probe.ts"), 'import "../server/public";\n');
  // A real rule violation takes precedence over the unmet coverage threshold.
  const violation = check(2, 1);
  assert.equal(violation.status, "failed");
  assert.deepEqual(violation.violations.map(({ rule, file, line }) => [rule, file, line]), [
    ["BR-001", "domains/order/client/probe.ts", 1],
  ]);

  console.log(`Boundra ${expectedVersion} on ${process.platform}/${process.arch}: launcher and exits 0, 1, 2 verified.`);
} finally {
  rmSync(root, { recursive: true, force: true });
}
