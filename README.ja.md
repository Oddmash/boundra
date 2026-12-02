<div align="center">

<img src="docs/assets/boundra-mark.svg" alt="Boundra" width="104" />

# Boundra

**TypeScript のドメイン境界を守ろう。**

[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[公式サイト](https://oddmash.github.io/boundra/ja/) · [ドキュメント](https://oddmash.github.io/boundra/docs/ja/) · [npm](https://www.npmjs.com/package/boundra) · [GitHub ドキュメント](docs/readme.md) · [AI 向けドキュメント](https://oddmash.github.io/boundra/llms.txt)

[![npm](https://img.shields.io/npm/v/boundra?color=ea580c)](https://www.npmjs.com/package/boundra) [![CI](https://github.com/Oddmash/boundra/actions/workflows/boundra.yml/badge.svg)](https://github.com/Oddmash/boundra/actions/workflows/boundra.yml) [![License](https://img.shields.io/badge/license-MIT-ea580c)](LICENSE)

</div>

Boundra は TypeScript コードベースの構造を検査します。Rust 製の CLI は、クライアント、サーバー、ドメインの境界を越えるインポートを検出します。TypeScript のランタイムはクエリ、ミューテーション、ルートの入出力をスキーマで検証します。

例えば、請求ドメインが注文データを必要とする場合は、注文ドメインへの依存を宣言し、その公開 API を使います。Boundra は注文ドメインの内部ファイルを直接参照するインポートを報告します。開発時とプルリクエストで同じルールを検査できます。

[![ソースの import と境界チェッカー、拒否または許可される経路を示す Boundra の境界チェックの可視化](docs/assets/boundra-preview.png)](https://oddmash.github.io/boundra/ja/)

*境界チェックを説明するための可視化です。ブラウザ内でネイティブ CLI は実行されません。*

## はじめに

- [クイックスタート](docs/ja/quickstart.md)では、インストールから最初の境界チェックまでを説明します。
- [ユーザーガイド](docs/ja/user-guide.md)では、既存のワークスペースへの導入、CI での検査範囲の確認、依存関係の適用前レビューを説明します。
- [注文と請求の例](examples/order-billing)では、ドメインマニフェストとスキーマに基づく契約を確認できます。[日本語ドキュメント一覧](docs/ja/readme.md)。

## エディターとリリース

[VS Code Marketplace のプレリリース](https://marketplace.visualstudio.com/items?itemName=oddmash.boundra-vscode)は、ファイル保存時にワークスペース内の CLI から診断を表示します。[エディターの設定](editors/vscode/README.md)と、別途評価中の [LSP プレビュー](editors/lsp/README.md)を参照してください。

[v0.13.0](docs/releases/v0-13-0.md) では、確認済みの依存関係の宣言をまとめて適用できます。通常の計画表示は読み取り専用です。バージョンごとの差分は[変更履歴](CHANGELOG.md)に記載しています。
