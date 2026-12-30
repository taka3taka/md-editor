# NOTICE

MD-E は Bokuchi 1.2.1（https://github.com/Bokuchi-Editor/bokuchi）を基に改変したものです。
Bokuchi は MIT License です。著作権表示と条文は LICENSE（インストール先では LICENSE-Bokuchi.txt）を参照してください。

## 本家からの変更点
- アプリ名、識別子、アイコン
- 自動更新を無効化
- GitHubスターの依頼、記念ダイアログ、What's New の自動表示を停止
- 関連付けは .md / .markdown のみ
- テキストファイル全般の編集と、HTMLのプレビューを追加
- ターミナルを追加（xterm.js、portable-pty。いずれもMITライセンス）
- Claude Code、Codex、Gemini（Antigravity CLI）用のターミナルを追加。会話の一覧を読むためにrusqlite（MITライセンス）、圧縮された会話を読むためにzstd（BSD 3条項ライセンス）を使用
- 名前、人格、記憶を持つボットを追加（macOS）。フォルダの読み書きにrustix（Apache-2.0、MITほか）を使用
- フォルダのパネルに、名前の絞り込みと、ファイルの中身の検索を追加。文字の表し方をそろえるためにunicode-normalization（MITまたはApache-2.0）を使用
- パスを入れてファイルを開くアドレスバーを追加
- Shift_JISの読み書きを追加。UTF-8でもShift_JISでもないファイルは開かない
- Windows のパスで相対画像が表示されない不具合を修正
- 初期設定を日本語表示、Mermaid 有効に変更
- テーマ「Navy」（濃紺の帯、薄い灰色の選択中タブ）を追加
- テーマ「Clear Dark」（macOSのターミナルの同名のプロファイルの配色。組み込みのターミナルも同じ色になる）を追加し、最初のテーマにする
- プレビューの文字と行間を小さくする
- ヘッダーとタブを低くし、ボタンのアイコンを変更。集中モード(臨)のボタンを削除
- ファイル選択をキャンセルすると読み込み失敗と表示される不具合を修正
