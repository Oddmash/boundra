# 边界检查性能

## 增量扫描实验 (2026-11-25)

使用 `cargo test --release -p boundra-cli --test incremental-experiment -- --nocapture` 比较源码编辑、文件增删、别名、清单和配置变更后与完整扫描的结果和覆盖范围。在包含 1,000 个文件、两个域的合成工作区中未发现稳定的性能提升，因此缓存仍仅限测试。启用前需要验证真实工作区及内存影响。

Boundra 的性能声明基于可复现的合成工作区，而非对小示例的非正式观察。

## 运行

```bash
cargo build --release -p boundra-cli
pnpm benchmark:boundaries
pnpm benchmark:boundaries:large
node scripts/benchmark-boundaries.mjs --files 50000 --domains 100 --iterations 5
node scripts/benchmark-boundaries.mjs --files 100000 --domains 100 --iterations 5
```

默认单域工作负载保留原有应用扫描。将 `--domains` 设为大于 1 可将模块分布在应用和具有已声明跨域依赖的 shared 层。`--files` 为生成模块数，每个域额外贡献一个公开源文件。扫描覆盖范围不符、非零退出状态或诊断均视为失败。生成文件的时间不计入测量。

报告值：

- 首次运行实际耗时（`cold_ms`）
- 后续运行实际耗时的中位数（`warm_median_ms`，偶数样本取中间两个值的平均）
- 单次测量值（`samples_ms`）、域数量和实际扫描文件数
- 在 `/usr/bin/time` 能提供该信息时，记录观测到的最大常驻内存大小（`max_rss_mb`）
- 操作系统、架构、Node 版本、文件数量和迭代次数

## 回归检查

CI 运行 1,000 文件的冒烟基准测试，并刻意使用较宽松的上限。该检查旨在捕捉灾难性回归，而非正常的 runner 波动。发行决策应比较相同环境下的重复结果。

## 当前基线

2026-07-03 记录的本地基线（`darwin-arm64`、Node 24.14.0）：

| 文件数 | 冷启动 | 热启动中位数 | 峰值 RSS |
| ---: | ---: | ---: | ---: |
| 1,000 | 20.74 ms | 18.92 ms | 2.55 MB |
| 10,000 | 163.32 ms | 164.20 ms | 沙箱中不可用 |

每个候选发行版本应重新运行基准测试，并在对应发行说明中记录存在实质变化的结果。不要将不同硬件的结果视为等价而直接比较。Linux CI 通过 `/usr/bin/time` 报告峰值 RSS。

无法获取资源使用量时，可通过 `--no-rss` 不调用 `/usr/bin/time` 并仅测量实际耗时。RSS 显示为 null，不应用于内存回归比较。

每次扫描预先计算 ignore 模式的边界字符串。运行 `cargo test --release -p boundra-parser compare_ignore_matcher_performance -- --ignored --nocapture` 比较匹配器 CPU 开销，运行 `BOUNDRA_PROFILE_FILES=10000 cargo test --release -p boundra-cli --test analysis-profile -- --ignored --nocapture` 测量项目加载、扫描与规则评估。本地 darwin-arm64 合成环境（100 个域、10,000 个模块）中，后续扫描中位数从 416.28ms 变为 378.47ms。另一项针对 100,000 条路径的比较在两种实现中都包含路径规范化。旧实现的匹配耗时中位数为 152.5ms，预编译实现为 31.6ms，忽略判定完全一致。这些是探索性数据，并非整体性能或 RSS 保证。
