export const groups = [
  {
    anchor: "start-here",
    label: "Start here",
    items: [
      ["user-guide", "User guide"],
      ["quickstart", "Quickstart"],
      ["cli-install", "Installation"],
      ["example", "Order and billing example"],
    ],
  },
  {
    anchor: "architecture",
    label: "Architecture",
    items: [
      ["architecture", "Architecture"],
      ["boundary-rules", "Boundary rules"],
      ["domain-manifest-spec", "Domain manifests"],
      ["product-positioning", "Adoption and limitations"],
    ],
  },
  {
    anchor: "runtime-and-frameworks",
    label: "Runtime and frameworks",
    items: [
      ["contract-schema-spec", "Contracts"],
      ["http-transport", "HTTP transport"],
      ["framework-surface", "Framework surface"],
      ["vite-integration", "Vite integration"],
      ["error-view", "Development error view"],
    ],
  },
  {
    anchor: "reference",
    label: "Reference",
    items: [
      ["cli-spec-v1", "CLI commands"],
      ["config-spec", "Configuration"],
      ["config-authoring", "Configuration authoring"],
      ["diagnostic-spec", "Diagnostics"],
      ["ci-integration", "CI integration"],
      ["performance", "Performance"],
      ["framework-conformance", "Framework compatibility"],
    ],
  },
];

export const publicLocales = ["en", "ko", "ja", "zh-cn"];
export const publicSlugs = groups.flatMap(({ items }) => items.map(([slug]) => slug)).filter(slug => slug !== "example");

export const publicDocSource = (slug, locale) => locale + "/" + slug + ".md";
export const publicDocSlug = (slug, locale) => slug + (locale === "en" ? "" : "." + locale);
export const legacyPublicDocSources = new Set(publicLocales.flatMap(locale =>
  publicSlugs.map(slug => publicDocSlug(slug, locale) + ".md")
));

export function parsePublicDocSource(source) {
  const match = /^([^/]+)\/([a-z0-9-]+)\.md$/.exec(source);
  if (!match) return;
  const [, locale, slug] = match;
  if (publicLocales.includes(locale) && publicSlugs.includes(slug)) return { locale, slug };
}
