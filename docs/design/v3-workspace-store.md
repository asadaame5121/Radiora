# v3 本文保存の中核

作成日: 2026-11-20。更新: 2026-11-20（位置づけを仮置きへ修正）。 状態:
実装済み（`radiora-core::app`、`radiora-infra::workspace`）。**ただし文書モデルに関わる判断は仮置き。**
開発データ用であり、#383・#385の受入、#381の決定、G2承認ではない。
「文書を作り本文を保存し、再起動後に復元する」ための保存部分。

**#419で確定した点（2026-12-24）:**
書込みの前提条件はworkspace全体の版から対象Blockの本文版へ置き換えた（#381の採用契約）。
再送の認識（`applied_request`）も#419の契約として採用した。Tauri command・UIとの接続は
[v3 IPC](v3-ipc-read-model.md)を正本とする。

## 1. 責務の分担

[C4](v3-c4-architecture.md) C3のcomponentに合わせて分ける。core側にLoro/SQLite/Tauriの型は現れない。

| component               | 置き場所                                   | 責務                                                                                                                  |
| ----------------------- | ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| Application coordinator | `radiora_core::app::DocumentCoordinator`   | 単一writer。要求の照合（receipt/再送/ID再利用）、保存phase（Ready/Dirty/RecoveryRequired）、公開可否                  |
| Pure planner            | `radiora_core::app::plan`                  | 読取り状態（`BlockPresence`と現在の本文版）＋command→意味的な変更（`DocumentChange`）またはdomain error（競合を含む） |
| Feature-specific port   | `radiora_core::app::DocumentStore`         | 文書保存とcommitted queryの契約。coreが定義する                                                                       |
| 文書adapter             | `radiora_infra::workspace::WorkspaceStore` | portの実装。計画の適用・export・SQLite耐久化・receipt記録を一つの協調契約で行う                                       |
| ID adapter              | `radiora_infra::workspace::issue_block_id` | UUIDv7の発行。coreは発行済みIDを受け取る                                                                              |

adapterは防御として、未保存の変更がある間の適用・公開を自身でも拒否する。

## 2. 採用した契約

[保存PoC](../../spikes/loro-purge/README.md)と[保存・復旧の検証結果](../../spikes/loro-purge/storage-recovery-results.md)の手順に従う。

- 単一workspaceに一つのLoroDocを正本とする。
- 変更の成功は、Loro updateとreceiptが同じSQLite transactionで耐久化された後だけ返す（WAL＋
  `synchronous=FULL`）。PoCと同じく実効値を確認し、適用されなければ`NotDurable`で開かない。
- 保存失敗では変更をメモリ上に残したままDirtyにする。`retry`は保存だけを再試行し、Loro操作を再適用しない。
  Dirtyの間は読取りも別の要求も`PersistPending`で拒否し、未保存値を公開しない。部分適用はRecoveryRequiredとし、
  再openだけで回復する。
- 要求はclient発行の`RequestId`と、要求内容の`Fingerprint`（長さ付きfieldの正準表現）で識別する。
  adapterはそのSHA-256をreceiptに記録する。同じ要求の再送は記録済みの結果を`replayed: true`で返し、
  同じIDで内容が違えば`RequestReused`。Dirty中の同じ要求の再送は`retry`と同じ扱い。
- 保存後応答喪失（COMMITは成功したが呼出し側にはerrorが返った）では、`retry`がまずreceiptを照合し、
  記録済みの版で決着させる（PoCの「receipt照合でReady」）。updateを二重に追記しない。
- 本文の更新は、draftの基にした本文版（opaque
  token）を`base`に持つ。portの`presence`が返す現在の本文版と
  plannerが等値で比べ、違えば何も変えず`BodyConflict`とする。receiptの照合はこれより先に行う。
- 対象か祖先にゴミ箱の印があれば`Trashed`、参照項目は`NoBody`、存在しない・完全削除済みは`UnknownBlock`で
  拒否する。ゴミ箱の判定はread modelと同じ印の規則（`schema::is_trash_marked`）を使う。
- receiptには保存時点の本文版も記録し、再送にはその値を返す。現在の値を返すと、間に入った別の編集に
  気づかず上書きできてしまう。
- 版（version）は最後に耐久化したupdateの連番（初期snapshotのみなら`0`）。単調増加し、read
  modelの公開世代としてだけ使う。書込みの前提条件にはしない。
