import { execFile, spawnSync } from "node:child_process";
import { resolve } from "node:path";

import type { BoundraOverlayPayload } from "./dev-overlay.js";

const virtualId = "virtual:boundra-overlay";
const resolvedVirtualId = `\0${virtualId}`;

export type BoundraViteOptions = {
  root?: string;
  cliPath?: string;
};

type ViteServer = {
  ws: { send(payload: { type: "custom"; event: string; data: BoundraOverlayPayload }): void };
  watcher?: {
    on(event: "all", listener: (event: string, path: string) => void): unknown;
    off(event: "all", listener: (event: string, path: string) => void): unknown;
  };
};

export function boundra(options: BoundraViteOptions = {}) {
  const root = resolve(options.root ?? process.cwd());
  let server: ViteServer | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let revision = 0;
  let running = false;
  let pending = false;
  let disposed = false;

  const publish = async () => {
    if (disposed || running || !pending) return;
    pending = false;
    running = true;
    const current = revision;
    try {
      const payload = await runBoundaryCheckAsync(root, options.cliPath);
      if (!disposed && current === revision) {
        server?.ws.send({ type: "custom", event: "boundra:diagnostics", data: payload });
      }
    } finally {
      running = false;
      if (!timer && pending && !disposed) void publish();
    }
  };

  const schedule = (delay = 50) => {
    if (disposed) return;
    revision += 1;
    pending = true;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = undefined;
      void publish();
    }, delay);
  };

  const relevant = (file: string) => /\.(?:[cm]?[jt]sx?|svelte|json|jsonc)$/.test(file);
  const onFile = (event: string, file: string) => {
    if (["add", "change", "unlink"].includes(event) && relevant(file)) schedule();
  };

  return {
    name: "boundra",
    apply: "serve" as const,
    resolveId(id: string) {
      return id === virtualId ? resolvedVirtualId : undefined;
    },
    load(id: string) {
      if (id !== resolvedVirtualId) return undefined;
      return `import { installBoundraDevOverlay } from "boundra/dev-overlay";
const overlay = installBoundraDevOverlay();
if (import.meta.hot) {
  import.meta.hot.on("boundra:diagnostics", (payload) => overlay.report(payload));
  import.meta.hot.dispose(() => overlay.dispose());
}`;
    },
    transformIndexHtml() {
      return [{ tag: "script", attrs: { type: "module", src: `/@id/${virtualId}` }, injectTo: "head" }];
    },
    configureServer(value: ViteServer) {
      server?.watcher?.off("all", onFile);
      disposed = false;
      server = value;
      value.watcher?.on("all", onFile);
      schedule(0);
    },
    handleHotUpdate(context: { file: string }) {
      if (relevant(context.file)) schedule();
    },
    closeBundle() {
      disposed = true;
      revision += 1;
      pending = false;
      if (timer) clearTimeout(timer);
      timer = undefined;
      server?.watcher?.off("all", onFile);
      server = undefined;
    },
  };
}

type BoundaryDiagnostic = BoundraOverlayPayload["diagnostics"][number];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isBoundaryDiagnostic(value: unknown): value is BoundaryDiagnostic {
  return isRecord(value)
    && typeof value.rule === "string"
    && typeof value.file === "string"
    && typeof value.line === "number"
    && typeof value.import === "string"
    && typeof value.message === "string"
    && typeof value.suggestion === "string";
}

function toCliDiagnostic(value: unknown, root: string): BoundaryDiagnostic | undefined {
  if (!isRecord(value)
    || typeof value.code !== "string"
    || typeof value.message !== "string"
    || typeof value.suggestion !== "string") return undefined;

  const context = isRecord(value.context) ? value.context : {};
  const file = typeof context.file === "string" ? context.file
    : typeof context.root === "string" ? context.root : root;
  return {
    rule: value.code,
    file,
    line: 0,
    import: "",
    message: value.message,
    suggestion: value.suggestion,
    kind: "check-error",
  };
}

