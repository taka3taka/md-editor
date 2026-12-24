# GitHubでのビルド

`.github/workflows/build.yml` が次の2種類を作ります。

| 種類 | 実行環境 | 成果物 |
|---|---|---|
| Windows（x64） | windows-latest | `setup.exe` |
| macOS（Appleシリコン） | macos-latest | `.dmg` |

## 手動で実行する

GitHubの「Actions」で「build」を選び、「Run workflow」を押します。コマンドでは次のとおりです。

```bash
gh workflow run build.yml
```

成果物は、実行結果の画面の「Artifacts」から取得します。保存期間は14日です。

## リリースを作る

`src-tauri/tauri.conf.json` の `version` を上げてコミットし、同じ番号のタグをpushします。

```bash
git tag v1.0.0
```

```bash
git push origin v1.0.0
```

2種類のビルドがどちらも成功すると、下書きのリリースが作られます。内容を確認して公開します。

## 注意

- どの成果物も署名していません。macOSはアドホック署名だけで、公証はしていません。
