import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { test, expect } from "@playwright/test";

const source = (name) => stripTypeScriptTypes(readFileSync(
  new URL(`../../packages/ui/src/${name}`, import.meta.url), "utf8",
));
const tokens = `data:text/javascript;base64,${Buffer.from(source("overlay-tokens.ts")).toString("base64")}`;
const renderer = source("index.ts").replace("./overlay-tokens.js", tokens);

test("development error view preserves keyboard focus, diagnostics and restoration", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setContent('<button id="trigger">Application action</button><div style="height:2000px"></div>');
  await page.locator("#trigger").focus();
  await page.evaluate(() => document.body.style.setProperty("overflow-x", "clip", "important"));
  await page.addScriptTag({ type: "module", content: renderer + `
    const runtime = { name: "BoundraRuntimeError", code: "RUNTIME-001", contract: "create-order",
      phase: "input", message: "Rejected", suggestion: "Fix input",
      issues: [{ code: "invalid_type", path: ["order", "id"], message: "Expected string" },
        { code: "invalid_type", path: ["order", "quantity"], message: "Expected number" }] };
    const boundary = { source: "boundary", diagnostics: [{rule: "BR-001",
      file: "domains/orders/client/" + "very-long-file-name".repeat(5) + ".ts",
      line: 4, import: "../server/store", message: "Invalid boundary", suggestion: "Use shared contract"}] };
    window.view = createBoundraErrorView({ openInEditor() { return new Promise((_, reject) => { window.rejectEditor = reject; }); } });
    window.view.reportRuntime(runtime);
    window.view.reportBoundary(boundary);
    window.refreshRuntime = () => window.view.reportRuntime(runtime);
    window.refreshBoundary = () => window.view.reportBoundary(boundary);
  ` });
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await expect(page.getByRole("button", { name: "Dismiss current Boundra diagnostics" })).toBeFocused();
  await expect.poll(() => page.evaluate(() => document.documentElement.style.overflow)).toBe("hidden");
  await expect.poll(() => dialog.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
  await expect.poll(() => dialog.evaluate((element) => getComputedStyle(element).animationName)).toBe("none");
  await testInfo.attach("mobile-error-view", { body: await page.screenshot(), contentType: "image/png" });
  await page.setViewportSize({ width: 1280, height: 800 });
  await testInfo.attach("desktop-error-view", { body: await page.screenshot(), contentType: "image/png" });
  await page.getByRole("button", { name: "Open in editor" }).click();
  await page.evaluate(() => { window.refreshBoundary(); window.rejectEditor(new Error("unavailable")); });
  await expect(dialog.getByRole("status")).toHaveText("Editor unavailable");
  await page.getByRole("button", { name: "Runtime · 2" }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("button", { name: "Boundaries · 1" })).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(page.getByRole("button", { name: "Runtime · 2" })).toBeFocused();
  await dialog.getByRole("button", { name: /order.quantity/ }).focus();
  await page.evaluate(() => window.refreshRuntime());
  await expect(dialog.getByRole("button", { name: /order.quantity/ })).toBeFocused();
  await expect(dialog.getByRole("heading", { name: "Expected string" })).toBeVisible();
  await dialog.getByRole("button", { name: /order.id/ }).focus();
  await page.keyboard.press("ArrowDown");
  await expect(dialog.getByRole("heading", { name: "Expected number" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: /order.quantity/ })).toBeFocused();
  await page.evaluate(() => window.refreshRuntime());
  await expect(dialog.getByRole("button", { name: /order.quantity/ })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(dialog.getByRole("button", { name: "Copy report" })).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(dialog.getByRole("button", { name: /order.quantity/ })).toBeFocused();
  await page.evaluate(() => document.querySelector("#trigger").focus());
  await expect(page.locator("#trigger")).not.toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog.getByRole("heading", { name: "Invalid boundary" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(page.locator("#trigger")).toBeFocused();
  await expect.poll(() => page.evaluate(() => document.documentElement.style.overflow)).toBe("");
  const originalOverflow = () => page.evaluate(() => [document.body.style.getPropertyValue("overflow-x"), document.body.style.getPropertyPriority("overflow-x"), document.body.style.getPropertyValue("overflow-y")]);
  await expect.poll(originalOverflow).toEqual(["clip", "important", ""]);
  await page.evaluate(() => { window.refreshRuntime(); window.view.dispose(); });
  await expect.poll(originalOverflow).toEqual(["clip", "important", ""]);
  await expect(dialog).toHaveCount(0);
  await expect(page.locator("#trigger")).toBeFocused();
});

test("a failed check leads with the cause and follows the host and system theme", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1000, height: 620 });
  await page.emulateMedia({ colorScheme: "light" });
  await page.setContent('<style>html[data-theme="dark"] {color-scheme:dark}</style>');
  await page.addScriptTag({ type: "module", content: renderer + `
    createBoundraErrorView({ openInEditor() {} }).reportBoundary({
      source: "boundary", diagnostics: [{
        rule: "PROJECT-002", file: "/workspace/orders", line: 0, import: "",
        kind: "check-error", message: "Boundra CLI could not be found", detail: "spawn boundra ENOENT",
        suggestion: "Install Boundra in this workspace, verify it with npm exec boundra -- --version, then restart Vite through your package manager."
      }]
    });
  ` });
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading", { name: "Boundra CLI could not be found" })).toBeVisible();
  await expect(dialog.getByText("Check failed")).toBeVisible();
  const technical = dialog.getByText("Technical details");
  await expect(dialog.getByText("spawn boundra ENOENT")).toBeHidden();
  await technical.focus();
  await page.keyboard.press("Enter");
  await expect(dialog.getByText("spawn boundra ENOENT")).toBeVisible();
  await expect(dialog.getByText("/workspace/orders", { exact: true })).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(dialog.getByRole("button", { name: "Copy report" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(dialog.getByRole("button", { name: "Dismiss current Boundra diagnostics" })).toBeFocused();
  await technical.click();
  await expect(dialog.getByText("/workspace/orders:0")).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "Open in editor" })).toHaveCount(0);
  await expect(dialog.getByRole("list")).toHaveCount(0);
  const panel = dialog.locator(".b-shell");
  await expect(panel.locator(".b-fix")).toHaveCSS("border-inline-start-color", "rgb(234, 88, 12)");
  await expect(panel).toHaveCSS("background-color", "rgb(255, 255, 255)");
  const lightCapture = testInfo.outputPath("missing-cli-light.png");
  await page.screenshot({ path: lightCapture });
  await testInfo.attach("missing-cli-light", { path: lightCapture, contentType: "image/png" });

  await page.evaluate(() => { document.documentElement.dataset.theme = "dark"; });
  await expect(panel).toHaveCSS("background-color", "rgb(25, 25, 25)");
  const darkCapture = testInfo.outputPath("missing-cli-dark.png");
  await page.screenshot({ path: darkCapture });
  await testInfo.attach("missing-cli-dark", { path: darkCapture, contentType: "image/png" });
  await page.setViewportSize({ width: 320, height: 640 });
  await technical.click();
  await expect.poll(() => dialog.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
  const mobileCapture = testInfo.outputPath("missing-cli-dark-mobile.png");
  await page.screenshot({ path: mobileCapture });
  await testInfo.attach("missing-cli-dark-mobile", { path: mobileCapture, contentType: "image/png" });
  await page.evaluate(() => { delete document.documentElement.dataset.theme; });
  await expect(panel).toHaveCSS("background-color", "rgb(255, 255, 255)");
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(panel).toHaveCSS("background-color", "rgb(25, 25, 25)");
});
