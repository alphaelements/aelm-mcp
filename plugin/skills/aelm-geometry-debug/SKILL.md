---
name: aelm-geometry-debug
description: Use `aelm analyze geometry` to machine-check rendering/interactive invariants in the aelm repo (~/pro/aelm) instead of eyeballing SVG/PNG output. Covers when to run it (pre-confirmation basic-invariants self-check, tester APPROVE-gate zero-Finding check, --raw interference deep-dive), which flags to use, how to read GeometryReport JSON, and how it relates to verify-visual.sh / gate.sh. For aelm repo development agents (aelm-implementer, aelm-adversarial-tester) and human developers only — NOT for the aelm-mcp-side tool-facing skill (separate repo, separate audience, see below).
version: 1.0.0
user-invocable: true
---

# aelm analyze geometry — Usage Skill

## 概要

Aelm の描画・当たり判定ジオメトリを **人間が画像を目で見る代わりに構造化 JSON として
取得し、自動チェック（Findings）にかける** ための CLI サブコマンド
(`aelm analyze geometry`) の使い方スキル。`.claude/checklists/basic-invariants.md` の
各項目を手作業で目視確認する代わりに、いつ・どのフラグでこのコマンドを叩くべきかを
定型化する。

詳細仕様: `wiki/Specification/BD-Render-Debug.md`（§5 要求機能、§6 データモデル、§12.3
がこのスキル自身の申し送り元）。

**このスキルは aelm 本体リポジトリ（`~/pro/aelm`）専用**。`aelm-mcp` リポ側に別途、
AI ユーザー（MCP クライアント）向けの同種スキルが新設される予定（BD-Render-Debug
§12.1）が、それとは **対象読者もリポジトリも別物**。混同・重複させないこと:

| | このスキル (`aelm-geometry-debug`) | `aelm-mcp` 側スキル（別リポ、未着手） |
|---|---|---|
| 対象読者 | このリポの開発エージェント（`aelm-implementer`/`aelm-adversarial-tester`）・人間開発者 | MCP 経由で回路図を書く AI ユーザー |
| 呼び出し方 | ローカル `aelm` バイナリを直接 CLI 実行 | `aelm-mcp` の新規ツール（`validate` 同様の薄いラップ）経由 |
| リポジトリ | `~/pro/aelm`（本リポ） | `~/pro/aelm-mcp`（別リポ、本セッション時点で未 checkout） |

## いつ使うか（トリガーフレーズ）

以下のような場面・発言でこのスキルを起動する:

- 「描画/インタラクティブの変更をユーザーに確認依頼する前に基本不変条件を自分で確認して」
  「basic-invariants チェックして」「グリッド揃ってるか確認して」
- 「テスターの APPROVE 判定前に Finding ゼロ件を確認して」「geometry findings 出して」
- 「このラベルとワイヤが重なってないか調べて」「干渉を詳しく見たい」「座標を生で見たい」
- `.claude/checklists/basic-invariants.md` の項目を実際にチェックしようとしている場面
  （同ファイルの「自動化済み」注記が参照する `--check <id>` はこのスキルの範囲）

### 3つの典型シナリオ

1. **開発時の pre-confirmation self-check**（CLAUDE.md「Adversarial Verification」の
   「ユーザー確認前に basic-invariants.md を自分で確認する」ルールに対応）
   — 描画/インタラクティブ変更後、ユーザーに見せる前に全チェッカーを走らせて
   Finding が出ないか確認する。
2. **テスター（`aelm-adversarial-tester`）の APPROVE ゲート** — 4 エージェントパイプライン
   の最終ゲートとして、対象ファイル群に Finding がゼロ件であることを確認してから
   APPROVE を出す（`warning` 以上のデフォルト閾値で確認、必要なら `--severity error` で
   致命的なものだけに絞る）。
3. **`--raw` での干渉調査 deep-dive** — Finding のメッセージだけでは座標の全体像が
   掴めない場合、`--raw` で shapes/texts/pins の生ジオメトリを取得して手動で突き合わせる。

## 使い方

### 前提: ビルド

```bash
source scripts/dev-env.sh
cargo build -p aelm-cli   # デバッグビルドで十分。release は不要
```

バイナリは `$CARGO_TARGET_DIR/debug/aelm`（`dev-env.sh` が `CARGO_TARGET_DIR` を
per-worktree に設定する）。

