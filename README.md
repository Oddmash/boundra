<div align="center">

<img src="docs/assets/boundra-mark.svg" alt="Boundra" width="104" />

# Boundra

**Keep TypeScript domain boundaries intact.**

[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[Website](https://oddmash.github.io/boundra/) · [Documentation](https://oddmash.github.io/boundra/docs/) · [npm](https://www.npmjs.com/package/boundra) · [GitHub docs](docs/readme.md) · [AI-readable documentation](https://oddmash.github.io/boundra/llms.txt)

[![npm](https://img.shields.io/npm/v/boundra?color=ea580c)](https://www.npmjs.com/package/boundra) [![CI](https://github.com/Oddmash/boundra/actions/workflows/boundra.yml/badge.svg)](https://github.com/Oddmash/boundra/actions/workflows/boundra.yml) [![License](https://img.shields.io/badge/license-MIT-ea580c)](LICENSE)

</div>

Boundra checks how a TypeScript codebase is organized. Its Rust CLI catches imports that cross client, server, or domain boundaries. Its TypeScript runtime validates the inputs and results of queries, mutations, and routes against schemas.

For example, a billing domain that needs order data declares the dependency and imports from order's public API. Boundra reports imports that reach into order's internals. Teams can run the same check in development and on pull requests.

[![Boundra boundary-check visualization showing a source import, a boundary inspector, and blocked or allowed routes](docs/assets/boundra-preview.png)](https://oddmash.github.io/boundra/)

*Illustrative boundary-check visualization. The browser does not execute the native CLI.*

## Get started

- [Quickstart](docs/en/quickstart.md) takes you from installation to your first boundary check.
- [User guide](docs/en/user-guide.md) covers adoption in an existing workspace, coverage checks in CI, and reviewing a dependency plan before applying it.
- [Order and billing example](examples/order-billing) shows domain manifests and schema-backed contracts together. [Browse all English documentation](docs/en/readme.md).

## Editor and release

The [VS Code Marketplace pre-release](https://marketplace.visualstudio.com/items?itemName=oddmash.boundra-vscode) shows diagnostics from your workspace-local CLI as you save. See [editor setup](editors/vscode/README.md) and the [LSP preview](editors/lsp/README.md) for the separate language-server evaluation.

The [v0.13.0 release](docs/releases/v0-13-0.md) adds explicit batch application of reviewed dependency declarations. The plan stays read-only by default. Follow version changes in the [changelog](CHANGELOG.md).
