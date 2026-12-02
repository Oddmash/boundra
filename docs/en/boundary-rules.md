# Boundary Rules

`<discovered-domain-root>` means the parent directory of a recursively
discovered domain manifest. It may be nested below `paths.domains`.

## 1. Rule Set (Hard Constraints)

### BR-001: Client-to-Server Import Ban
- Rule: discovered domain `client/**`에서 같은/다른 discovered domain `server/**` import 금지
- Reason: 배포 경계/실행 환경 분리

### BR-002: Server-to-Client Import Ban
- Rule: discovered domain `server/**`에서 같은/다른 discovered domain `client/**` import 금지
- Reason: 계층 역전 방지

### BR-003: Shared Purity
- Rule: `<discovered-domain-root>/shared/**`는 shared policy가 거부한 capability 의존 금지
- Default denied capabilities: `ui`, `database`, `runtime`
- Default classification preserves the existing React/Next, Prisma, Node runtime,
  `packages/ui`, `packages/db`, `packages/infra`, and app-path behavior
- `checkBoundaries.capabilities`에서 dependency를 capability로 분류하고
  `checkBoundaries.policy.shared.denyCapabilities`에서 거부 정책을 설정한다.
- Allow: capability가 거부되지 않은 pure contract/schema dependency
- Reason: 계약 계층의 순수성을 프로젝트별 stack에 맞게 강제

### BR-004: Cross-Domain Access Policy
- Rule: 도메인 간 직접 내부 경로 import 금지
- Allow: `<other-discovered-domain-root>/shared/public` 또는 명시된 public API만 허용
- Reason: 내부 구현 은닉과 변경 안전성 확보

### BR-005: App-to-Domain Public API Policy
- Rule: `apps/**`에서 `<discovered-domain-root>/**`를 import할 때 해당 도메인의 manifest에 선언된 public API만 허용
- Allow: `<discovered-domain-root>/client/public`, `server/public`, `shared/public` 또는 manifest에 명시된 public API
- Reason: composition root인 앱이 도메인 내부 구현에 결합되는 것을 방지

### BR-006: Declared Domain Dependency Policy
- Rule: 다른 도메인의 public API를 import하려면 대상 도메인이 소스 manifest의 `dependsOn`에 선언되어야 함
- Allow: `dependsOn`에 선언된 도메인의 manifest public API
- Reason: 실제 코드 의존성과 domain graph를 일치시켜 숨은 결합을 방지

### BR-007: Declarative Domain Restrictions

An import resolving to a target domain listed under its source domain in `checkBoundaries.denyDomainDependencies` is prohibited, even if its public API is declared. The default map is empty. Existing BR-001 through BR-006 still apply independently.

### BR-008: Domain-to-application isolation (opt-in)

A discovered domain cannot import a path in the configured application root.
Domain and package roots take precedence when roots overlap. Move reusable logic
into the domain or a workspace package.

### BR-009: Domain implementation-to-test isolation (opt-in)

Domain client, server, shared and MCP files cannot import any discovered domain's
tests layer. Test-to-test and test-to-implementation imports are not restricted
by this rule.

### BR-010: Package-to-domain public API policy (opt-in)

Files in the configured workspace packages root, excluding discovered domain
files, must use the target domain's declared public API.

### BR-011: Transitive domain denials (opt-in)

Reports observed paths of at least two domain hops to targets listed in
`checkBoundaries.denyDomainDependencies`. The diagnostic includes the shortest
path and anchors it to its first source import. See ADR 0020 for scan coverage
and exception behavior.

### BR-012: Domain source layout (opt-in)

Reports scanned domain source files outside a recognized layer, including
files without imports. The supported layers are `client`, `server`, `shared`,
`mcp`, and `tests`. Compact single-layer domain layouts keep their existing
layer inference. For an exception, use the exact workspace-relative file path
and the literal `<file-layout>` as `importPath`. See ADR 0022.

Enable these additive rules through `checkBoundaries.additionalRules`. They
are off by default and cannot disable BR-001 through BR-007. See ADR 0018.
A narrowly scoped exception may be declared in `checkBoundaries.additionalRuleExceptions` with an enabled rule ID, exact source file, exact import specifier and nonempty reason. Hard rules still report independently. See ADR 0019.

## 2. Allow List

- `client -> shared`
- `server -> shared`
- `domain -> other-domain public API`
- `domain -> declared dependency public API`
- `app -> domain public API`

### Compact single-layer layout

If exactly one manifest public API category is non-empty, direct files under
that domain root are analyzed as that category's layer. This is a layout
shortcut only; all existing layer and public API rules still apply. See ADR
0009.

### Nested domain roots

Domain roots are discovered from the configured manifest filename at any depth
below `paths.domains`. BR-001 through BR-006 use the discovered root rather than
assuming `paths.domains/<name>`. Group directories have no boundary identity.
See ADR 0011.

## 3. Violation Output Format

CLI는 위반 시 아래 구조를 제공해야 한다.

```txt
[BOUNDARY_VIOLATION] BR-001
file: domains/order/client/use-order.ts
import: domains/order/server/order-service
line: 12
message: client layer cannot import server layer.
suggestion: move contract/type to shared or call via public API.
```

## 4. Exit Codes

- `0`: 위반 없음
- `1`: 위반 존재
- `2`: 설정/manifest 파싱 오류
- `3`: 내부 실행 오류

## 5. Example Violations

### Example A
- Source: `domains/product/client/list.ts`
- Import: `domains/product/server/repository.ts`
- Result: BR-001

### Example B
- Source: `domains/auth/shared/types.ts`
- Import: `packages/ui/button`
- Result: BR-003

### Example C
- Source: `domains/order/server/checkout.ts`
- Import: `domains/product/server/internal/stock.ts`
- Result: BR-004

### Example D
- Source: `apps/web/src/checkout.ts`
- Import: `domains/order/server/internal/checkout.ts`
- Result: BR-005

### Example E
- Source: `domains/order/server/checkout.ts`
- Import: `domains/billing/server/public.ts`
- Manifest: `order.dependsOn` does not include `billing`
- Result: BR-006
