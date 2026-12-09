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
      const style = document.createElement("style");
      style.textContent = overlayStyles;
      root.append(style, content, status);
      root.addEventListener("cancel", (event) => {
        event.preventDefault();
        dismiss();
      });
      root.addEventListener("keydown", (event) => {
        if (event.key !== "Tab" || event.altKey || event.ctrlKey || event.metaKey || !root) return;
        const controls = [...root.querySelectorAll<HTMLElement>("button:not(:disabled), summary")];
        const current = controls.findIndex((control) => control === document.activeElement);
        if (current === -1 || controls.length === 0) return;
        // Keep every overlay action reachable in WebKit with its default
        // keyboard navigation settings, which skip some native controls.
        const direction = event.shiftKey ? -1 : 1;
        const next = (current + direction + controls.length) % controls.length;
        event.preventDefault();
        controls[next]?.focus();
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
        for (const [name, value] of Object.entries(overlayTokens.themes[theme])) {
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
    : focused?.hasAttribute("data-dismiss") ? "[data-dismiss]"
    : focused?.matches("summary") ? ".b-technical summary" : undefined;
  const focusedEntry = focused?.dataset.entryKey;
  const previousSource = root.dataset.activeSource;
  const previousScroll = root.querySelector(".b-list")?.scrollTop ?? 0;
  const previousRootScroll = root.scrollTop;
  const activeEntries = options.entries[options.activeSource];
  const selected = activeEntries[options.activeIndex]!;
  const scope = JSON.stringify([options.activeSource, entryKey(selected)]);
  const status = root.querySelector<HTMLElement>(".b-status")!;
  const sameDiagnostic = root.dataset.activeDiagnostic === scope;
  const showTechnical = sameDiagnostic && root.querySelector<HTMLDetailsElement>(".b-technical")?.open;
  if (!sameDiagnostic) status.textContent = "";
  root.dataset.activeDiagnostic = scope;
  root.dataset.activeSource = options.activeSource;
  const multipleSources = options.entries.runtime.length > 0 && options.entries.boundary.length > 0;
  const multipleEntries = activeEntries.length > 1;
  const category = options.activeSource === "runtime" ? "Runtime error"
    : selected.checkError ? "Check failed" : "Boundary violation";
  const metadata = selected.metadata.length ? `<dl>${selected.metadata.map(([label, value]) =>
    `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`).join("")}</dl>` : "";
  const detail = selected.detail ? `<pre class="b-message">${escapeHtml(selected.detail)}</pre>` : "";
  root.querySelector<HTMLElement>(".b-content")!.innerHTML = `
    <section class="b-shell${multipleEntries ? " b-multiple" : ""}">
      <header class="b-head">
        <span class="b-brand"><img src="${overlayTokens.brandMark}" alt="">Boundra</span>
        <button class="b-dismiss" data-dismiss type="button" aria-label="Dismiss current Boundra diagnostics" title="Dismiss (Esc)">×</button>
      </header>
      ${multipleSources ? `<nav class="b-tabs" aria-label="Diagnostic sources">${renderSourceTab("runtime", options)}${renderSourceTab("boundary", options)}</nav>` : ""}
      <div class="b-layout">
        ${multipleEntries ? `<ol class="b-list" aria-label="${options.activeSource} diagnostics">${activeEntries.map((entry, index) => renderEntryButton(entry, index, index === options.activeIndex)).join("")}</ol>` : ""}
        <section class="b-detail">
          <div class="b-title">
            <span class="b-indicator" aria-hidden="true">!</span>
            <div>
              <p class="b-category">${category}<code class="b-code">${escapeHtml(selected.code)}</code></p>
              <h1 id="${overlayId}_title">${escapeHtml(selected.message || selected.title)}</h1>
            </div>
          </div>
          ${selected.suggestion ? `<div class="b-fix"><h2>How to fix</h2><p>${escapeHtml(selected.suggestion)}</p></div>` : ""}
          ${selected.checkError && (selected.detail || selected.metadata.length) ? `
            <details class="b-technical"${showTechnical ? " open" : ""}>
              <summary>Technical details</summary>
              ${metadata}
              ${detail}
            </details>` : metadata + detail}
          <footer class="b-actions">
            ${selected.editorLocation && options.onOpenInEditor ? `<button class="b-editor" data-editor="${escapeHtml(selected.editorLocation)}" type="button">Open in editor ↗</button>` : ""}
            <button class="b-copy" data-copy type="button">Copy report</button>
          </footer>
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
  const nextFocus = focusSelector ? root.querySelector<HTMLElement>(focusSelector)
    : focusedEntry && previousSource === options.activeSource
      ? [...root.querySelectorAll<HTMLButtonElement>("[data-index]")].find((button) => button.dataset.entryKey === focusedEntry)
        ?? root.querySelector<HTMLButtonElement>(`[data-index="${options.activeIndex}"]`)
      : undefined;
  if (focused) {
    (nextFocus && !nextFocus.matches(":disabled") ? nextFocus : root.querySelector<HTMLButtonElement>("[data-dismiss]"))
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

const overlayStyles = `
  #${overlayId}{
    position:fixed;inset:0;margin:0;width:100%;height:100%;max-width:none;max-height:none;
    border:0;box-sizing:border-box;padding:clamp(var(--b-space-lg),var(--b-panel-inset-desktop),var(--b-article-space) * 3) var(--b-space-lg);
    background:transparent;color:var(--b-text);
    font:var(--b-font-size)/var(--b-font-line) var(--b-font);
    overflow:auto;overscroll-behavior:contain
  }
  #${overlayId}::backdrop{background:var(--b-backdrop)}
  #${overlayId} *{box-sizing:border-box}
  #${overlayId} .b-shell{
    width:min(var(--b-panel-width),100%);margin:auto;
    border:var(--b-unit-border) solid var(--b-line);border-radius:var(--b-radius-panel);
    background:var(--b-surface);box-shadow:var(--b-shadow);overflow:hidden
  }
  #${overlayId} .b-shell.b-multiple{width:min(var(--b-wide-panel-width),100%)}
  #${overlayId} .b-head{
    display:flex;align-items:center;justify-content:space-between;gap:var(--b-space-md);
    padding:var(--b-space-xs) var(--b-space-lg) var(--b-space-xs) var(--b-space-xl);
    border-bottom:var(--b-unit-border) solid var(--b-line)
  }
  #${overlayId} .b-brand{display:flex;align-items:center;gap:var(--b-space-sm);font-weight:var(--b-heading-weight)}
  #${overlayId} .b-brand img{
    width:var(--b-space-xl);height:var(--b-space-xl);border-radius:var(--b-radius-control)
  }
  #${overlayId} .b-tabs{
    display:flex;gap:var(--b-space-sm);flex-wrap:wrap;
    padding:var(--b-space-sm) var(--b-space-lg);border-bottom:var(--b-unit-border) solid var(--b-line)
  }
  #${overlayId} button,#${overlayId} summary{
    color:inherit;font:inherit;font-weight:var(--b-label-weight);
    min-height:var(--b-touch-target);cursor:pointer
  }
  #${overlayId} button{
    padding:var(--b-space-xs) var(--b-space-md);background:transparent;
    border:var(--b-unit-border) solid transparent;border-radius:var(--b-radius-control)
  }
  #${overlayId} button:hover{background:var(--b-subtle)}
  #${overlayId} :is(button,summary):focus-visible{
    outline:var(--b-focus-width) solid var(--b-focus);outline-offset:var(--b-focus-offset)
  }
  #${overlayId} .b-dismiss{
    min-width:var(--b-touch-target);padding:0;color:var(--b-muted);
    font-size:var(--b-space-xl);font-weight:normal;line-height:1
  }
  #${overlayId} .b-tab[aria-pressed=true],#${overlayId} .b-item[aria-current=true]{
    color:var(--b-brand-text);background:var(--b-brand-tint);border-color:currentColor
  }
  #${overlayId} .b-multiple .b-layout{display:grid;grid-template-columns:minmax(0,var(--b-list-width)) minmax(0,1fr)}
  #${overlayId} .b-list{
    list-style:none;margin:0;padding:var(--b-space-md);max-height:60vh;overflow:auto;
    border-inline-end:var(--b-unit-border) solid var(--b-line);background:var(--b-subtle)
  }
  #${overlayId} .b-list li+li{margin-top:var(--b-space-xs)}
  #${overlayId} .b-item{width:100%;text-align:start;overflow-wrap:anywhere}
  #${overlayId} .b-item:hover{background:var(--b-surface)}
  #${overlayId} .b-code{
    font:var(--b-font-small)/var(--b-font-line) var(--b-mono);color:var(--b-muted)
  }
  #${overlayId} .b-item-title{display:block}
  #${overlayId} .b-detail{
    min-width:0;padding:var(--b-article-space);overflow-wrap:anywhere
  }
  #${overlayId} .b-title{display:flex;align-items:flex-start;gap:var(--b-space-md)}
  #${overlayId} .b-title>div{min-width:0}
  #${overlayId} .b-indicator{
    flex:none;display:grid;place-items:center;margin-block-start:var(--b-space-xs);
    width:var(--b-status-icon-width);height:var(--b-status-icon-width);color:var(--b-danger);
    border:var(--b-unit-border) solid currentColor;border-radius:var(--b-radius-pill);
    font-weight:var(--b-heading-weight)
  }
  #${overlayId} .b-category{
    display:flex;align-items:baseline;gap:var(--b-space-xs) var(--b-space-sm);flex-wrap:wrap;
    margin:0 0 var(--b-space-xs);color:var(--b-muted);font-weight:var(--b-label-weight)
  }
  #${overlayId} .b-category code{
    padding-inline:var(--b-space-xs);border-radius:var(--b-radius-control);background:var(--b-subtle)
  }
  #${overlayId} h1{
    margin:0;color:inherit;font:var(--b-heading-weight) var(--b-heading-size)/var(--b-heading-line) var(--b-font);
    letter-spacing:var(--b-heading-tracking);white-space:pre-wrap
  }
  #${overlayId} .b-fix{
    margin-block-start:var(--b-space-xl);padding:var(--b-space-lg);background:var(--b-subtle);
    border-inline-start:var(--b-focus-width) solid var(--b-brand);border-radius:var(--b-radius-control)
  }
  #${overlayId} .b-fix h2{margin:0;color:inherit;font:inherit;font-weight:var(--b-heading-weight)}
  #${overlayId} .b-fix p{margin:var(--b-space-xs) 0 0;color:var(--b-muted);white-space:pre-wrap}
  #${overlayId} .b-technical{
    margin-block-start:var(--b-space-lg);border-block-end:var(--b-unit-border) solid var(--b-line)
  }
  #${overlayId} summary{
    padding-block:var(--b-space-md);color:var(--b-muted);
    border-radius:var(--b-radius-control)
  }
  #${overlayId} summary:hover{color:var(--b-text)}
  #${overlayId} dl{
    display:grid;grid-template-columns:max-content minmax(0,1fr);gap:var(--b-space-xs) var(--b-space-md);
    margin:var(--b-space-lg) 0 0;font:var(--b-font-small)/var(--b-font-line) var(--b-mono)
  }
  #${overlayId} dt{color:var(--b-muted)}
  #${overlayId} dd{margin:0}
  #${overlayId} .b-message{
    padding:var(--b-space-md);background:var(--b-subtle);color:var(--b-text);
    border-radius:var(--b-radius-control);font:var(--b-font-small)/var(--b-font-line) var(--b-mono);
    white-space:pre-wrap;overflow-wrap:anywhere
  }
  #${overlayId} .b-actions{
    display:flex;justify-content:flex-end;flex-wrap:wrap;gap:var(--b-space-sm);margin-block-start:var(--b-space-lg)
  }
  #${overlayId} .b-copy{border-color:var(--b-border)}
  #${overlayId} .b-editor{color:var(--b-on-action);background:var(--b-action)}
  #${overlayId} .b-editor:hover{background:var(--b-action-hover)}
  #${overlayId} .b-status{
    position:absolute;width:var(--b-unit-border);height:var(--b-unit-border);margin:0;
    overflow:hidden;clip-path:inset(50%);white-space:nowrap
  }
  @media(max-width:${overlayTokens.narrow}){
    #${overlayId}{padding:var(--b-space-sm)}
    #${overlayId} .b-head{padding-inline-start:var(--b-space-lg)}
    #${overlayId} .b-detail{padding:var(--b-space-lg)}
    #${overlayId} .b-multiple .b-layout{display:block}
    #${overlayId} .b-list{
      max-height:var(--b-list-mobile-height);border-inline-end:0;border-block-end:var(--b-unit-border) solid var(--b-line)
    }
  }
  @media(prefers-reduced-motion:reduce){
    #${overlayId},#${overlayId} *{scroll-behavior:auto!important;animation:none!important;transition:none!important}
  }
`;
