import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";

const exec = promisify(execFile);

export async function verifyLauncherCache({ binary, cleanRoom, launcher, version }) {
  const targets = {
    "darwin-arm64": "aarch64-apple-darwin",
    "darwin-x64": "x86_64-apple-darwin",
    "linux-x64": "x86_64-unknown-linux-gnu",
    "win32-x64": "x86_64-pc-windows-msvc",
  };
  const target = targets[`${process.platform}-${process.arch}`];
  if (!target) return;
  const directory = `boundra-${version}-${target}`;
  const fixture = join(cleanRoom, "launcher fixtures");
  const release = join(fixture, directory);
  await mkdir(release, { recursive: true });
  await copyFile(binary, join(release, basename(binary)));

  const archive = join(fixture, `${directory}.${process.platform === "win32" ? "zip" : "tar.gz"}`);
  await exec("tar", ["-acf", archive, "-C", fixture, directory]);
  const digest = createHash("sha256").update(await readFile(archive)).digest("hex");
  const fakeDownload = join(fixture, "mock-download.mjs");
  const callers = 6;
  await writeFile(fakeDownload, `
    import fs from "node:fs/promises";
    import { syncBuiltinESMExports } from "node:module";
    import { basename, join } from "node:path";
    import { setTimeout as delay } from "node:timers/promises";
    const archive = process.env.BOUNDRA_TEST_ARCHIVE;
    globalThis.fetch = async input => {
      if (process.env.BOUNDRA_TEST_OFFLINE) throw new Error("cache unexpectedly downloaded an asset");
      const asset = new URL(input).pathname.split("/").at(-1);
      if (asset === basename(archive)) return new Response(await fs.readFile(archive));
      if (asset === "checksums-sha256.txt") {
        return new Response(process.env.BOUNDRA_TEST_DIGEST + "  " + basename(archive) + "\\n");
      }
      throw new Error("unexpected download: " + asset);
    };

    const rendezvous = process.env.BOUNDRA_TEST_RENDEZVOUS;
    if (rendezvous) {
      async function waitFor(predicate) {
        const deadline = Date.now() + 20_000;
        while (!(await predicate(await fs.readdir(rendezvous)))) {
          if (Date.now() > deadline) throw new Error("timed out waiting for concurrent cache publishers");
          await delay(20);
        }
      }
      const publish = fs.rename;
      fs.rename = async (...paths) => {
        await fs.writeFile(join(rendezvous, "ready-" + process.pid), "");
        await waitFor(names => names.filter(name => name.startsWith("ready-")).length === ${callers});
        if (process.env.BOUNDRA_TEST_LOSE_RENAME) {
          await waitFor(names => names.includes("published"));
          throw Object.assign(new Error("simulated sharing violation on rename"), { code: "EPERM" });
        }
        await publish(...paths);
        await fs.writeFile(join(rendezvous, "published"), "");
      };
      syncBuiltinESMExports();
    }
  `);
  const cache = join(fixture, "concurrent cache");
  function launch(extraEnv = {}) {
    return exec(process.execPath, ["--import", pathToFileURL(fakeDownload).href, launcher, "--version"], {
      timeout: 30_000,
      env: {
        ...process.env,
        BOUNDRA_CLI_PATH: "",
        BOUNDRA_CACHE_DIR: cache,
        BOUNDRA_TEST_ARCHIVE: archive,
        BOUNDRA_TEST_DIGEST: digest,
        ...extraEnv,
      },
    });
  }

  await assert.rejects(
    launch({ BOUNDRA_CACHE_DIR: join(fixture, "rejected"), BOUNDRA_TEST_DIGEST: "invalid" }),
    /checksum mismatch/,
  );
  const rendezvous = join(fixture, "publish barrier");
  await mkdir(rendezvous);
  const results = await Promise.allSettled(Array.from({ length: callers }, (_, index) => launch({
    BOUNDRA_TEST_RENDEZVOUS: rendezvous,
    BOUNDRA_TEST_LOSE_RENAME: index === 0 ? "1" : "",
  })));
  for (const result of results) {
    if (result.status === "rejected") throw result.reason;
    assert.equal(result.value.stdout.trim(), `boundra ${version}`);
  }
  assert.deepEqual(await readdir(join(cache, version)), [directory]);
  assert.deepEqual(await readdir(join(cache, version, directory)), [basename(binary)]);
  const { stdout } = await launch({ BOUNDRA_TEST_OFFLINE: "1" });
  assert.equal(stdout.trim(), `boundra ${version}`);
  console.log("launcher cache: 6 contending starts, losing rename recovery, offline cache hit and checksum rejection passed");
}

if (import.meta.main) {
  const root = resolve(import.meta.dirname, "..");
  const runtime = join(root, "packages/runtime");
  const { version } = JSON.parse(await readFile(join(runtime, "package.json"), "utf8"));
  const binary = join(root, "target/release", process.platform === "win32" ? "boundra.exe" : "boundra");
  const cleanRoom = await mkdtemp(join(tmpdir(), "boundra-launcher-"));
  try {
    await verifyLauncherCache({ binary, cleanRoom, version, launcher: join(runtime, "bin/boundra.mjs") });
  } finally {
    await rm(cleanRoom, { recursive: true, force: true });
  }
}
