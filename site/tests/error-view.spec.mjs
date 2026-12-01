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
  await expect(dialog.getByRole("heading", { name: "order.id" })).toBeVisible();
  await dialog.getByRole("button", { name: /order.id/ }).focus();
  await page.keyboard.press("ArrowDown");
  await expect(dialog.getByRole("heading", { name: "order.quantity" })).toBeVisible();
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
  await expect(dialog.getByRole("heading", { name: /very-long-file-name/ })).toBeVisible();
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
