# Framework consumer conformance

The Next.js fixture also exposes a real contract-backed HTTP route. The packed
client uses its native HTTP transport to call the route and validate the result;
a direct invalid request, malformed JSON, missing input and a fixture-only
handler failure exercise server-side validation and safe host error responses
without leaking the request body or internal error details.

The release gate exercises the packed package, not workspace source aliases. Run `pnpm install --frozen-lockfile`, then `node scripts/verify-framework-consumers.mjs` on Node 24 with Rust and Chromium available. The test creates a disposable project, installs pinned consumer dependencies, builds Next.js App Router and Vite, and checks the actual browser output. It verifies nested-domain coverage, a public alias, a structured application-to-internal-import diagnostic, and input/result validation through the compiled package. Vite development must include its development overlay module; production must not. The production scan covers JavaScript and source maps, and the fixture emits a PNG asset to ensure binary outputs are excluded from text decoding.

The fixture records build and boundary-check duration as observations, not cross-machine performance claims. The separate synthetic benchmark exercises 1,000 and 10,000 source files. This is not proof of compatibility with every framework configuration, bundler plugin, runtime or deployment target.

## Next.js development watcher

For a root-level App Router, set `paths.apps` to `app` (or `src/app` if that is
where your application lives), and point `paths.domains` at your domain
manifests. Use two terminals at the Boundra workspace root. For example, with
pnpm:

```sh
pnpm dev
pnpm exec boundra watch --min-domains 1
```

Start the second command when you want continuous boundary diagnostics. It
reports scans in the terminal after source, configuration, or manifest changes.
Stop the watcher with Ctrl+C. Keep `next build` and `next start` as your
production commands.

Verified using the published Boundra 0.9.0 package with Next.js 16.4.6 and
Turbopack. The App Router page and API route loaded during development. A
client-to-server import produced BR-001, and removing it cleared the report.
After stopping the watcher, the production build and server served both routes.
See the [Next.js CLI reference](https://nextjs.org/docs/app/api-reference/cli/next)
for framework commands.
