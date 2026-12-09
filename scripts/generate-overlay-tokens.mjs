import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";

const source = new URL("../packages/ui/src/overlay-tokens.json", import.meta.url);
const output = new URL("../packages/ui/src/overlay-tokens.ts", import.meta.url);
const require = createRequire(import.meta.url);
const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const readShared = (path) => read(require.resolve(`@oddmash/ui/tokens/${path}.json`));
const { shared, product, theme, narrow } = read(source);
const { primitive } = readShared("primitive");

function toCss(value) {
  if (Array.isArray(value)) return value.join(", ");
  if (typeof value !== "object") return String(value);
  if ("unit" in value) return `${value.value}${value.unit}`;
  if (value.colorSpace === "srgb") {
    return value.alpha === 1 && value.hex
      ? value.hex
      : `rgb(${value.components.map((component) => Math.round(component * 255)).join(" ")} / ${value.alpha})`;
  }
  if ("offsetX" in value) {
    return [value.offsetX, value.offsetY, value.blur, value.spread, value.color].map(toCss).join(" ");
  }
  throw new Error(`Unsupported Oddmash UI token value: ${JSON.stringify(value)}`);
}

const themes = Object.fromEntries(Object.entries(theme).map(([mode, overrides]) => {
  const { semantic } = readShared(`semantic/${mode}`);
  const lookup = (path) => {
    const token = path.split(".").reduce((group, name) => group?.[name], { primitive, semantic });
    if (!token || !("$value" in token)) throw new Error(`Unknown Oddmash UI token: ${path}`);
    const value = token.$value;
    return typeof value === "string" && /^\{[^{}]+\}$/.test(value)
      ? lookup(value.slice(1, -1))
      : toCss(value);
  };
  const values = Object.fromEntries(Object.entries(shared).map(([name, path]) => [
    name, lookup(`semantic.${path}`),
  ]));
  return [mode, { ...values, ...product, ...overrides }];
}));

// Resolve the published token data at build time; injected styles work in
// any host, including deployments that have no React or CSS loader.
const mark = readFileSync(new URL("../docs/assets/boundra-mark.svg", import.meta.url), "utf8");
const brandMark = `data:image/svg+xml;base64,${Buffer.from(mark).toString("base64")}`;
const generated =
  "// Generated from overlay-tokens.json and @oddmash/ui by pnpm generate-overlay-tokens.\n" +
  `export const overlayTokens = ${JSON.stringify({ themes, narrow, brandMark }, null, 2)} as const;\n`;

if (process.argv.includes("--check")) {
  if (readFileSync(output, "utf8") !== generated) {
    console.error("Overlay tokens are stale. Run pnpm generate-overlay-tokens.");
    process.exitCode = 1;
  }
} else {
  writeFileSync(output, generated);
}
