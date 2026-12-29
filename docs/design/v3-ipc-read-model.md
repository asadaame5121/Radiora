# v3 IPC：保存済みread modelと本文保存のcommand・DTO（#403 feat A、#419 feat B）

状態: 読取り（#403）と本文保存（#419）を実装済み。command名・DTO field・error
kindの正本は本書とする。 前提は[v3決定事項](v3-model-decisions.md)
§1「競合判定の単位・本文版の採用契約」と §5「最初のsliceの実装前判断」、
Loro文書の形は[Legacy Importer対応設計](v3-legacy-import-mapping.md) §3（schema v1案）。

## command

| command名              | 引数`request`（必須）  | 成功時              | 失敗時     |
| ---------------------- | ---------------------- | ------------------- | ---------- |
| `read_saved_workspace` | `{}`                   | `SavedWorkspaceDto` | `ErrorDto` |
| `save_block_body`      | `SaveBlockBodyRequest` | `SavedBodyDto`      | `ErrorDto` |
| `retry_pending_save`   | `{}`                   | `SavedBodyDto`      | `ErrorDto` |
| `reopen_workspace`     | `{}`                   | `ReopenedDto`       | `ErrorDto` |

- 命名は `動詞_対象` の snake_case。Tauriの許可名は `allow-read-saved-workspace`。
  capability（`crates/radiora-desktop/capabilities/main.json`）は main window にこの4
  commandだけを許可する。
- 名前の正本は `crates/radiora-desktop/src/command_names.rs`。build scriptのapp manifest、invoke
  handler、 capabilityの一致をRustのテストで固定する。
- `request` は未知fieldを拒否するobject。引数の欠落・object以外・未知fieldはどれも `invalid_request`
  で返し、 Tauriの文字列errorにしない。入力値はerror messageへ反映しない。
- `read_saved_workspace`が返すのは保存済み（耐久化済み）のread modelだけ。保存中は待たずに
  `busy`、未耐久の変更が残る間は `persist_pending` を返す。無期限に待つqueueは作らない。

## SavedWorkspaceDto（成功時）

JSONのfield名は camelCase。

```json
{
	"generation": 7,
	"topics": [
		{
			"blocks": [
				{
					"id": "<UUIDv7>",
					"parentId": null,
					"depth": 0,
					"kind": "block",
					"body": "…",
					"bodyVersion": "<token>"
				},
				{
					"id": "<UUIDv7>",
					"parentId": "<UUIDv7>",
					"depth": 1,
					"kind": "reference",
					"heading": null,
					"target": { "id": "<UUIDv7>", "state": "live", "body": "…", "bodyVersion": "<token>" }
				}
			]
		}
	]
}
```

| field                         | 意味                                                                                                           |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `generation`                  | read model公開の世代。単調に増え、古い応答が新しい状態を上書きしないための順序。書込みの前提条件にしない       |
| `topics[]`                    | ゴミ箱外のTopicを文書順に並べる                                                                                |
| `topics[].blocks[]`           | 先頭がroot Block。続いてゴミ箱外の子孫をアウトライン順（前順、兄弟は文書順）に並べる                           |
| `id` / `parentId` / `depth`   | 論理ID（UUIDv7）、親の論理ID（rootだけ`null`）、rootからの深さ（root=0）                                       |
| `kind`                        | `"block"`（本文を所有）または `"reference"`（参照項目）                                                        |
| `body` / `bodyVersion`        | `kind="block"`のみ。保存済み本文と、そのBlockの本文版token                                                     |
| `heading`                     | `kind="reference"`のみ。参照項目の固有見出し。無ければ`null`                                                   |
| `target.id`                   | 参照先（代表Block）の論理ID。ゴミ箱内・Missingでも返す                                                         |
| `target.state`                | `"live"`（代表の本文を読取り専用で表示）、`"trashed"`（ゴミ箱内・復元可能）、`"missing"`（完全削除・解決不能） |
| `target.body` / `bodyVersion` | `state="live"`のみ。代表Blockの本文と本文版。参照項目からの編集は代表の本文版で判定する                        |

- ゴミ箱内のBlock（trash markを持つnodeとその子孫）はどのTopicのアウトラインにも出さない。
  ゴミ箱一覧はこのcommandの対象外。
