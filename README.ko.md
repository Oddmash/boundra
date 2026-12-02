<div align="center">

<img src="docs/assets/boundra-mark.svg" alt="Boundra" width="104" />

# Boundra

**TypeScript의 도메인 경계를 지켜내세요.**

[English](README.md) · [한국어](README.ko.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[공식 웹사이트](https://oddmash.github.io/boundra/ko/) · [문서](https://oddmash.github.io/boundra/docs/ko/) · [npm](https://www.npmjs.com/package/boundra) · [GitHub 문서](docs/readme.md) · [AI용 문서](https://oddmash.github.io/boundra/llms.txt)

[![npm](https://img.shields.io/npm/v/boundra?color=ea580c)](https://www.npmjs.com/package/boundra) [![CI](https://github.com/Oddmash/boundra/actions/workflows/boundra.yml/badge.svg)](https://github.com/Oddmash/boundra/actions/workflows/boundra.yml) [![License](https://img.shields.io/badge/license-MIT-ea580c)](LICENSE)

</div>

Boundra는 TypeScript 코드베이스의 구조를 검사합니다. Rust CLI는 클라이언트, 서버, 도메인 경계를 넘어가는 import를 찾습니다. TypeScript 런타임은 쿼리, 뮤테이션, 라우트의 입력과 결과를 스키마로 검증합니다.

예를 들어 청구 도메인이 주문 데이터가 필요하다면, 주문 도메인에 대한 의존성을 선언하고 공개 API를 사용합니다. Boundra는 주문 도메인의 내부 파일을 직접 가져오는 import를 찾아냅니다. 개발 중에도, PR을 병합하기 전에도 같은 규칙을 검사할 수 있습니다.

[![소스 import와 경계 검사기, 차단 또는 허용 흐름을 보여주는 Boundra 경계 검사 시각화](docs/assets/boundra-preview.png)](https://oddmash.github.io/boundra/ko/)

*경계 검사 규칙을 설명하는 시각화입니다. 브라우저에서 네이티브 CLI를 실행하지 않습니다.*

## 시작하기

- [빠른 시작](docs/ko/quickstart.md)에서 설치하고 첫 경계 검사를 실행해 보세요.
- [사용 가이드](docs/ko/user-guide.md)에서 기존 프로젝트에 적용하는 방법, CI에서 검사 범위를 확인하는 방법, 의존성 변경을 적용하기 전 검토하는 방법을 다룹니다.
- [주문과 청구 예제](examples/order-billing)에서는 도메인 매니페스트와 스키마 기반 계약을 함께 볼 수 있습니다. [한국어 문서 전체 보기](docs/ko/readme.md).

## 편집기와 릴리스

[VS Code Marketplace 프리릴리스](https://marketplace.visualstudio.com/items?itemName=oddmash.boundra-vscode)는 저장할 때 작업공간에 설치된 CLI로 진단을 표시합니다. [편집기 설정](editors/vscode/README.md)과 별도의 [LSP 미리보기](editors/lsp/README.md)를 참고하세요.

[v0.13.0](docs/releases/v0-13-0.md)부터 검토를 마친 의존성 선언을 한 번에 적용할 수 있습니다. 계획을 조회하는 기본 명령은 읽기 전용입니다. 버전별 변경은 [변경 이력](CHANGELOG.md)에서 확인할 수 있습니다.
