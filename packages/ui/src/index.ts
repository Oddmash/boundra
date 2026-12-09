import { overlayTokens } from "./overlay-tokens.js";

export type BoundraRuntimeDiagnostic = {
  name: "BoundraRuntimeError";
  code: string;
  contract: string;
  phase: "input" | "handler" | "result" | "transport";
  message: string;
  suggestion: string;
  issues: ReadonlyArray<{
    code: string;
    path: ReadonlyArray<string | number>;
    message: string;
  }>;
};

export type BoundraBoundaryDiagnostic = {
  rule: string;
  file: string;
  line: number;
  import: string;
  message: string;
  suggestion: string;
  kind?: "check-error";
  detail?: string;
};

export type BoundraOverlayPayload = {
  source: "boundary";
  diagnostics: BoundraBoundaryDiagnostic[];
};

export type BoundraErrorViewOptions = {
  target?: HTMLElement;
  openInEditor?: (location: string) => void | Promise<void>;
};

export type BoundraErrorViewController = {
  reportRuntime(error: BoundraRuntimeDiagnostic): void;
  reportBoundary(payload: BoundraOverlayPayload): void;
  clear(source?: OverlaySource): void;
  dispose(): void;
};

type OverlaySource = "runtime" | "boundary";

type OverlayEntry = {
  code: string;
  title: string;
  message: string;
  suggestion: string;
  metadata: ReadonlyArray<readonly [label: string, value: string]>;
  editorLocation?: string;
  checkError?: boolean;
  detail?: string;
};

const overlayId = "__boundra_error_view__";

