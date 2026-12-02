import { dirname, posix, relative as relativePath, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parsePublicDocSource, publicDocSlug, publicLocales } from "./src/docs-inventory.mjs";

const docsRoot = fileURLToPath(new URL("../docs/", import.meta.url));

export default function remarkDocLinks() {
  return (tree, file) => {
    const path = String(file.path ?? file.history?.[0] ?? "").replaceAll(
      "\\",
      "/",
    );
    const source = relativePath(docsRoot, resolve(path)).replaceAll("\\", "/");
    if (source.startsWith("../") || !source.endsWith(".md")) return;
    const localizedSource = parsePublicDocSource(source);
    const locale = localizedSource?.locale ?? "en";
    const localePath = locale === "en" ? "" : locale + "/";
    if (localizedSource?.slug === "user-guide") {
      tree.children = tree.children.filter(node => {
        if (node.type !== "paragraph") return true;
        const links = node.children?.filter(child => child.type === "link") ?? [];
        return !(links.length >= 2 && links.every(link => parsePublicDocSource(posix.join(dirname(source), link.url))?.slug === "user-guide") && node.children.every(child => child.type === "link" || (child.type === "text" && /^[·\s]+$/.test(child.value))));
      });
    }
    const rewrite = (node) => {
      if (
        (node.type === "link" || node.type === "image") &&
        node.url &&
        !/^(?:[a-z][a-z\d+.-]*:|\/|#)/i.test(node.url)
      ) {
        const [target, fragment] = node.url.split("#");
        const relative = posix.normalize(posix.join(dirname(source), target));
        const hash = fragment ? `#${fragment}` : "";
        const localizedTarget = parsePublicDocSource(relative);
        const directory = relative.split("/")[0];
        if (relative === "../examples/order-billing")
          node.url = `/boundra/docs/${localePath}example/${hash}`;
        else if (relative.startsWith("assets/"))
          node.url = `/boundra/docs/${relative}${hash}`;
        else if (localizedTarget)
          node.url = `/boundra/docs/${publicDocSlug(localizedTarget.slug, localizedTarget.locale)}/${hash}`;
        else if (relative === directory + "/readme.md" && publicLocales.includes(directory))
          node.url = `/boundra/docs/${directory === "en" ? "" : directory + "/"}${hash}`;
        else if (relative.endsWith(".md") && !relative.startsWith("../"))
          node.url = `/boundra/docs/${relative.slice(0, -3)}/${hash}`;
      }
      for (const child of node.children ?? []) rewrite(child);
    };
    rewrite(tree);
  };
}
