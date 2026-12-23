# 開発

## 必要なもの

- Node.js 22以上
- Rust（stable）
- Windows: Visual Studio Build Tools（C++によるデスクトップ開発）、WebView2
- macOS: Xcode Command Line Tools
- Linux: `libwebkit2gtk-4.1-dev libssl-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev`

## コマンド

| 目的 | コマンド |
|---|---|
| 依存の取得 | `npm ci` |
| 開発起動 | `npx tauri dev` |
| ビルド | `npx tauri build` |
| 型チェック | `npm run type-check` |
| 画面のテスト | `npm run test:unit` |
| 画面のテスト（Windows） | `npx vitest run -c vitest.win.config.ts --testTimeout=30000` |
| Rustのテスト | `npm run test:rust` |

フォルダを移動したあとにRustのビルドが失敗する場合は、`src-tauri` で `cargo clean` を実行します。

## 構成

| 場所 | 内容 |
|---|---|
| `src/` | 画面（React、TypeScript） |
| `src-tauri/src/` | ファイル操作、PDF出力、関連付け（Rust） |
| `src-tauri/tauri.conf.json` | アプリ名、権限、インストーラの設定 |
| `.github/workflows/build.yml` | GitHubでのビルド |

## npm Configuration

`.npmrc` で次の設定をしています。

- `ignore-scripts=true`: 依存パッケージのインストールスクリプトを実行しない
- `min-release-age=3`: 公開から3日未満の版を解決しない（npm 11.10以上で有効）
- `audit=true`: インストール時に脆弱性を確認する