export function createBoundraErrorView(
  options: BoundraErrorViewOptions = {},
): BoundraErrorViewController {
  if (typeof document === "undefined") {
    throw new Error("createBoundraErrorView requires a browser document");
  }

  const target = options.target ?? document.body;
  const entries: Record<OverlaySource, OverlayEntry[]> = {
    runtime: [],
    boundary: [],
  };
  let activeSource: OverlaySource = "runtime";
  let activeIndex = 0;
  let disposed = false;
  let root: HTMLDialogElement | undefined;
  let previousFocus: HTMLElement | undefined;
  let restoreScroll: (() => void) | undefined;
  let themeObserver: MutationObserver | undefined;
  let stopThemeListener: (() => void) | undefined;

  const close = () => {
    if (!root) return;
    root.close();
    root.remove();
    root = undefined;
    themeObserver?.disconnect();
    themeObserver = undefined;
    stopThemeListener?.();
    stopThemeListener = undefined;
    restoreScroll?.();
    restoreScroll = undefined;
    if (previousFocus?.isConnected) previousFocus.focus({ preventScroll: true });
    previousFocus = undefined;
  };

  const dismiss = () => {
    entries[activeSource] = [];
    render();
  };

  const render = () => {
    if (disposed) return;
    if (entries[activeSource].length === 0) {
      activeSource = activeSource === "runtime" ? "boundary" : "runtime";
      activeIndex = 0;
    }
    if (entries[activeSource].length === 0) {
      close();
      return;
    }
    activeIndex = Math.min(activeIndex, entries[activeSource].length - 1);
    const opening = !root;
    if (!root) {
      previousFocus = document.activeElement instanceof HTMLElement
        ? document.activeElement : undefined;
      root = document.createElement("dialog");
      root.id = overlayId;
      root.setAttribute("aria-labelledby", `${overlayId}_title`);
      const content = document.createElement("div");
      content.className = "b-content";
      const status = document.createElement("p");
      status.className = "b-status";
      status.setAttribute("role", "status");
      status.setAttribute("aria-live", "polite");
      root.append(content, status);
      root.addEventListener("cancel", (event) => {
        event.preventDefault();
        dismiss();
      });
      root.addEventListener("keydown", (event) => {
        if (event.key !== "Tab" || !root) return;
        const buttons = [...root.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
        const first = buttons[0];
        const last = buttons[buttons.length - 1];
        if (event.shiftKey && document.activeElement === first && last) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && document.activeElement === last && first) {
          event.preventDefault();
          first.focus();
        }
      });
      target.append(root);
      const systemTheme = window.matchMedia("(prefers-color-scheme: dark)");
      const syncTheme = () => {
        if (!root) return;
        const schemes = getComputedStyle(target).colorScheme.split(" ");
        const prefersDark = schemes.includes("dark") === schemes.includes("light")
          ? systemTheme.matches : schemes.includes("dark");
        const theme = prefersDark ? "dark" : "light";
        if (root.style.colorScheme === theme) return;
        root.style.colorScheme = theme;
        for (const [name, value] of Object.entries(overlayTokens.color[theme])) {
          root.style.setProperty(`--b-${name}`, value);
        }
      };
      syncTheme();
      themeObserver = new MutationObserver(syncTheme);
      for (let host: HTMLElement | null = target; host; host = host.parentElement) {
        themeObserver.observe(host, { attributes: true });
      }
      systemTheme.addEventListener("change", syncTheme);
      stopThemeListener = () => systemTheme.removeEventListener("change", syncTheme);
    }
    renderOverlay({
      root,
      entries,
      activeSource,
      activeIndex,
      onSelectSource(source) {
        activeSource = source;
        activeIndex = 0;
        render();
      },
      onSelectEntry(index) {
        activeIndex = index;
        render();
      },
      onDismiss: dismiss,
      onCopy(button) {
        const dialog = button.closest<HTMLDialogElement>("dialog")!;
        const scope = dialog.dataset.activeDiagnostic ?? "";
        void copyText(formatOverlaySummary(activeSource, entries[activeSource]))
          .then(() => setActionStatus(dialog, scope, "[data-copy]", "Copied", "Copy report"))
          .catch(() => setActionStatus(dialog, scope, "[data-copy]", "Copy unavailable", "Copy report"));
      },
      onOpenInEditor: options.openInEditor,
    });
    if (opening) {
      const restore = [document.documentElement, document.body].map(lockOverflow);
      restoreScroll = () => restore.forEach((unlock) => unlock());
      try {
        root.showModal();
      } catch (error) {
        close();
        throw error;
      }
      root.querySelector<HTMLElement>("[data-dismiss]")?.focus({ preventScroll: true });
    }
  };

  const replace = (source: OverlaySource, next: OverlayEntry[]) => {
    const selected = entries[source][activeIndex];
    const wasEmpty = entries[source].length === 0;
    entries[source] = next;
    if (next.length && (wasEmpty || !entries[activeSource].length)) {
      activeSource = source;
      activeIndex = 0;
    } else if (source === activeSource && selected) {
      const index = next.findIndex((entry) => entryKey(entry) === entryKey(selected));
      if (index >= 0) activeIndex = index;
    }
    render();
  };

  return {
    reportRuntime(error) {
      replace("runtime", createRuntimeEntries(error));
    },
    reportBoundary(payload) {
      replace("boundary", createBoundaryEntries(payload.diagnostics));
    },
    clear(source) {
      if (source) {
        entries[source] = [];
      } else {
        entries.runtime = [];
        entries.boundary = [];
      }
      render();
    },
    dispose() {
      disposed = true;
      close();
    },
  };
}

export function formatBoundraRuntimeSummary(
  error: BoundraRuntimeDiagnostic,
): string {
  return formatOverlaySummary("runtime", createRuntimeEntries(error));
}

export function formatBoundraBoundarySummary(
  payload: BoundraOverlayPayload,
): string {
  return formatOverlaySummary("boundary", createBoundaryEntries(payload.diagnostics));
}

function createRuntimeEntries(error: BoundraRuntimeDiagnostic): OverlayEntry[] {
  if (error.issues.length === 0) {
    return [{
      code: error.code,
      title: `Contract '${error.contract}' rejected ${error.phase}`,
      message: error.message,
      suggestion: error.suggestion,
      metadata: [
        ["contract", error.contract],
        ["phase", error.phase],
        ["path", "value"],
      ],
    }];
  }

  return error.issues.map((issue) => ({
    code: error.code,
    title: formatPath(issue.path),
    message: issue.message,
    suggestion: error.suggestion,
    metadata: [
      ["contract", error.contract],
      ["phase", error.phase],
      ["issue", issue.code],
      ["path", formatPath(issue.path)],
    ],
  }));
}