- 内容が変わらない要求はupdateを作らず、receiptだけを現在の版で記録する。
- 再起動ではsnapshotの後に全updateを順にimportする。依存の欠けたupdateは`Corrupt`で拒否する。
- adapterは保存失敗・部分適用・receiptによる決着を`tracing`で記録する。本文は記録しない。

## 3. 保存形式（Loro文書 schema v1、SQLite schema v2）

Loro文書は[Legacy Importer設計](v3-legacy-import-mapping.md) §3の「Loro文書schema v1」に従う
（Importerと#385で共有する）。SQLiteの`snapshot`/`updates`は同§2に従い、`store_meta`と`applied_request`は
本storeが追加した。

| 層     | 内容                                                                                                                                                               |
| ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| SQLite | `store_meta`（`format`、`schema_version`）、`snapshot`（1行、`through_seq`）、`updates`（AUTOINCREMENT）、`applied_request`（`digest`・`version`・`body_version`） |
| Loro   | Map `meta`（`schemaVersion=1`、`workspaceId`）、Tree `blocks`（node metadataに`id`・`kind="block"`・LoroText `text`）                                              |

現状書くのは`kind="block"`だけ。`kind="reference"`と`trash`は読取りと保存可否の判定に使う。`aliases`、`legacy`、
`relations`、`relationTypes`、`deletedIds`はまだ読み書きせず、未知のkindは推測せず`Corrupt`で拒否する。
SQLiteのschemaは、receiptへ`body_version`を加えた#419で`2`へ上げた。以前の開発用DBは開けないため作り直す。
SQLiteが`2`、Loroが`1`でなければ開かずに`SchemaMismatch`、他アプリのDBは`NotWorkspace`を返す。

**検証が残る点:**
保存PoCでは、通常削除のUndoや復元でLoroがTreeIDを作り直すことを観測した。本文をnode
metadataのLoroTextに置くため、そのとき本文containerが保たれるかは、削除・Undoを実装するT-07/#383で実Loroで確認する。
保たれない場合は本書で決めず、schemaの見直しとして報告する。
G2前の開発データは互換を保証しない。形式を変えたら版を上げ、旧開発DBは手動で削除する。

## 4. 検証

[検証計画](v3-verification-plan.md)のV01に対応する。

- **P/S** `crates/radiora-core/tests/app_coordinator.rs`: plannerの全分岐、Fingerprintの区別、
  coordinatorの状態機械PBT（256ケース、最長40操作）。制御可能なportで保存前失敗・保存後応答喪失・
  部分適用・再open・再送・古い本文版を注入し、公開版≦耐久版、古い本文版だけが競合になること、未保存値の非公開、同一起動中の二重適用なし、
  要求ごとの耐久化は一度だけ、を検査する。retryのreceipt照合を外す誤実装で失敗することを確認した。
- **I** `crates/radiora-infra/tests/workspace_store.rs`（17件）: 製品の入口`DocumentCoordinator`を
  実`WorkspaceStore`（実Loro/SQLite）に載せて検査する。保存失敗は別connectionのSQLite
  triggerで注入し、
  製品codeに試験用hookを置かない。本文の往復、再送とその本文版、ID再利用、内容不変、古い本文版（本文が同じ値へ
  戻った場合を含む）、無関係なBlock、未知/重複Block、
  保存失敗→retry、未保存変更の喪失と非公開、schema不一致・他アプリDBの拒否、WAL、共有schema
  v1の保存形式。
- **adapter単体** `src/workspace/tests.rs`: 公開APIでは作れない保存後応答喪失を、メモリ上の状態を
  保存前へ戻して再現し、receiptと`acknowledge_durable`で決着することを確認する。

## 5. 未対応（後続）

- V01のN（実Tauriの縦断）は#385。spikeでの手動確認は合否に数えない。commit直前/直後のkill、snapshot集約中断は#383。
- snapshot集約と取込済みupdateの削除、`applied_request`の保持期間（#383）。
- crash/停電、1万Block規模、WAL実容量の測定（#383）。
- 共通Undo、構造操作、ゴミ箱/完全削除（T-07・#286）。commit originは`user:body-slice`。
- Blockの検索は全node走査。補完・索引は別の派生索引にする見込み（#385の後続）。
- 構造操作の前提条件による判定（[v3決定事項](v3-model-decisions.md)「競合判定の単位・本文版の採用契約」）は、
  構造操作の実装で加える（#404・#405ほか）。
- 単一processの保証（二重起動の排他）、coordinatorのthread間共有、自動retry、開き直しはdesktop側で扱う
  （[v3 IPC](v3-ipc-read-model.md)）。