- Svelte
  Flowのnode、画面座標、ELKの結果、Relationの投影は含めない。縦TreeのV2/V3はこの形をTopic単位で再利用する。
- Loro型・TreeID・Petgraph
  index・SQL・内部pathは出さない。payloadのkey集合と内部表現の不在をRustのテストで固定する。

### 本文版token（`bodyVersion`）

- opaqueな文字列。比較は等値だけに使い、UIは中身を解釈しない。
- 実装（`radiora-infra` `workspace/body_version.rs`）: そのBlockのLoroTextに触れたopの集合
  （peerごとの最大op counter）から作るSHA-256 digestの先頭128bit。
  そのBlockの本文を変える操作（編集・Undo/Redo・復元・取込み）で必ず変わり、過去の値へ戻らず、
  他のBlockの操作では変わらない。同じ履歴からは再起動後も同じ値になる。
- workspace全体の版は `generation` としてだけ載せる（#381の競合判定単位）。

### 上限

- 本文・固有見出しは1件あたり UTF-8 で `1048576` bytes（1 MiB）まで。超えるBlockを含む読取りは
  `body_too_large` で失敗し、`blockId` に対象の論理IDを返す。feat Bの本文書込みも同じ上限を使う。
- `generation` は `Number.MAX_SAFE_INTEGER`（2^53−1）以下。超えたら `storage` とする。

## 本文保存（#419）

```json
{
	"requestId": "<UUID>",
	"blockId": "<UUIDv7>",
	"baseBodyVersion": "<token>",
	"body": "…"
}
```

`SavedBodyDto`:

```json
{
	"requestId": "<UUID>",
	"blockId": "<UUIDv7>",
	"bodyVersion": "<token>",
	"generation": 8,
	"replayed": false
}
```

- 成功は、差分とreceiptの耐久化後にだけ返す。read modelは載せず、`read_saved_workspace`で読み直す。
- `baseBodyVersion`はdraftの基にした本文版。現在の本文版と等値でなければ何も変えず`body_conflict`を返す。
  errorに最新の本文は載せない。`generation`は前提条件にしない。
- 同じ`requestId`・同じ内容の再送は、本文版の照合より先にreceiptで認識し、`replayed: true`で返す。
  `bodyVersion`は**その保存の時点**の値で、後の編集では変わらない。同じIDの別内容は`request_reused`。
- `body`はUTF-8で1 MiBまで（超過は`body_too_large`）。`baseBodyVersion`は1〜256 bytes。

### 失敗時の動作

- **自動retry**はdesktop層（`saving.rs`）で行う。耐久化に失敗したら0.5/1/2秒待って同じ要求を送り直し、
  3回とも失敗してから`persist_failed`を返す。coordinatorは同じ要求を認識して耐久化だけを再試行する。
  待機中はwriterのロックを放し、別の書込みと読取りは`persist_pending`で拒否する。
- **`retry_pending_save`**は未耐久の変更の耐久化を1回だけ試みる。応答は、その変更を適用した要求のもの。
  未耐久の変更がなければ`nothing_to_retry`。
- **`reopen_workspace`**は、未耐久の変更がある・`recovery_required`・workspaceを開けていない場合に、
  メモリ上の文書を捨ててSQLiteから開き直す（`{ "reopened": true }`）。それ以外は何もせず`false`を返す。
  プロセスの排他は手放さない。失敗したら`workspace_unavailable`で、次の`reopen_workspace`で再試行できる。
  以前開いたDB fileが消えている場合は、空のworkspaceを作らず失敗にする。
- 書込み同士はロックの解放を待つ。待つのは1回の試行の間だけで、retryの待機時間は含まない。

## ErrorDto（失敗時）

```json
{ "kind": "busy", "message": "保存中のため…", "blockId": null }
```