function createBoundaryEntries(
  diagnostics: ReadonlyArray<BoundraBoundaryDiagnostic>,
): OverlayEntry[] {
  return diagnostics.map((diagnostic) => {
    const checkError = diagnostic.kind === "check-error"
      || (diagnostic.line <= 0 && !diagnostic.rule.startsWith("BR-"));
    const hasLine = Number.isInteger(diagnostic.line) && diagnostic.line > 0;
    const location = diagnostic.file && hasLine ? `${diagnostic.file}:${diagnostic.line}` : undefined;
    return {
      code: diagnostic.rule,
      title: location ?? (checkError ? "Boundary check failed" : diagnostic.file || "Boundary diagnostic"),
      message: diagnostic.message,
      suggestion: diagnostic.suggestion,
      metadata: [
        ...(diagnostic.file ? [[checkError ? "context" : "file", diagnostic.file] as const] : []),
        ...(hasLine ? [["line", String(diagnostic.line)] as const] : []),
        ...(diagnostic.import ? [["import", diagnostic.import] as const] : []),
      ],
      editorLocation: checkError ? undefined : location,
      checkError,
      detail: diagnostic.detail,
    };
  });
}

function formatOverlaySummary(
  source: OverlaySource,
  entries: ReadonlyArray<OverlayEntry>,
): string {
  const heading = `Boundra ${source} diagnostics (${entries.length})`;
  const details = entries.map((entry, index) => {
    const metadata = entry.metadata
      .map(([label, value]) => `${label}: ${value}`)
      .join("\n");
    return [
      `${index + 1}. [${entry.code}] ${entry.title}`,
      metadata,
      `message: ${entry.message}`,
      `suggestion: ${entry.suggestion}`,
      entry.detail && `details: ${entry.detail}`,
    ].filter(Boolean).join("\n");
  });
  return [heading, ...details].join("\n\n");
}

function entryKey(entry: OverlayEntry): string {
  return JSON.stringify([entry.code, entry.title, entry.metadata]);
}

function lockOverflow(element: HTMLElement): () => void {
  const properties = ["overflow-x", "overflow-y"] as const;
  const original = properties.map((property) => ({
    property,
    value: element.style.getPropertyValue(property),
    priority: element.style.getPropertyPriority(property),
  }));
  for (const property of properties) element.style.setProperty(property, "hidden", "important");
  return () => {
    for (const { property, value, priority } of original) {
      if (value) element.style.setProperty(property, value, priority);
      else element.style.removeProperty(property);
    }
  };
}