export function runBoundaryCheck(root: string, cliPath = "boundra"): BoundraOverlayPayload {
  const result = spawnSync(cliPath, ["check-boundaries", "--root", root, "--format", "json"], {
    encoding: "utf8",
  });
  return parseBoundaryCheck(root, cliPath, result);
}

function runBoundaryCheckAsync(root: string, cliPath = "boundra"): Promise<BoundraOverlayPayload> {
  return new Promise((resolve) => {
    execFile(cliPath, ["check-boundaries", "--root", root, "--format", "json"], { encoding: "utf8" }, (error, stdout, stderr) => {
      resolve(parseBoundaryCheck(root, cliPath, {
        stdout,
        stderr,
        status: error ? (typeof error.code === "number" ? error.code : null) : 0,
        error: error ?? undefined,
        signal: error?.signal,
      }));
    });
  });
}

type CheckResult = {
  stdout: string;
  stderr: string;
  status: number | null;
  error?: { code?: string | number | null; message: string };
  signal?: string | null;
};

function parseBoundaryCheck(root: string, cliPath: string, result: CheckResult): BoundraOverlayPayload {
  try {
    const output: unknown = JSON.parse(result.stdout);
    if (isRecord(output) && output.status === "error" && Array.isArray(output.errors)) {
      const diagnostics = output.errors.map((error) => toCliDiagnostic(error, root));
      if (diagnostics.length > 0 && diagnostics.every((item): item is BoundaryDiagnostic => item !== undefined)) {
        return { source: "boundary", diagnostics };
      }
    }
    if (isRecord(output)
      && Array.isArray(output.violations)
      && output.violations.every(isBoundaryDiagnostic)
      && (result.status === 0 || (result.status === 1 && output.violations.length > 0))) {
      return { source: "boundary", diagnostics: output.violations };
    }
  } catch {}

  const failure = describeCheckFailure(cliPath, result);
  return {
    source: "boundary",
    diagnostics: [{
      rule: "PROJECT-002",
      file: root,
      line: 0,
      import: "",
      kind: "check-error",
      ...failure,
    }],
  };
}

function describeCheckFailure(cliPath: string, result: CheckResult) {
  const code = result.error?.code;
  const detail = result.stderr?.trim() || (result.status === null ? result.error?.message : undefined);
  if (code === "ENOENT") {
    return {
      message: "Boundra CLI could not be found",
      suggestion: cliPath === "boundra"
        ? "Install Boundra in this workspace, verify it with npm exec boundra -- --version, then restart Vite through your package manager."
        : "Set cliPath in your Vite configuration to an existing Boundra executable, then restart Vite.",
      detail,
    };
  }
  if (code === "EACCES" || code === "EPERM" || code === "ENOEXEC") {
    return {
      message: "Boundra CLI could not be executed",
      suggestion: "Check that the CLI can be executed on this platform and that the development process has permission to run it.",
      detail,
    };
  }
  const suggestion = "Run boundra check-boundaries --format json from the workspace root to inspect the failure.";
  if (code === "ENOBUFS" || code === "ERR_CHILD_PROCESS_STDIO_MAXBUFFER") {
    return { message: "Boundra CLI output exceeded the development check limit", suggestion, detail };
  }
  if (result.signal) {
    return { message: `Boundra boundary check was interrupted (${result.signal})`, suggestion, detail };
  }
  if (typeof result.status === "number" && result.status > 1) {
    return { message: `Boundra boundary check failed (exit ${result.status})`, suggestion, detail };
  }
  if (result.status === null) {
    return { message: "Boundra CLI could not complete the boundary check", suggestion, detail };
  }
  return {
    message: "Boundra CLI returned an invalid diagnostic response",
    suggestion: "Verify that Vite is running the Boundra CLI version installed for this project, then retry the check.",
    detail,
  };
}