### 基本形

```bash
aelm analyze geometry <file.aelm> --json --findings-only
```

- `--json`: MCP/自動処理向けの `{ success, data, diagnostics }` エンベロープで出力する。
  人間が読む場合は `--json` を省略すると `Geometry report for <file> — N interactive
  item(s), M finding(s)` の1行サマリのみが出る（詳細は出ない — 詳細を見るときは必ず
  `--json` を付ける）。
- `--findings-only`: レスポンスから `interactive_items` を落として Finding だけの
  軽量ペイロードにする。Finding 件数を見るだけのシナリオ（1, 2）はこれで十分。

### フラグの使い分け

| シナリオ | フラグ |
|---|---|
| pre-confirmation の全項目チェック | `--json --findings-only`（`--check` 省略 = 全チェッカー実行） |
| テスター APPROVE ゲート（Finding ゼロ件確認） | `--json --findings-only`（必要なら `--severity error` で致命的のみに絞る） |
| 特定不変条件だけピンポイント確認 | `--check grid-alignment`（カンマ区切りで複数指定可。`.claude/checklists/basic-invariants.md` の「自動化済み」注記が対応する `check_id` を明記している） |
| 重大度で足切り | `--severity <hint\|info\|warning\|error>`（デフォルト `warning`。`hint` は `info` 未満） |
| 干渉の生座標を深掘り | `--raw`（`raw.shapes`/`raw.texts`/`raw.pins` が追加される。デフォルトでは省略されるオプトイン項目） |
| 特定モジュールだけ見たい（階層設計） | `-m <MODULE>`（省略時は最初のモジュール） |
| stdin からのスニペット確認 | `--stdin` |

**重要**: `--check <id>` を使う場合の `check_id` 一覧は現在 7 種
（`grid-alignment`, `bbox-consistency`, `place-centre-consistency`, `text-interference`,
`line-interference`, `hit-test-padding`, `drc-geometry-crossref`）。それぞれが
`.claude/checklists/basic-invariants.md` の対応項目に「自動化済み」として注記されている
— 新しいチェッカーが増えたら両方を同期して更新する。

### 実行例

```bash
# 全チェッカーを走らせて Finding 件数だけ見る（シナリオ1・2の基本形）
aelm analyze geometry examples/hello.aelm --json --findings-only

# grid-alignment だけをピンポイントで確認
aelm analyze geometry examples/hello.aelm --json --findings-only --check grid-alignment

# 致命的な Finding だけに絞る（テスター APPROVE ゲートの厳格版）
aelm analyze geometry examples/hello.aelm --json --findings-only --severity error

# 生ジオメトリまで含めて干渉を深掘り
aelm analyze geometry examples/hello.aelm --json --raw

# 階層設計で特定モジュールだけ
aelm analyze geometry examples/hierarchy_test.aelm --json --findings-only -m MainBoard
```

## JSON 出力の読み方（`GeometryReport`）

`--json` を付けると次の形の `data` が返る（BD-Render-Debug §6）:

```jsonc
{
  "success": true,
  "data": {
    "source": "hello.aelm",
    "raw": { "shapes": [...], "texts": [...], "pins": [...] },  // --raw 指定時のみ存在
    "interactive_items": [ /* InteractiveItem[] — --findings-only 指定時は空配列 */ ],
    "findings": [
      {
        "check_id": "grid-alignment",
        "severity": "Warning",       // Hint|Info|Warning|Error
        "confidence": "measured",    // 計測値に基づく判定か推定か
        "message": "pin tip at (36.8300, 0.0000) is 0.3100mm off the x-grid (half-pitch 1.27mm)",
        "involved": [
          { "owner_id": "R1", "bbox": { "min": {...}, "max": {...} } }
        ]
      }
    ]
  },
  "diagnostics": []
}
```

- **`findings` が空配列 = Finding ゼロ件**。テスター APPROVE ゲートで確認すべきは
  この配列の長さ（`jq '.data.findings | length'` 等）。t33（2026-07）で
  `line-interference`/`text-interference`/`drc-geometry-crossref`/`grid-alignment` の
  誤検知（親子関係の除外漏れ・自己ラベル誤検知・DRC 出力の二重報告・pin tip の
  half-grid 不許容）を修正済み — 正しい回路なら実際にゼロ件になり、このゲートが
  機能する（修正前は corpus 全体で 2,950 件の誤検知が「ゼロ件 = APPROVE」を
  事実上不可能にしていた）。`bbox-consistency` は別タスク(t26)対象で未修正。