function renderOverlay(options: {
  root: HTMLDialogElement;
  entries: Record<OverlaySource, OverlayEntry[]>;
  activeSource: OverlaySource;
  activeIndex: number;
  onSelectSource(source: OverlaySource): void;
  onSelectEntry(index: number): void;
  onDismiss(): void;
  onCopy(button: HTMLButtonElement): void;
  onOpenInEditor?: (location: string) => void | Promise<void>;
}) {
  const { root } = options;
  const focused = root.contains(document.activeElement)
    ? document.activeElement as HTMLElement : undefined;
  const focusSelector = focused?.hasAttribute("data-source")
    ? `[data-source="${focused.dataset.source}"]`
    : focused?.hasAttribute("data-index") ? undefined
    : focused?.hasAttribute("data-editor") ? "[data-editor]"
    : focused?.hasAttribute("data-copy") ? "[data-copy]"
    : focused?.hasAttribute("data-dismiss") ? "[data-dismiss]" : undefined;
  const focusedEntry = focused?.dataset.entryKey;
  const previousSource = root.dataset.activeSource;
  const previousScroll = root.querySelector(".b-list")?.scrollTop ?? 0;
  const previousRootScroll = root.scrollTop;
  const activeEntries = options.entries[options.activeSource];
  const selected = activeEntries[options.activeIndex]!;
  const scope = JSON.stringify([options.activeSource, entryKey(selected)]);
  const status = root.querySelector<HTMLElement>(".b-status")!;
  if (root.dataset.activeDiagnostic !== scope) status.textContent = "";
  root.dataset.activeDiagnostic = scope;
  root.dataset.activeSource = options.activeSource;
  const { color, type } = overlayTokens;
  const multipleSources = options.entries.runtime.length > 0 && options.entries.boundary.length > 0;
  const multipleEntries = activeEntries.length > 1;
  const category = options.activeSource === "runtime" ? "Runtime error"
    : selected.checkError ? "Check failed" : "Boundary violation";
  root.querySelector<HTMLElement>(".b-content")!.innerHTML = `
    <style>
      #${overlayId}{
        position:fixed;inset:0;margin:0;width:100%;height:100%;max-width:none;max-height:none;
        border:0;box-sizing:border-box;padding:clamp(16px,8vh,84px) clamp(12px,5vw,48px);
        background:transparent;color:var(--b-text);font:14px/1.5 ${type.sans};overflow:auto
      }
      #${overlayId}::backdrop{background:var(--b-backdrop)}
      #${overlayId} *{box-sizing:border-box}
      #${overlayId} .b-shell{
        width:min(650px,100%);margin:auto;border:1px solid var(--b-border);border-top:3px solid ${color.accent};
        border-radius:12px;background:var(--b-surface);box-shadow:0 16px 48px var(--b-shadow);overflow:hidden
      }
      #${overlayId} .b-shell.b-multiple{width:min(880px,100%)}
      #${overlayId} .b-head{
        display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:8px;
        padding:12px 20px;border-bottom:1px solid var(--b-border)
      }
      #${overlayId} .b-brand{font-weight:750;color:var(--b-accent-text)}
      #${overlayId} .b-actions,#${overlayId} .b-tabs{display:flex;flex-wrap:wrap;gap:8px}
      #${overlayId} .b-tabs{padding:8px 20px;border-bottom:1px solid var(--b-border)}
      #${overlayId} button{
        font:inherit;color:inherit;min-height:36px;padding:6px 10px;
        border:1px solid var(--b-border);border-radius:6px;background:var(--b-surface);cursor:pointer
      }
      #${overlayId} button:hover{background:var(--b-subtle)}
      #${overlayId} button:focus-visible{outline:2px solid var(--b-accent-text);outline-offset:2px}
      #${overlayId} .b-tab[aria-pressed=true],#${overlayId} .b-item[aria-current=true]{
        color:var(--b-accent-text);background:var(--b-accent-surface);border-color:${color.accent}
      }
      #${overlayId} .b-multiple .b-layout{display:grid;grid-template-columns:minmax(0,220px) minmax(0,1fr)}
      #${overlayId} .b-list{
        list-style:none;margin:0;padding:12px;max-height:55vh;overflow:auto;
        border-right:1px solid var(--b-border);background:var(--b-subtle)
      }
      #${overlayId} .b-list li+li{margin-top:6px}
      #${overlayId} .b-item{width:100%;text-align:left;overflow-wrap:anywhere}
      #${overlayId} .b-code{font:600 12px/1.5 ${type.mono};color:var(--b-muted)}
      #${overlayId} .b-item-title{display:block;font-size:13px}
      #${overlayId} .b-detail{min-width:0;padding:clamp(16px,3vw,28px);overflow-wrap:anywhere}
      #${overlayId} .b-kicker{display:flex;align-items:center;flex-wrap:wrap;gap:8px;margin:0 0 7px;font-weight:650;color:var(--b-error)}
      #${overlayId} h1{
        margin:0;font:720 clamp(20px,3vw,27px)/1.22 ${type.sans};letter-spacing:-.02em;white-space:pre-wrap
      }
      #${overlayId} .b-fix{margin:16px 0}
      #${overlayId} .b-fix p{margin:2px 0 0;color:var(--b-muted);white-space:pre-wrap}
      #${overlayId} dl{
        display:grid;grid-template-columns:max-content minmax(0,1fr);gap:4px 12px;
        margin:16px 0 0;padding-top:12px;border-top:1px solid var(--b-border);font:12px/1.5 ${type.mono}
      }
      #${overlayId} dt{color:var(--b-muted)}
      #${overlayId} dd{margin:0}
      #${overlayId} .b-message{
        margin:12px 0 0;padding:10px 12px;background:var(--b-subtle);color:var(--b-muted);
        border:1px solid var(--b-border);border-radius:6px;font:12px/1.5 ${type.mono};white-space:pre-wrap
      }
      #${overlayId} .b-editor{margin-top:14px;color:var(--b-accent-text)}
      #${overlayId} .b-status{
        position:fixed;bottom:16px;right:16px;max-width:calc(100% - 32px);margin:0;padding:8px 12px;
        border:1px solid var(--b-border);border-radius:6px;background:var(--b-surface);pointer-events:none
      }
      #${overlayId} .b-status:empty{padding:0;border:0;clip-path:inset(50%)}
      @media(max-width:600px){
        #${overlayId} .b-head,#${overlayId} .b-tabs{padding-inline:12px}
        #${overlayId} .b-multiple .b-layout{display:block}
        #${overlayId} .b-list{max-height:140px;border-right:0;border-bottom:1px solid var(--b-border)}
      }
      @media(prefers-reduced-motion:reduce){#${overlayId},#${overlayId} *{scroll-behavior:auto!important;animation:none!important;transition:none!important}}
    </style>
    <section class="b-shell${multipleEntries ? " b-multiple" : ""}">
      <header class="b-head">
        <span class="b-brand">Boundra</span>
        <div class="b-actions">
          <button data-copy type="button">Copy report</button>
          <button data-dismiss type="button" aria-label="Dismiss current Boundra diagnostics">Dismiss · Esc</button>
        </div>
      </header>
      ${multipleSources ? `<nav class="b-tabs" aria-label="Diagnostic sources">${renderSourceTab("runtime", options)}${renderSourceTab("boundary", options)}</nav>` : ""}
      <div class="b-layout">
        ${multipleEntries ? `<ol class="b-list" aria-label="${options.activeSource} diagnostics">${activeEntries.map((entry, index) => renderEntryButton(entry, index, index === options.activeIndex)).join("")}</ol>` : ""}
        <section class="b-detail">
          <p class="b-kicker">${category}<code class="b-code">${escapeHtml(selected.code)}</code>${multipleEntries ? `<span class="b-code">${options.activeIndex + 1} of ${activeEntries.length}</span>` : ""}</p>
          <h1 id="${overlayId}_title">${escapeHtml(selected.message || selected.title)}</h1>
          ${selected.suggestion ? `<div class="b-fix"><strong>How to fix</strong><p>${escapeHtml(selected.suggestion)}</p></div>` : ""}
          ${selected.metadata.length ? `<dl>${selected.metadata.map(([label, value]) => `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`).join("")}</dl>` : ""}
          ${selected.detail ? `<pre class="b-message">${escapeHtml(selected.detail)}</pre>` : ""}
          ${selected.editorLocation && options.onOpenInEditor ? `<button class="b-editor" data-editor="${escapeHtml(selected.editorLocation)}" type="button">Open in editor ↗</button>` : ""}
        </section>
      </div>
    </section>`;

  root.querySelectorAll<HTMLButtonElement>("[data-source]").forEach((button) => {
    button.addEventListener("click", () => {
      options.onSelectSource(button.dataset.source as OverlaySource);
    });
  });
  root.querySelectorAll<HTMLButtonElement>("[data-index]").forEach((button) => {
    button.addEventListener("click", () => {
      options.onSelectEntry(Number(button.dataset.index));
    });
  });
  root.querySelector<HTMLButtonElement>("[data-dismiss]")
    ?.addEventListener("click", options.onDismiss);
  root.querySelector<HTMLButtonElement>("[data-copy]")
    ?.addEventListener("click", (event) => {
      options.onCopy(event.currentTarget as HTMLButtonElement);
    });
  root.querySelector<HTMLButtonElement>("[data-editor]")
    ?.addEventListener("click", (event) => {
      const location = (event.currentTarget as HTMLButtonElement).dataset.editor;
      if (location && options.onOpenInEditor) {
        const openInEditor = options.onOpenInEditor;
        void Promise.resolve().then(() => openInEditor(location))
          .then(() => setActionStatus(root, scope, "[data-editor]", "Editor opened", "Open in editor ↗"))
          .catch(() => setActionStatus(root, scope, "[data-editor]", "Editor unavailable", "Open in editor ↗"));
      }
    });
  const list = root.querySelector<HTMLElement>(".b-list");
  if (list) list.scrollTop = previousScroll;
  root.scrollTop = previousRootScroll;
  const nextFocus = focusSelector ? root.querySelector<HTMLButtonElement>(focusSelector)
    : focusedEntry && previousSource === options.activeSource
      ? [...root.querySelectorAll<HTMLButtonElement>("[data-index]")].find((button) => button.dataset.entryKey === focusedEntry)
        ?? root.querySelector<HTMLButtonElement>(`[data-index="${options.activeIndex}"]`)
      : undefined;
  if (focused) {
    (nextFocus && !nextFocus.disabled ? nextFocus : root.querySelector<HTMLButtonElement>("[data-dismiss]"))
      ?.focus({ preventScroll: true });
  }
  root.querySelectorAll<HTMLButtonElement>("[data-source], [data-index]").forEach((button) => {
    button.addEventListener("keydown", (event) => {
      const horizontal = button.hasAttribute("data-source");
      const previous = horizontal ? "ArrowLeft" : "ArrowUp";
      const next = horizontal ? "ArrowRight" : "ArrowDown";
      if (![previous, next, "Home", "End"].includes(event.key)) return;
      const buttons = Array.from(root.querySelectorAll<HTMLButtonElement>(
        horizontal ? "[data-source]:not(:disabled)" : "[data-index]",
      ));
      const index = buttons.indexOf(button);
      const destination = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1
        : (index + (event.key === next ? 1 : -1) + buttons.length) % buttons.length;
      event.preventDefault();
      buttons[destination]?.focus();
      buttons[destination]?.click();
      const selector = horizontal ? `[data-source="${buttons[destination]?.dataset.source}"]`
        : `[data-index="${destination}"]`;
      root.querySelector<HTMLElement>(selector)?.scrollIntoView({ block: "nearest" });
    });
  });
}

