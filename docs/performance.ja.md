# 境界検査の性能

## 増分検査の実験 (2026-11-25)

`cargo test --release -p boundra-cli --test incremental-experiment -- --nocapture` でソース、ファイル追加・削除、エイリアス、マニフェスト、設定変更後に完全検査との結果・範囲の一致を確認します。1,000 ファイル、二つのドメインの合成環境で一貫した性能向上が確認できなかったため、キャッシュはテスト専用のままです。実際のワークスペースとメモリへの影響を評価してから導入します。

Boundra の性能に関する主張は、小さなサンプルでの非公式な観察ではなく、再現可能な合成ワークスペースを使用しています。

## 実行方法

```bash
cargo build --release -p boundra-cli
pnpm benchmark:boundaries
pnpm benchmark:boundaries:large
node scripts/benchmark-boundaries.mjs --files 50000 --domains 100 --iterations 5
node scripts/benchmark-boundaries.mjs --files 100000 --domains 100 --iterations 5
```

既定の単一ドメインは従来のアプリ中心の負荷を維持します。`--domains` を2以上にすると、宣言済みドメイン間依存を持つアプリと共有層にモジュールを分散します。`--files` は生成モジュール数で、各ドメインに公開ファイルが1つ追加されます。走査範囲の不一致、異常終了、診断を検出した場合は失敗とし、生成時間は計測に含めません。

報告される値：

- 初回実行の実時間（`cold_ms`）
- 2回目以降の実時間の中央値（`warm_median_ms`、偶数標本では中央2値の平均）
- 個別の計測値（`samples_ms`）、ドメイン数と実際の走査ファイル数
- `/usr/bin/time` が提供する場合の観測された最大常駐メモリサイズ（`max_rss_mb`）
- オペレーティングシステム、アーキテクチャ、Node バージョン、ファイル数、反復回数

## 回帰検出ゲート

CI は意図的に余裕のある上限を使用し、1,000ファイルのスモークベンチマークを実行します。このゲートは通常のランナーのばらつきではなく、重大な性能劣化を検出することが目的です。リリースの判断には、同じ環境で繰り返し測定した結果を比較してください。

## 現在のベースライン

2026-07-03 に取得したローカル基準値（`darwin-arm64`、Node 24.14.0）：

| ファイル数 | コールド | ウォーム中央値 | 最大 RSS |
| ---: | ---: | ---: | ---: |
| 1,000 | 20.74 ms | 18.92 ms | 2.55 MB |
| 10,000 | 163.32 ms | 164.20 ms | サンドボックス内では取得不可 |

各リリース候補でベンチマークを再実行し、重要な結果の変化を対応するリリースノートに記録してください。異なるハードウェアの結果を同等のものとして比較しないでください。Linux CI は `/usr/bin/time` を通じて最大 RSS を報告します。

リソース使用量を取得できない環境では `--no-rss` を指定し、`/usr/bin/time` を使わずに実時間のみを測定できます。RSS は null となり、メモリ回帰比較には使用しないでください。

走査ごとに ignore パターンの境界文字列を事前計算します。`cargo test --release -p boundra-parser compare_ignore_matcher_performance -- --ignored --nocapture` でマッチャー単体、`BOUNDRA_PROFILE_FILES=10000 cargo test --release -p boundra-cli --test analysis-profile -- --ignored --nocapture` でロード、走査、規則評価を測定します。ローカル darwin-arm64 の100ドメイン・10,000モジュールの合成環境では、ウォーム走査の中央値は416.28msから378.47msへ変化しました。別の100,000パスの比較では、両方式で同じパス正規化を行いました。マッチング時間の中央値は従来方式が152.5ms、事前コンパイル方式が31.6msで、除外判定はすべて一致しました。探索的な測定で、全体性能や RSS を保証しません。