| `kind`                  | 意味・UIの扱い                                                                 |
| ----------------------- | ------------------------------------------------------------------------------ |
| `invalid_request`       | 要求の形式誤り                                                                 |
| `workspace_unavailable` | workspaceを開けない（保存先、別instance、非対応形式、開き直しの失敗）          |
| `busy`                  | 読取りのみ。書込み中で待たずに返したので、保存の完了後に読み直す               |
| `persist_pending`       | 別の未耐久の変更が残る。読取りも書込みも拒否する。何も変更していない           |
| `persist_failed`        | この変更は適用済みだが耐久化できない。`retry_pending_save`か開き直しで解消する |
| `nothing_to_retry`      | 未耐久の変更はない                                                             |
| `recovery_required`     | workspaceを開き直す必要がある                                                  |
| `body_conflict`         | 基の本文版から本文が変わった。最新は読み直して示す                             |
| `block_not_found`       | Blockが存在しない（完全削除を含む）                                            |
| `block_in_trash`        | Block自身か祖先がゴミ箱内。復元後に同じ基の本文版で判定し直せる                |
| `reference_item`        | 参照項目は本文を持たない                                                       |
| `request_reused`        | 同じ`requestId`が別の操作に使われた                                            |
| `body_too_large`        | 本文・固有見出しが上限超過                                                     |
| `storage`               | 読み書きの失敗。原因はlogにだけ残す                                            |

- UIは `kind` で分岐し、`message` は表示用（日本語）。SQL・path・Loroの内部表現を含めない。
- `blockId` は
  `body_conflict`・`block_not_found`・`block_in_trash`・`reference_item`・`body_too_large`
  のときに対象の論理IDを持ち、他は`null`。

## 画面側の構成と状態

| ファイル（`src/v3/`）                                             | 役割                                                                                                                   |
| ----------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `saved_workspace_dto.ts`                                          | 応答・errorのruntime schema。未知field・本文上限・UUIDv7に加え、1 Topicが前順の1本の木であることとIDの一意性も検査する |
| `saved_workspace_port.ts` / `block_body_port.ts`                  | 読取り・書込みのport。拒否は`workspace_command_error.ts`の`WorkspaceCommandError`だけ                                  |
| `block_body_dto.ts`                                               | 書込み応答のruntime schema                                                                                             |
| `tauri_workspace_adapter.ts`                                      | `@tauri-apps/api`をimportする唯一のmodule。両portを実装し、別の要求への応答も拒否する                                  |
| `saved_outline_projection.ts`                                     | DTO→既存Outline Viewの行（`OutlineRowSource`）への純粋変換と、draftの重ね合わせ                                        |
| `saved_outline_controller.svelte.ts`                              | 読取り・選択・折りたたみのowner（下表）                                                                                |
| `block_body_edit_controller.svelte.ts`                            | draft・保存・競合・失敗のowner（[UI所有契約](ui-state-ownership.md)「v3の本文編集」）                                  |
| `block_body_draft.ts` / `body_newlines.ts` / `autosave_timers.ts` | draftの判定、改行形式の変換、保存の契機のtimer                                                                         |
| `DraftIssueList.svelte`                                           | 競合・保存拒否のdraftと操作を示すView                                                                                  |
| `SavedOutlineScreen.svelte`                                       | 両Controllerの状態を既存`OutlineView`へ渡すView。参照項目の行だけは編集欄を出さない                                    |

| state             | 正本・寿命                                              | writer                         | 失効                                                                                 |
| ----------------- | ------------------------------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------ |
| 保存済みworkspace | 正本はbackend。画面は描画用snapshot                     | `load`                         | 最新要求だけが公開し、古い`generation`では置き換えない。失敗時は前回のsnapshotを残す |
| 選択・折りたたみ  | Controller（画面session）。保存しない（fold保存は#408） | `select` / `toggle` / `reveal` | 再読込で消えた行の分だけ外す。一時展開は[UI所有契約](ui-state-ownership.md)による    |
| loading・error    | Controller                                              | `load`                         | 次の成功、`dispose`                                                                  |

- adapterはbackendのerror
  kindをそのまま渡し、応答がschemaに合わなければ`invalid_response`、errorとして
  解釈できない拒否は`transport`とする。`busy`等の自動再試行はせず、「再読込」で読み直す。「再読込」はdraftの保存、`reopen_workspace`、読取りの順に行う。
- 参照項目は代表の本文を表示し、`trashed`は「参照先はゴミ箱内」、`missing`は「参照先が見つかりません」と
  区別する。`live`の参照項目には「代表へ移動」を置き、代表の行を選択して編集欄へ移る（#423）。
  代表の本文が空なら「無題」と表示する。表示だけで、本文としては保存しない。