function renderSourceTab(source: OverlaySource, options: {
  entries: Record<OverlaySource, OverlayEntry[]>;
  activeSource: OverlaySource;
}) {
  const count = options.entries[source].length;
  const label = source === "runtime" ? "Runtime"
    : options.entries.boundary.some((entry) => entry.checkError) ? "Checks" : "Boundaries";
  return `<button class="b-tab" data-source="${source}" type="button" aria-pressed="${source === options.activeSource}" ${count === 0 ? "disabled" : ""}>${label} · ${count}</button>`;
}

function renderEntryButton(
  entry: OverlayEntry,
  index: number,
  selected: boolean,
) {
  return `<li><button class="b-item" data-index="${index}" data-entry-key="${escapeHtml(entryKey(entry))}" type="button" aria-current="${selected}"><span class="b-code">${escapeHtml(entry.code)}</span><span class="b-item-title">${escapeHtml(entry.title)}</span></button></li>`;
}

async function copyText(value: string) {
  if (!navigator.clipboard?.writeText) {
    throw new Error("Clipboard API unavailable");
  }
  await navigator.clipboard.writeText(value);
}

function setActionStatus(
  root: HTMLDialogElement,
  scope: string,
  selector: string,
  status: string,
  label: string,
) {
  if (!root.isConnected || root.dataset.activeDiagnostic !== scope) return;
  root.querySelector(".b-status")?.replaceChildren(status);
  const button = root.querySelector<HTMLButtonElement>(selector);
  if (!button) return;
  button.textContent = status;
  window.setTimeout(() => {
    if (button.isConnected && button.textContent === status) button.textContent = label;
  }, 1600);
}

function formatPath(path: ReadonlyArray<string | number>) {
  return path.reduce<string>((value, part) =>
    typeof part === "number"
      ? `${value}[${part}]`
      : value
        ? `${value}.${part}`
        : part, "") || "value";
}

function escapeHtml(value: string) {
  return value.replace(/[&<>'"]/g, (character) => ({
    "&": "&amp;",
    "<": "&lt;",
    ">": "&gt;",
    "'": "&#39;",
    "\"": "&quot;",
  })[character]!);
}
