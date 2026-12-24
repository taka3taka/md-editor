# MD Viewer

WindowsとmacOS（Appleシリコン）向けのMarkdownエディタです。[Bokuchi](https://github.com/Bokuchi-Editor/bokuchi) 1.2.1（MIT License）を基にしています。Tauri v2、React、TypeScript、Rustで作られています。

## できること

- タブで複数のファイルを開く。次回の起動時に同じタブを復元する
- Monacoエディタとプレビューの分割表示、書式ツールバー
- フォルダを開いてファイルツリーから選ぶ、見出しのアウトライン
- 開いているすべてのタブを横断して検索する（置換はファイルごと）
- Mermaid、数式（KaTeX）、相対パスの画像の表示
- HTMLとPDFへの書き出し

PlantUMLとMarpは、設定で有効にすると使えます。

## 文書

- [使い方](docs/USER_GUIDE.md)
- [開発](docs/DEVELOPMENT.md)
- [GitHubでのビルド（Windows、macOS Appleシリコン）](docs/BUILD.md)
- [変更履歴](CHANGELOG.md)

## インストール

ビルドでできる `MD Viewer_1.0.0_x64-setup.exe` を実行します。現在のユーザーにインストールされ、`.md` と `.markdown` が関連付けられます。署名がないため、SmartScreenの警告が出る場合は「詳細情報」から「実行」を選びます。

## 使い方

| したいこと | 操作 |
|---|---|
| ファイルを開く | `Ctrl+O` |
| フォルダを開く | 右上のフォルダのアイコン、または「…」メニューの「フォルダを開く」 |
| 保存する | `Ctrl+S` |
| 全タブを検索する | 検索欄を開き、「すべてのタブを検索」にチェックする |

**自動保存は初期設定でオンです。** 編集や置換の結果は、`Ctrl+S`を押さなくてもファイルに書き込まれます。変えるには設定で自動保存をオフにします。

## 注意

- 相対パスの画像は、ユーザーフォルダ（`C:\Users\<名前>`）の下にあるものが表示されます。
- 自動更新はありません。新しいインストーラを実行して上書きします。

## 開発

必要なものは、Node.js、Rust、Visual Studio Build Tools（C++によるデスクトップ開発）、WebView2です。

```powershell
npm ci
```

```powershell
npx tauri dev
```

```powershell
npx tauri build
```

インストーラは `src-tauri/target/release/bundle/nsis/` にできます。

テストは次のコマンドで実行します。`vitest.win.config.ts`は、Windowsで`EMFILE`（開いたファイルが多すぎる）になるのを避ける設定です。

```powershell
npx vitest run -c vitest.win.config.ts --testTimeout=30000
```

## Bokuchiとの違い

[NOTICE.md](NOTICE.md) にまとめています。

## ライセンス

[MIT License](LICENSE)。Bokuchiの著作権表示と条文を含みます。