- 起動は`mise run desktop:v3`。合成fixtureで見る場合は`mise run desktop:v3:fixture <dir>`で作り、
  `RADIORA_V3_DATA_DIR`に同じfolderを指定する。

## 検証

- Rust: `crates/radiora-desktop/src/dto.rs`（DTO契約: 形、未知field拒否、上限、error kind、version
  token）、 `write_dto.rs`・`error_dto.rs`（書込みの契約、error kind）、
  `commands.rs`（合成fixtureのcommand経由読取り、内部表現の不在、書込み中の`busy`）、
  `saving.rs`（制御した待機での自動retry、未耐久の間の拒否、手動retry、開き直し、再送、競合）、
  `host.rs`（排他、開き直し、panic後の回復）、 `lib.rs`（invoke
  handler・capabilityとcommand名の一致）。
- 合成fixture: `radiora-infra` `workspace/fixture.rs`（`test-support` featureでだけ公開）。schema
  v1案に沿って
  複数root、入れ子、参照項目、ゴミ箱内の代表、Missingの参照先（未知IDと完全削除）、ゴミ箱内のTopic、
  日本語・emoji・結合文字・CRLFを含む。read modelの解決は `workspace/read_model_tests.rs`
  でも確かめる。
- Rust・TypeScript共通の契約:
  `crates/radiora-desktop/contract/saved_workspace.json`。Rustはserialize結果との一致、
  TypeScriptはschemaでの受理を確かめる。書込みとerror
  kindの一覧は同じfolderの`block_body_write.json`。
- TypeScript:
  `vitest/v3/`（schema、adapter、要求世代・`generation`・失敗時の保持、本文編集）。本文編集は
  receipt・本文版・未耐久状態を持つ疑似backend（`fake_workspace_backend.ts`）に2つのControllerをつないで、
  競合・失敗・応答喪失・IME・保存の契機を確かめる。
  `stories/saved-outline-screen.stories.ts`（契約fileの表示、空、`busy`からの再読込、編集と保存、競合、失敗とretry）、
  代表への移動は同storyで、本文の反映と参照先の状態変化は
  `vitest/v3/reference_reflection.svelte.test.ts`で確かめる（#423）。
  `tests/v3_ui_boundary_test.ts`（`@tauri-apps`のimportはadapterだけ、v3からstorage・v2
  serviceを直接importしない）。

### 実アプリでの確認（2026-12-24、Windows、debug build）

合成fixture（`write_fixture_workspace`が作る代表workspace）だけを使い、`mise run desktop:v3`で起動した
WebView2の画面をCDP経由のPlaywrightで操作した。保存結果はcommandの応答とDBの`updates`件数で確かめた。

| 操作                                   | 結果                                                                                                            |
| -------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| 入力して待つ                           | 約0.9秒で「保存済み」。追記した本文（絵文字を含む）を読み直せた                                                 |
| CRLFのBlockへ改行を追加しCtrl+S        | 改行はCRLFのまま保存された                                                                                      |
| 入力の前に別要求で同じBlockを変更      | 競合を表示し、最新の本文は変わらない。「自分の内容で上書き」で保存できた                                        |
| SQLite triggerで書込みを失敗させて入力 | 自動retryの後（入力から約4.4秒）に失敗を表示。読取りは`persist_pending`、`updates`は増えない                    |
| 失敗中に追加入力・「保存を再試行」     | 失敗表示のまま、入力は残った                                                                                    |
| triggerを外して「再読込」              | 開き直しの後、失敗した保存と追加入力の両方が保存された                                                          |
| ウィンドウを閉じて再起動               | 保存した本文をすべて読み直せた（製品commandの応答で確認。再起動後の画面表示は、dev serverの読込みが遅く未確認） |

IME（日本語入力）は利用者が同日に実機で試し、変換・確定・行の切替えで文字の欠落は報告されなかった。
その録画から、変換中も「保存済み」と表示される不具合と、自動保存のたびに行が39pxずれて戻る点滅を見つけて直した。
修正後の再確認は、点滅は実アプリの描画frameの計測、変換中の表示はVitestで行った。