- **注意: 終了コードは Finding の有無を反映しない。** Finding が 100 件あっても
  正常終了（exit 0）する。ファイル未検出やパースエラーなど、コマンド自体が失敗した
  場合のみ非ゼロ終了する。「exit code 0 だから Finding もゼロ」と誤読しないこと。
- `involved[].bbox` が Finding の根拠になった座標。`--raw` の生データと突き合わせて
  深掘りする際のアンカーになる。
- `interactive_items` は hit-test/インタラクティブ機能の bbox・capability 一覧
  （`--findings-only` を付けない場合のみ入る）。

## verify-visual.sh / gate.sh との使い分け

3つのツールは役割が違う。混同しない:

| ツール | 何をするか | いつ使うか |
|---|---|---|
| **`aelm analyze geometry`**（本スキル） | 構造化ジオメトリ + 自動 Findings を JSON で出す | 座標・干渉・hit-test の**機械的不変条件**をピンポイントで確認したいとき |
| **`scripts/verify-visual.sh <file> [--geometry]`** | 実パイプラインで PNG/SVG + `pipeline.json` を生成。`--geometry` 併用で `geometry-findings.json` も同時出力 | **視覚的な最終確認**込みで一括検証したいとき（Findings も同時に欲しければ `--geometry` を付ける） |
| **`scripts/gate.sh [--quick]`** | fmt + clippy + 全 Rust テスト（golden 含む） | コミット前の**コード品質ゲート**。ジオメトリ Finding のチェックはここに含まれない — 別途 `aelm analyze geometry` または `verify-visual.sh --geometry` を実行する必要がある |

**実務上の関係**: `verify-visual.sh --geometry` は内部で
`aelm analyze geometry --findings-only --json` を呼び出しているだけの薄いラッパー
（`scripts/verify-visual.sh` 参照）。PNG/SVG の目視確認も同時に欲しい場合は
`verify-visual.sh --geometry` で一括、Finding だけ素早く見たい／`--check`/`--raw`
などのフラグを個別に使いたい場合は `aelm analyze geometry` を直接叩く。

## やってはいけない

- Finding 件数の確認を怠って「gate.sh が green だったから OK」と判断する
  （`gate.sh` はジオメトリ Finding を見ない — CLAUDE.md
  「gate pass だけで done と言うな」の一形態）。
- 終了コードだけで Finding の有無を判断する（前述のとおり Finding があっても exit 0）。
- `aelm-mcp` 側のスキル（未着手、別リポ）とこのスキルを混同する・内容を重複させる。
  本リポで完結する CLI 直接実行の話のみをここに書く。

## 関連

- 仕様: `wiki/Specification/BD-Render-Debug.md`
- チェックリスト: `.claude/checklists/basic-invariants.md`（各項目の「自動化済み」注記が
  対応する `--check <id>` を明記）
- ラッパースクリプト: `scripts/verify-visual.sh`（`--geometry` オプション）

## MCP tool-call examples

MCP クライアントから `analyze_geometry` ツールを呼ぶ場合の引数例。`source` は
`# aelm-version:` ヘッダを含む完全なパース可能ドキュメントでなければならない。

### Example 1: basic report

```json
{
  "tool": "analyze_geometry",
  "arguments": {
    "source": "# aelm-version: 0.7.4\npart Resistor {\n    pins {\n        a: passive @1\n        b: passive @2\n    }\n    symbol: resistor\n}\nmodule Demo {\n    instances {\n        R1: Resistor place: (0, 0)\n    }\n}\n"
  }
}
```

### Example 2: findings only

```json
{
  "tool": "analyze_geometry",
  "arguments": {
    "source": "# aelm-version: 0.7.4\npart Resistor {\n    pins {\n        a: passive @1\n        b: passive @2\n    }\n    symbol: resistor\n}\nmodule Demo {\n    instances {\n        R1: Resistor place: (0, 0)\n        R2: Resistor place: (1, 0)\n    }\n    connections {\n        R1.b -> R2.a\n    }\n}\n",
    "findings_only": true
  }
}
```
