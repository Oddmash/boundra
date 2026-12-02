<a id="boundary-performance"></a>

# 경계 검사 성능

## 증분 검사 실험 (2026-11-25)

`cargo test --release -p boundra-cli --test incremental-experiment -- --nocapture`로 소스 수정, 추가/삭제, 별칭·매니페스트·설정 변경 후 전체 검사와 결과 및 검사 범위를 비교합니다. 1,000개 파일, 두 도메인 합성 환경에서 일관된 성능 향상이 확인되지 않아 캐시는 테스트 전용으로 유지합니다. 실제 워크스페이스와 메모리 영향 검증 후 도입 여부를 결정합니다.

Boundra 성능 주장은 소규모 예제의 비공식 관찰이 아닌 재현 가능한 합성 워크스페이스를 사용합니다.

<a id="run"></a>

## 실행

```bash
cargo build --release -p boundra-cli
pnpm benchmark:boundaries
pnpm benchmark:boundaries:large
node scripts/benchmark-boundaries.mjs --files 50000 --domains 100 --iterations 5
node scripts/benchmark-boundaries.mjs --files 100000 --domains 100 --iterations 5
```

기본 단일 도메인 워크로드는 기존 앱 기반 검사를 유지합니다. `--domains`를 2 이상으로 설정하면 선언된 도메인 간 의존성을 가진 앱 및 shared 계층에 모듈을 분배합니다. `--files`는 생성 모듈 수이며 도메인별 공개 파일 하나가 추가됩니다. 검사 범위 불일치, 비정상 종료, 진단 발생은 실패 처리합니다. 모듈 생성 시간은 측정에서 제외합니다.

보고되는 값:

- 최초 실행 경과 시간(`cold_ms`)
- 후속 실행 경과 시간 중앙값(`warm_median_ms`, 표본 수가 짝수인 경우 가운데 두 값의 평균)
- 개별 측정값(`samples_ms`), 도메인 수와 실제 스캔 파일 수
- `/usr/bin/time`에서 제공하는 경우 관찰된 최대 상주 메모리 크기(`max_rss_mb`)
- 운영체제, 아키텍처, Node 버전, 파일 수 및 반복 횟수

<a id="regression-gate"></a>

## 회귀 검증

CI는 의도적으로 넓게 설정된 상한을 적용하여 1,000개 파일의 스모크 벤치마크를 실행합니다. 이 검증은 러너의 일반적인 편차가 아니라 치명적인 성능 회귀를 감지하기 위한 것입니다. 릴리스 결정에는 동일한 환경에서 여러 차례 실행한 결과를 비교해야 합니다.

<a id="current-baseline"></a>

## 현재 기준값

2026-07-03에 수집한 로컬 기준값(`darwin-arm64`, Node 24.14.0):

| 파일 수 | 최초 실행 | 후속 실행 중앙값 | 최대 RSS |
| ---: | ---: | ---: | ---: |
| 1,000 | 20.74 ms | 18.92 ms | 2.55 MB |
| 10,000 | 163.32 ms | 164.20 ms | 샌드박스에서 측정 불가 |

각 릴리스 후보에서 벤치마크를 다시 실행하고 실질적으로 달라진 결과를 해당 릴리스 노트에 기록하세요. 하드웨어가 서로 다른 결과를 동등한 조건의 결과처럼 비교하지 마세요. Linux CI는 `/usr/bin/time`을 통해 최대 RSS를 보고합니다.

리소스 사용량을 읽을 수 없는 환경에서는 `--no-rss`로 `/usr/bin/time`을 호출하지 않고 경과 시간만 측정할 수 있습니다. RSS는 null로 표시되며 메모리 회귀 비교에 사용하지 마세요.

스캔당 한 번 ignore 패턴 경계 문자열을 사전 계산합니다. `cargo test --release -p boundra-parser compare_ignore_matcher_performance -- --ignored --nocapture`로 매처 CPU 비용을 비교하고, `BOUNDRA_PROFILE_FILES=10000 cargo test --release -p boundra-cli --test analysis-profile -- --ignored --nocapture`로 로딩·스캔·규칙 평가 시간을 측정합니다. 로컬 darwin-arm64 합성 환경의 100개 도메인·10,000개 모듈에서 후속 스캔 중앙값은 416.28ms에서 378.47ms로 바뀌었습니다. 별도의 100,000개 경로 비교에서는 두 방식에 같은 경로 정규화를 적용했습니다. 매칭 시간 중앙값은 기존 방식이 152.5ms, 사전 컴파일 방식이 31.6ms였으며 무시 여부는 모두 같았습니다. 탐색적 수치이며 전체 성능이나 RSS 보장은 아닙니다.
