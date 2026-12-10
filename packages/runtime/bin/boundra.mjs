#!/usr/bin/env node

import { createHash } from "node:crypto";
import { constants } from "node:fs";
import { access, chmod, mkdir, mkdtemp, readFile, rename, rm, stat, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const packageRoot = dirname(dirname(fileURLToPath(import.meta.url)));
const packageJson = JSON.parse(await readFile(join(packageRoot, "package.json"), "utf8"));
const version = packageJson.version;

function fail(message) {
  console.error(`[BOUNDRA_CLI] ${message}`);
  process.exit(1);
}

function platformTarget() {
  const key = `${process.platform}-${process.arch}`;
  const targets = {
    "darwin-arm64": ["aarch64-apple-darwin", "tar.gz"],
    "darwin-x64": ["x86_64-apple-darwin", "tar.gz"],
    "linux-x64": ["x86_64-unknown-linux-gnu", "tar.gz"],
    "win32-x64": ["x86_64-pc-windows-msvc", "zip"],
  };
  return targets[key];
}

async function download(url) {
  const response = await fetch(url, { redirect: "follow" });
  if (!response.ok) {
    throw new Error(`download failed (${response.status}) for ${url}`);
  }
  return Buffer.from(await response.arrayBuffer());
}

async function hasCachedBinary(path) {
  try {
    if (!(await stat(path)).isFile()) return false;
    await access(path, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

async function resolveNativeCli() {
  if (process.env.BOUNDRA_CLI_PATH) {
    return process.env.BOUNDRA_CLI_PATH;
  }

  const platform = platformTarget();
  if (!platform) {
    throw new Error(`unsupported platform: ${process.platform}-${process.arch}`);
  }
  const [target, extension] = platform;
  const name = `boundra-${version}-${target}`;
  const executable = process.platform === "win32" ? "boundra.exe" : "boundra";
  const cacheRoot = process.env.BOUNDRA_CACHE_DIR
    ?? (process.platform === "win32" && process.env.LOCALAPPDATA
      ? join(process.env.LOCALAPPDATA, "boundra")
      : join(process.env.XDG_CACHE_HOME ?? join(homedir(), ".cache"), "boundra"));
  const releaseDir = join(cacheRoot, version);
  const binaryPath = join(releaseDir, name, executable);

  if (await hasCachedBinary(binaryPath)) return binaryPath;

  const baseUrl = `https://github.com/Oddmash/boundra/releases/download/v${version}`;
  const archiveName = `${name}.${extension}`;
  const [archive, checksums] = await Promise.all([
    download(`${baseUrl}/${archiveName}`),
    download(`${baseUrl}/checksums-sha256.txt`),
  ]);
  const expected = checksums
    .toString("utf8")
    .split(/\r?\n/)
    .map((line) => line.trim().split(/\s+/))
    .find((parts) => parts.at(-1) === archiveName)?.[0];
  if (!expected) {
    throw new Error(`checksum entry missing for ${archiveName}`);
  }
  const actual = createHash("sha256").update(archive).digest("hex");
  if (actual !== expected) {
    throw new Error(`checksum mismatch for ${archiveName}`);
  }

  if (await hasCachedBinary(binaryPath)) return binaryPath;
  await mkdir(releaseDir, { recursive: true });
  const staging = await mkdtemp(join(releaseDir, ".install-"));
  try {
    const archivePath = join(staging, archiveName);
    await writeFile(archivePath, archive);
    const extraction = process.platform === "win32"
      ? spawnSync("powershell", [
          "-NoProfile", "-NonInteractive", "-Command",
          [
            "$ErrorActionPreference = 'Stop'",
            "Add-Type -AssemblyName System.IO.Compression.FileSystem",
            "[System.IO.Compression.ZipFile]::ExtractToDirectory($env:BOUNDRA_ARCHIVE_PATH, $env:BOUNDRA_ARCHIVE_DESTINATION)",
          ].join("; "),
        ], {
          stdio: "inherit",
          env: { ...process.env, BOUNDRA_ARCHIVE_PATH: archivePath, BOUNDRA_ARCHIVE_DESTINATION: staging },
        })
      : spawnSync("tar", ["-xzf", archivePath, "-C", staging], { stdio: "inherit" });
    if (extraction.error || extraction.status !== 0) {
      throw new Error(`failed to extract ${archiveName}`);
    }
    const nestedBinary = join(staging, name, executable);
    // Older Windows releases store their executable at the ZIP root.
    const stagedBinary = process.platform === "win32" && !(await hasCachedBinary(nestedBinary))
      ? join(staging, executable)
      : nestedBinary;
    if (process.platform !== "win32") await chmod(stagedBinary, 0o755);
    if (!(await hasCachedBinary(stagedBinary))) {
      throw new Error(`missing ${executable} in ${archiveName}`);
    }

    await mkdir(dirname(binaryPath), { recursive: true });
    // Publish only the complete executable. On Windows, a concurrent winner
    // can already be running and prevent replacing the same final path.
    if (!(await hasCachedBinary(binaryPath))) {
      try {
        await rename(stagedBinary, binaryPath);
      } catch (error) {
        if (!(await hasCachedBinary(binaryPath))) throw error;
      }
    }
  } finally {
    await rm(staging, { recursive: true, force: true });
  }
  return binaryPath;
}

try {
  const binary = await resolveNativeCli();
  const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
  if (result.error) throw result.error;
  process.exit(result.status ?? 1);
} catch (error) {
  fail(error instanceof Error ? error.message : String(error));
}
