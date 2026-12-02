<div align="center">

<img src="docs/assets/boundra-mark.svg" alt="Boundra" width="104" />

# Boundra

**守住 TypeScript 的领域边界。**

[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[官方网站](https://oddmash.github.io/boundra/zh-cn/) · [文档](https://oddmash.github.io/boundra/docs/zh-cn/) · [npm](https://www.npmjs.com/package/boundra) · [GitHub 文档](docs/readme.md) · [AI 可读文档](https://oddmash.github.io/boundra/llms.txt)

[![npm](https://img.shields.io/npm/v/boundra?color=ea580c)](https://www.npmjs.com/package/boundra) [![CI](https://github.com/Oddmash/boundra/actions/workflows/boundra.yml/badge.svg)](https://github.com/Oddmash/boundra/actions/workflows/boundra.yml) [![License](https://img.shields.io/badge/license-MIT-ea580c)](LICENSE)

</div>

Boundra 检查 TypeScript 代码库的结构。Rust CLI 会发现跨越客户端、服务端或领域边界的导入。TypeScript 运行时使用模式验证查询、变更和路由的输入与结果。

例如，账单领域需要订单数据时，先声明对订单领域的依赖，再使用其公开 API。Boundra 会报告直接导入订单领域内部文件的情况。开发时和合并拉取请求前都可以执行同样的检查。

[![展示源代码 import、边界检查器以及阻止或允许路径的 Boundra 边界检查可视化](docs/assets/boundra-preview.png)](https://oddmash.github.io/boundra/zh-cn/)

*用于说明边界检查规则的可视化演示。浏览器不会执行原生 CLI。*

## 开始使用

- [快速开始](docs/zh-cn/quickstart.md)介绍安装及第一次边界检查。
- [用户指南](docs/zh-cn/user-guide.md)介绍如何在已有工作区采用 Boundra、在 CI 确认扫描覆盖，以及在应用前审查依赖计划。
- [订单与账单示例](examples/order-billing)展示领域清单和基于模式的契约。[浏览全部简体中文文档](docs/zh-cn/readme.md)。

## 编辑器与发布

[VS Code Marketplace 预发行版](https://marketplace.visualstudio.com/items?itemName=oddmash.boundra-vscode)在保存文件时通过工作区内的 CLI 显示诊断。请参阅[编辑器设置](editors/vscode/README.md)和单独评估中的 [LSP 预览](editors/lsp/README.md)。

[v0.13.0](docs/releases/v0-13-0.md)支持批量应用已审查的依赖声明。默认的计划命令保持只读。各版本的改动请参阅[变更记录](CHANGELOG.md)。
