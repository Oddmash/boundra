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

  const close = () => {
    if (!root) return;
    root.close();
    root.remove();
    root = undefined;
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
  return diagnostics.map((diagnostic) => ({
    code: diagnostic.rule,
    title: `${diagnostic.file}:${diagnostic.line}`,
    message: diagnostic.message,
    suggestion: diagnostic.suggestion,
    metadata: [
      ["file", diagnostic.file],
      ["line", String(diagnostic.line)],
      ...(diagnostic.import ? [["import", diagnostic.import] as const] : []),
    ],
    editorLocation: diagnostic.line > 0
      ? `${diagnostic.file}:${diagnostic.line}`
      : undefined,
  }));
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
  const { color, opacity, size, space, type } = overlayTokens;
  root.querySelector<HTMLElement>(".b-content")!.innerHTML = `
    <style>
      #${overlayId}{position:fixed;inset:0;margin:0;width:100%;height:100%;max-width:none;max-height:none;border:0;box-sizing:border-box;z-index:${size.layer};padding:${size.framePaddingBlock} ${size.framePaddingInline};background:${color.backdrop};color:${color.text};font-family:${type.mono};overflow:auto}
      #${overlayId} *{box-sizing:border-box}#${overlayId} button{font:inherit}#${overlayId} .b-shell{width:min(${size.shellWidth},100%);min-height:${size.shellHeight};margin:auto;border:${size.border} solid ${color.shellBorder};border-radius:${size.shellRadius};background:${color.shell};box-shadow:${size.shellElevation} ${color.shadow};overflow:hidden}
      #${overlayId} .b-head{display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:${space.px10};padding:${space.px15} ${space.px20};background:${color.accent};color:${color.onAccent}}#${overlayId} .b-brand{font-size:${type.label};font-weight:${type.heavy};letter-spacing:${type.brandTracking};text-transform:uppercase}#${overlayId} .b-actions{display:flex;flex-wrap:wrap;gap:${space.px8}}
      #${overlayId} .b-action{border:${size.border} solid ${color.actionBorder};border-radius:${size.pillRadius};padding:${space.px7} ${space.px11};background:${color.action};color:${color.onAccent};font-size:${type.label};font-weight:${type.strong};cursor:pointer}#${overlayId} .b-action:hover{background:${color.focus}}#${overlayId} .b-action:focus-visible,#${overlayId} .b-tab:focus-visible,#${overlayId} .b-item:focus-visible,#${overlayId} .b-editor:focus-visible{outline:${size.emphasisBorder} solid ${color.focus};outline-offset:${size.focusOffset}}
      #${overlayId} .b-tabs{display:flex;flex-wrap:wrap;gap:${space.px8};padding:${space.px14} ${space.px20};border-bottom:${size.border} solid ${color.separator};background:${color.secondarySurface}}#${overlayId} .b-tab{border:${size.border} solid ${color.tabBorder};border-radius:${size.pillRadius};padding:${space.px8} ${space.px13};background:transparent;color:${color.tabText};font-size:${type.label};cursor:pointer}#${overlayId} .b-tab[aria-pressed=true]{border-color:${color.accent};background:${color.selectedTab};color:${color.selectedTabText}}#${overlayId} .b-tab:disabled{opacity:${opacity.disabledTab};cursor:not-allowed}
      #${overlayId} .b-layout{display:grid;grid-template-columns:${size.listColumn} minmax(0,1fr);min-height:${size.layoutHeight}}#${overlayId} .b-list{margin:0;padding:${space.px14};list-style:none;border-right:${size.border} solid ${color.separator};background:${color.list};overflow:auto}#${overlayId} .b-item{display:block;width:100%;margin:0 0 ${space.px8};border:${size.border} solid ${color.itemBorder};border-radius:${size.itemRadius};padding:${space.px14};background:${color.item};color:${color.itemText};text-align:left;cursor:pointer}#${overlayId} .b-item[aria-current=true]{border-color:${color.accent};background:${color.selectedItem}}#${overlayId} .b-code{display:block;margin-bottom:${space.px7};color:${color.accent};font-size:${type.code};font-weight:${type.heavy};letter-spacing:${type.labelTracking}}#${overlayId} .b-item-title{display:block;overflow:hidden;font-size:${type.item};line-height:${type.itemLineHeight};overflow-wrap:anywhere;white-space:normal}
      #${overlayId} .b-detail{padding:${size.detailPadding};overflow:auto}#${overlayId} .b-kicker{margin:0 0 ${space.px10};color:${color.accent};font-size:${type.label};font-weight:${type.heavy};letter-spacing:${type.labelTracking};text-transform:uppercase}#${overlayId} h1{margin:0 0 ${space.px28};font:${type.headingWeight} ${type.heading}/${type.headingLineHeight} ${type.sans};letter-spacing:${type.headingTracking};overflow-wrap:anywhere}#${overlayId} dl{display:grid;grid-template-columns:max-content minmax(0,1fr);gap:${space.px8} ${space.px18};margin:0 0 ${space.px24};padding:${space.px16} ${space.px18};border:${size.border} solid ${color.separator};border-radius:${size.metadataRadius};background:${color.secondarySurface};font-size:${type.label}}#${overlayId} dt{color:${color.metadataLabel}}#${overlayId} dd{margin:0;color:${color.metadataText};overflow-wrap:anywhere}
      #${overlayId} .b-message{margin:0;padding:${space.px18};border-left:${size.emphasisBorder} solid ${color.accent};background:${color.message};color:${color.messageText};white-space:pre-wrap;overflow-wrap:anywhere;line-height:${type.bodyLineHeight}}#${overlayId} .b-fix{margin:${space.px24} 0 0;color:${color.suggestion};font:${type.suggestion}/${type.bodyLineHeight} ${type.sans}}#${overlayId} .b-fix strong{color:${color.accent}}#${overlayId} .b-editor{margin-top:${space.px20};border:0;border-bottom:${size.border} solid ${color.accent};padding:0 0 ${space.px2};background:transparent;color:${color.accent};cursor:pointer}
      #${overlayId}::backdrop{background:transparent}
      #${overlayId} .b-action,#${overlayId} .b-tab,#${overlayId} .b-editor{min-height:36px}
      #${overlayId} .b-action,#${overlayId} .b-tab,#${overlayId} .b-item{transition:background-color 140ms ease,border-color 140ms ease}
      #${overlayId} .b-status{position:fixed;bottom:16px;right:16px;max-width:calc(100% - 32px);margin:0;padding:12px 16px;border:1px solid ${color.shellBorder};border-radius:${size.metadataRadius};background:${color.shell};color:${color.metadataText};font-size:${type.label};pointer-events:none}#${overlayId} .b-status:empty{padding:0;border:0;clip-path:inset(50%)}
      #${overlayId}[open]{animation:boundra-error-enter 160ms ease-out}
      @keyframes boundra-error-enter{from{opacity:0}to{opacity:1}}
      @media(max-width:${size.mobileBreakpoint}){#${overlayId}{padding:0}#${overlayId} .b-shell{min-height:100%;border:0;border-radius:0}#${overlayId} .b-head{align-items:flex-start}#${overlayId} .b-layout{display:block}#${overlayId} .b-list{display:block;max-height:220px;min-height:0;border-right:0;border-bottom:${size.border} solid ${color.separator};overflow:auto}#${overlayId} .b-item{min-width:0;margin:0 0 ${space.px8}}#${overlayId} .b-detail{padding:${space.px24} ${space.px20}}#${overlayId} dl{grid-template-columns:1fr;gap:${space.px4}}#${overlayId} dd{margin-bottom:${space.px8}}}
      @media(prefers-reduced-motion:reduce){#${overlayId},#${overlayId} *{scroll-behavior:auto!important;animation:none!important;transition:none!important}}
    </style>
    <section class="b-shell">
      <header class="b-head"><span class="b-brand">Boundra development error view</span><div class="b-actions"><button class="b-action" data-copy type="button">Copy report</button><button class="b-action" data-dismiss type="button" aria-label="Dismiss current Boundra diagnostics">Dismiss · Esc</button></div></header>
      <nav class="b-tabs" aria-label="Diagnostic sources">${renderSourceTab("runtime", options)}${renderSourceTab("boundary", options)}</nav>
      <div class="b-layout">
        <ol class="b-list" aria-label="${escapeHtml(options.activeSource)} diagnostics">${activeEntries.map((entry, index) => renderEntryButton(entry, index, index === options.activeIndex)).join("")}</ol>
        <section class="b-detail"><p class="b-kicker">${escapeHtml(selected.code)} · ${options.activeIndex + 1} of ${activeEntries.length}</p><h1 id="${overlayId}_title">${escapeHtml(selected.title)}</h1><dl>${selected.metadata.map(([label, value]) => `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`).join("")}</dl><pre class="b-message">${escapeHtml(selected.message)}</pre><p class="b-fix"><strong>How to fix</strong><br>${escapeHtml(selected.suggestion)}</p>${selected.editorLocation && options.onOpenInEditor ? `<button class="b-editor" data-editor="${escapeHtml(selected.editorLocation)}" type="button">Open in editor ↗</button>` : ""}</section>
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
  const label = source === "runtime" ? "Runtime" : "Boundaries";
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
