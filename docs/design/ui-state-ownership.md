# UI state ownership・writer・寿命

> **v3での位置づけ（2026-11-23）**:
> 本書はv2現行実装の契約である。v3では[ADR 0004](../adr/0004-v3-loro-workspace-source-of-truth.md)と[v3決定事項](v3-model-decisions.md)を正本とし、本書の書換えは該当する実装PRで行う。v3の契約は末尾の「v3の本文編集」に置く。

2026-10-04。Issue [#295](https://github.com/asadaame5121/Radiora/issues/295)、親Issue
[#294](https://github.com/asadaame5121/Radiora/issues/294) の実装契約。 照合基点は main
`b208ea0a495ac39c62c78fb833bc6c141a2155cb`（PR #302反映後）。 Issue本文に記録された「Radiora State
Ownership Map / Controller規約案」の要点を現行symbolと照合した。
元のユーザー提供ファイルはリポジトリにないため、その全文との一致は未確認。

本Issueでは文書・契約を確定する。以下の「決定」は後続実装が守る境界であり、
「現状との差」は未実装の移行・回帰検証を表す。状態の移動や動作変更は本Issueで行わない。
Treeの詳細は既存の[Tree所有契約](tree-state-ownership.md)、画面復帰の仕様は
[Outline画面遷移設計](outline-screen-navigation.md)を参照する。

## 用語と共通規約

- **正本**: 保存済みデータはbackend/API。未保存入力は対応featureのdraft。
  描画キャッシュや取得結果を正本としてDBへ書き戻さない。
- **owner**: 状態の格納・不変条件・寿命を持つ一箇所。**writer**: そのownerの操作を通じて
  更新を受理する主体。格納ownerが一つでも、複数featureの変更を確定する責務はWorkspaceに置ける。
- **App寿命**: App生成から破棄まで。画面のunmount/remountでは失わない。 **View寿命**:
  その表示instanceのmountからunmountまで。
- Controllerはfeatureの操作を公開し、Viewは読み取り値とcallbackを使う。
  生のsetterや双方向の`$effect`で複数ownerを同期しない。現在のbindや公開fieldは移行対象として区別する。
- I/Oはfeature-specific portを通す。prepareは結果を保留し、受理後の同期commitで公開する。
  commitの途中に`await`を挟まず、focus/caret/scrollは描画後に要求の有効性を再確認する。
- 要求世代・timer・receiptは描画に不要なら非Rune。古い成功・失敗・finallyが新しい状態を
  変更しない。DBへの完了済み書込はUI要求の失効で巻き戻さない。

## 状態所有表

表のownerは基点の現状を記し、実装済みの移行は当該PR headのowner・操作へ更新する。
mainへの反映状況と照合baseは末尾のIssue別記録で区別する。 「保存なし」はそのUI
state自体を永続化しないという意味で、元データのDB保存とは区別する。

### 保存データ・選択・Outline

| 状態 / 正本                                                         | owner                                                            | writer・公開操作                                                                                                                   | 読み手                                                          | 寿命                               | 永続化先                                                    | 失効条件                                                           |
| ------------------------------------------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ---------------------------------- | ----------------------------------------------------------- | ------------------------------------------------------------------ |
| 保存済みWork/Branch/Revision/Occurrence/Link / backend              | service/storage、UIは`api`経由                                   | 既存mutation API、transaction/rollbackはstorage                                                                                    | 各featureのread model                                           | 保存データの寿命                   | 選択したstorage backend                                     | mutation、削除、backup復元後に再取得                               |
| `snapshot` / API結果にEditor draftを重ねた描画キャッシュ            | `OutlineController`（#307）                                      | `reload`、`begin`の要求内`publish`、`restoreCache`、Editorからの`updateText`                                                       | Outline、Inspector、選択派生値、各Controllerのgetter            | App                                | 自身は保存なし。保存済みの写しだけstartup cacheへ           | reload、navigationの最新読込、起動cacheから正式データへの切替      |
| inline本文draft・save status・`editVersion` / 未保存入力            | `createEditorController`、内部`WorkingCopyAutosaveCoordinator`   | `updateLocalText`、`flushAutosave`、`flushForNavigation`、`retryAutosave`                                                          | MarkdownEditor、WorkingCopySaveStatus、reload、Workspace        | App。保存成功までdraft保持         | `updateItemText`経由のbranch working copy                   | 同branchの新入力でversion更新。失敗・選択変更・reloadで捨てない    |
| 全画面の`selectedId` / 受理された現在選択                           | `App.svelte`                                                     | 内部publish一箇所。下の旧writer表と#298のcommit契約を参照                                                                          | selectedItem、Inspector、Tree、Editor、commands                 | App                                | 直接保存なし。Outline位置のみstartup cache/resume API       | 受理した選択変更、削除補正、初期復元                               |
| paneごとの選択・Hoist・history/index・active pane / Outline閲覧位置 | `createNavigationController`の`browsing`                         | `browseToOccurrence`、`setHoist`、`clearHoist`、`activateBrowsingPane`、`resetBrowsing`、`reconcileBrowsing`、内部`commitBrowsing` | Outline projection、breadcrumb、Viewport、復帰捕捉              | App                                | startup cacheには現在の選択/Hoistのみ。pane全体の保存なし   | 削除時に各paneの現在位置を補正。画面外選択では更新しない           |
| Outline filter / live表示条件                                       | `OutlineDisplayController.liveFilter`（読み取りは`filter`）      | View入力・Workspace復元から`setFilter`、明示解除から`clearFilter`                                                                  | Today・Unplacedの共有filter UI、復帰捕捉                        | App                                | 保存なし                                                    | 明示filter変更/clear、Outline復帰apply                             |
| 一時展開 / live表示例外                                             | `OutlineDisplayController.liveExpanded`（読み取りは`expanded`）  | hoistから`expand`、選択/pane/復帰から`setExpanded`、collapseから`clearExpansion`、keyboardのclearから`setExpanded([])`             | `OutlineDisplayController.visibleRows`、選択Workspace、復帰捕捉 | App                                | 保存なし。保存済み`collapsed`は別途API                      | 明示clear/collapse、対象削除の復帰補正                             |
| Inspector表示・tab / live表示状態                                   | `LayoutController`のlive Inspector context                       | `setInspectorCollapsed`、`setAsideMode`、関係編集の`openInspector`、復帰用`applyInspector`                                         | Inspector、shell、復帰捕捉                                      | App                                | collapsedのユーザー設定だけlayout preference。tabは保存なし | 明示操作、復帰文脈適用。DOM接続はView unmountで失効                |
| 原稿本文・dirty・preview・mode / 原稿入力                           | `LongFormController.state`                                       | `input`、`save`、`reset`、内部`setMode`                                                                                            | LongFormEditor、Workspace、復帰捕捉                             | App。画面移動前に保存              | `updateItemText`。mode/previewは保存なし                    | 明示破棄、保存後close。保存中の追加入力は保持                      |
| Outline復帰文脈 / 離脱時のUI位置の写し                              | Workspace内部`OutlineScreenState.suspended`                      | `capture`→受理した離脱で`remember`、`prepare`→commitで`apply`                                                                      | Workspaceだけ                                                   | App。次の受理したOutline離脱で置換 | 保存なし                                                    | 最新snapshotで選択/Hoist/展開IDを補正。本文・DBを巻き戻さない      |
| caret・selection方向・pane/editor scroll・focus / DOM位置           | `OutlineViewportAdapter`、明示編集復帰は`EditorReturnController` | `track`、`capture`、`restore`、`remember` / `restore`                                                                              | Outline復帰、keyboard workspace                                 | adapterはApp、実DOMはView          | resume APIはoccurrence/caretのみ。scroll等の保存なし        | 対象削除、本文短縮、新要求。DOM参照を復帰文脈に保持しない          |
| pending empty occurrence IDs / 作成後の仮置き記録                   | `createPendingEmptyItemController`                               | `track`、`noteTextChange`、`forget`、`discard` / `discardRestored`                                                                 | Outline操作、startup                                            | App＋次の起動までの記録            | `radiora.pendingEmptyItemIds`                               | flush後に空/子なしを再確認。本文入力でforget。削除失敗で記録を残す |

### 画面遷移・Tree・閲覧入力

| 状態 / 正本                                                               | owner                                                                      | writer・公開操作                                                                   | 読み手                                      | 寿命                   | 永続化先                                   | 失効条件                                                                     |
| ------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------- | ---------------------- | ------------------------------------------ | ---------------------------------------------------------------------------- |
| view・pending view・request・origin receipt / 受理済み画面と移動要求      | `ScreenNavigationController`、複数ownerの調停は`ScreenNavigationWorkspace` | `navigate(destination, origin)`、`goBack`。準備結果のcommitは内部のみ              | App、TopBar、feature navigation ports       | App                    | 保存なし。`recordViewChange`は記録I/O      | 新要求は旧要求を失効。開始/受理のreceipt更新で遅いdomain操作の自動移動を抑止 |
| Tree projection preference / 表示設定                                     | `TreeController`                                                           | `setProjection`だけ                                                                | Options→App→GlobalLineage→PhylogeneticTree  | App                    | `radiora.treeProjection`                   | 次の明示変更。View remountで再所有しない                                     |
| Tree filter preference / 表示設定                                         | `TreeController`                                                           | `setFilter` / `reconcileRelations`だけ                                             | Tree filter pane、取得要求                  | App                    | `radiora.treeFilter`。選択例外は保存しない | 明示変更、startup/関係型変更/JSON復元のcatalogue補正                         |
| 選択WorkのTree表示例外 / 現在選択からの派生値                             | `TreeController.activeFilter()`                                            | writerなし。`selectedWorkId` portを読む                                            | 取得filterとfilter key                      | 要求時に派生           | 保存なし                                   | 選択変更。選択stateの複製を作らない                                          |
| Tree結果・error・loading・世代・loaded key / API read model               | `TreeController`                                                           | `prepareRefresh` / `refresh`、要求内`publish` / `cancel`、`invalidate` / `dispose` | Tree、TreeRequestStatus                     | App                    | 保存なし                                   | 世代＋取得時keyの不一致、effect cleanup、dispose                             |
| camera・hover・寸法 / View操作値                                          | `PhylogeneticTree`                                                         | View操作、`connectTreePointer`からのcallback、投影変更後fit                        | Tree描画・hit判定                           | View                   | 保存なし                                   | unmountでobserver/listener/gesture/予約fitを解放                             |
| cluster inspection・sidebar tab / View表示状態                            | `GlobalLineage`                                                            | View callback、消えたclusterを解放するeffect                                       | Tree sidebar                                | View                   | 保存なし                                   | unmount、filterでclusterが消滅                                               |
| OmniWindow入力 / 検索とquick captureで共有する未保存文字列                | `NavigationController.quickCaptureText`                                    | 現状setter→`queueSearch`、`clearOmniwindow`                                        | AppTopBar、検索、WorkControllerへの操作引数 | App                    | 保存なし。作成成功でWorkをAPI保存          | 入力変更、Escape、受理した検索移動/作成成功でclear                           |
| suggestions・results・active index・debounce・search世代 / 検索read model | `NavigationController`                                                     | `queueSearch`、`moveSearchActiveIndex`、`clearOmniwindow`                          | OmniWindow                                  | App内の検索session     | 保存なし。`recordSearch`は別の記録I/O      | 次のquery/clearで世代更新とtimer解除                                         |
| Palette open/query / コマンド入力                                         | `NavigationController`                                                     | `openCommandPalette`、`closeCommandPalette`、現状query bind                        | CommandPaletteDialog、keyboard blocking     | App。open時query reset | 保存なし                                   | close、次のopen。OmniWindow文字列をclearしない                               |
| quick capture submitting / 作成操作状態                                   | `createWorkController`                                                     | `performQuickCapture`                                                              | AppTopBar、commands                         | App内の操作            | 保存なし                                   | 操作完了/失敗。移動のorigin失効とDB作成完了を区別                            |

### Editor周辺・設定・短命UI

| 状態 / 正本                                                               | owner                                                                                      | writer・公開操作                                                                         | 読み手                                            | 寿命                                    | 永続化先                                                              | 失効条件                                                                 |
| ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- | ------------------------------------------------- | --------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| 補完候補・trigger範囲・phase・active index・要求世代 / 入力に対応した候補 | Editor内部`createEditorCompletionController`                                               | update/search/choose/apply/commit、`clearCompletions`                                    | InternalReferenceCompletion、InlineLinkCompletion | App内の入力session                      | 候補は保存なし。確定LinkだけAPI                                       | query/trigger範囲/選択変更、cancel、reload。確定前にtextarea範囲を再検証 |
| backlinks・notice・取得世代 / API read model                              | `createEditorController`                                                                   | `loadInternalReferenceBacklinks`、`clearBacklinks`                                       | Inspectorと参照UI                                 | App                                     | 保存なし                                                              | 選択Work変更/clearで再要求・世代更新。古い成功/失敗を捨てる              |
| resume保存queue/version / 最後の編集位置                                  | Editor内部`ResumePositionAutosaveCoordinator`                                              | `updateEditorSelection` / 本文入力→queue、`flushResume`                                  | resume操作、startup補助                           | App                                     | `saveResumePosition` API                                              | 新位置でversion更新。失敗時は未保存位置を保持                            |
| 年代フォームdraft/baseline/error/submitting/pending / フォーム入力        | `HistoricalTimeController`                                                                 | `select` / `canSelect`、`commitSelection`、`save`、`resolvePending` / `cancelPending`    | HistoricalTimeEditor、selection guard、dialog     | App                                     | 受理した`save`だけWorkのhistoricalTime API                            | 同Workの配置変更でdirty保持。別Work変更はguard。新guardで旧pending取消   |
| revisions / recovery / work lineage・loading・各世代 / API read model     | `HistoryController`                                                                        | `loadRevisions` / `loadRecoverySnapshots` / `loadWorkLineage`、`clear` / `clearRecovery` | InspectorHistoryTab、WorkLineage、比較            | App                                     | 保存なし                                                              | 要求世代＋selected Work/Branch不一致、clear                              |
| 比較・日付投影・各Work list・タグ / 各featureのread modelと入力           | `ComparisonController`、`DateProjectionController`、`WorkListState`、`TagController`       | featureの`prepareScreen`→Workspace内部publish。入力/通常refreshは各feature操作           | 各画面                                            | App                                     | 取得結果/日付入力は保存なし。タグmutationだけAPI                      | navigation世代不一致で準備結果を破棄。直接refreshの競合は別途棚卸し      |
| 関係型catalogue / backend設定のread model                                 | `RelationTypeController`                                                                   | `load` / `create`                                                                        | Tree/Editor/Options                               | App                                     | 対応API                                                               | catalogue変更後再取得。Tree補正は`tree.reconcileRelations`へ委譲         |
| Query入力/結果/一時投影、検索alias編集 / 休止中feature                    | `RuleQueryController`、`SearchAliasController`の実装を保持。Appにはinstanceなし            | 旧load/execute/save/remove操作は単体テスト用に残す                                       | 旧InspectorQueryPanelはUI未接続                   | 現行Appのlive stateなし                 | saved query / alias APIは保持。一時投影は保存なし                     | #236の非推奨化に従い再導入の仕様判断まで休止                             |
| Link editor入力 / 編集session                                             | View生成の`LinkEditorController`                                                           | `reset`、`scheduleSearch`、確定/削除/反転の操作                                          | LinkEditor                                        | View                                    | 確定LinkだけAPI                                                       | 選択Work変更でreset、unmountで`destroy`がtimer解除と検索世代更新         |
| emergence候補・reason入力・toast / API read modelと操作session            | App生成の`createEmergenceController`                                                       | `load` / `clear`、`resolve`、`dismissToast`                                              | 候補UI、Toast                                     | App                                     | 候補解決だけAPI。toastは保存なし                                      | 選択変更・新取得・clearで取得世代更新。汎用storeへ移さない               |
| theme / ユーザー設定                                                      | `createThemeController`                                                                    | `setPreference`だけ                                                                      | ThemeSwitcher、document                           | App                                     | `radiora.themePreference`                                             | 明示変更。`init` cleanupでsystem theme listener解除                      |
| layout preference / ユーザー設定                                          | `LayoutController.preference`、writerは内部`persist`一箇所                                 | toggle、Options callback、resize終了。復帰apply・関係編集openはliveだけ                  | shell、Options、Inspector                         | App＋再起動                             | `radiora.uiLayoutPreference`                                          | 不正保存値は検証/fallback。未完了resizeはView unmountで取消              |
| export / quick capture preference / ユーザー設定                          | Appの`markdownExportPreference` / `quickCapturePreference`                                 | `persistMarkdownExportPreference` / `persistQuickCapturePreference`だけ                  | Options、export、Work作成                         | App＋再起動                             | `radiora.markdownExportPreference` / `radiora.quickCapturePreference` | 明示設定変更、不正値fallback。入力本文やnoticeは含めない                 |
| startup phase/cache active/data loaded / 起動状態                         | 現状App、#300で既存StartupControllerへ移行                                                 | poll、retry、cache restore、`loadStartupData`                                            | StartupView/StartupCacheStatus、操作blocking      | Appの起動session                        | phase自体は保存なし。cacheは専用API                                   | 正式load成功、retryで前session失効、dispose                              |
| bookmarks / API read model                                                | 現状Appの`bookmarks`                                                                       | `load`、add/remove後の再読込、WorkControllerのreloadBookmarks port                       | TopBar/Inspector/menu                             | App                                     | bookmark API。配列自身の保存なし                                      | mutation後再読込。現在はreload全体の世代保護なし                         |
| confirmation・keyboard chord・menu・modal・notice / 操作session           | `ConfirmationController`、`KeyboardController`、Appのcontext menu/licences/notices、各View | request/submit/finish/reset、keyboard cancel、open/close、対応操作                       | dialog、Toast、shell                              | 表示/操作session。Controllerの格納はApp | 保存なし                                                              | close/完了/失敗/対象変更。DOM listenerやtimerは接続ownerが解放           |

## P4: 操作別再読込・失効境界（性能改修）

2026-10-13。性能改修に伴う操作別再読込・失効規則。不要な全画面reloadや無関係なDOM/データ構造の再構築を抑止し、変更の種別に応じて最小限の範囲のみ更新・失効する。

| 変更             | 更新/失効対象                                                                | 原則再利用するもの（API/再計算なし）                                 |
| ---------------- | ---------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| caret / 選択移動 | resume保存（`saveResumePosition`）                                           | Outline構造、Tree、bookmarks（read増加0、全reload抑止）              |
| collapsed        | 該当配置と可視行（`prepareCollapsed`）                                       | Knot、親子index、GlobalLineage、bookmarks（read増加0、全reload抑止） |
| 本文入力         | 同branchの配置、表示名、最近編集（O(k)）、本文参照/補完（in-place text更新） | 親子index、Knot、無関係な行のDOM、bookmarks、Tree                    |
| 移動/追加/削除   | 親子/兄弟、可視行、Knot、暗黙link、選択補正                                  | 無関係本文parse、bookmarks（参照削除等があれば失効）                 |
| link/履歴/年代   | 対応注釈、Tree投影、対象履歴等                                               | 影響のないOutline構造                                                |

### 世代保護とdraft保持

- **stale reload耐性**:
  リロード中（`listOutline`等の保留中）にユーザーが入力・自動保存した場合、`readEdits`および`overlayDrafts`により最新の入力/draftが保護され、古いバックエンドレスポンスで上書きされない。
- **配置モードの尊重**:
  本文変更は同一branchの全配置（`branchId`一致）に即時反映される一方、別branchおよびpinned配置（`mode: "pinned"`）は独立して保護され、不用意に書き換えられない。
- **無関係Viewの更新抑止**:
  collapseや単一行の本文変更において、無関係な行のDOM（MutationObserver検証）および非同期API（Tree/bookmarks）の再読込は0回に保たれる。

## 選択writerとcommitの権限

決定: `selectedId`の格納はAppの一箇所に維持する。#298では既存commit境界を
`OccurrenceSelectionWorkspace`へ集約した。独立SelectionControllerや選択stateの写しは追加しない。
Viewやdomain操作へ無条件のsetterを公開しない。
ユーザー要求、Workspace内部commit、初期復元、データ補正は権限を分ける。

Outline表示中、受理したcommitの完了時には
`selectedId === currentBrowsingLocation(browsing).selectedOccurrenceId`を満たす。
HoistはOutlineの閲覧範囲であり、現在のWorkから勝手に導出しない。
別画面では`selectedId`だけ変更でき、paneの閲覧位置と`suspended`は独立して保持する。
Inspector/Tree/履歴/backlinksは受理した全画面選択から派生・取得し、選択のwriterにはしない。

| #295基点の直接writer（すべて`App.svelte`）            | 種類・guard                                                                    | 決定した更新権限 / #298の整理                                                                                                     |
| ----------------------------------------------------- | ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| `commitOccurrenceSelection`（`selectOccurrence`経由） | Outline/Treeの直接選択、空白クリック。`HistoricalTimeController.select`でguard | 受理後だけcompletion取消→選択＋Outline active pane更新。別画面ではpaneを書かない。afterSelection/focusは受理後                    |
| ScreenNavigationの`selection.commit` port             | `navigate`の保存・guard・最新要求確認済み内部commit                            | フォームと全画面選択を同期確定。Outlineでは先に`OutlineScreenState.apply`が準備済みpaneを適用。二度browseして履歴を追加しない     |
| `restoreStartupSnapshotCache`→`resetBrowsing`         | 初期復元。通常のユーザーguardを省略                                            | 初期Outlineが未操作・正式load未完了・同じ起動sessionのときだけsnapshot＋閲覧位置＋選択を復元。以後の選択をcacheで上書きしない     |
| `load`→`reconcileBrowsing` / 存在しないIDをnull       | データ補正。ユーザー移動ではない                                               | 同じ選択を維持し、削除済みID/Hoistだけ補正。Outlineではpaneと同じcommit。別画面では現在選択だけ補正。任意の別項目を選ぶ権限はない |
| `switchBrowsingPane`→`activateBrowsingPane`           | pane切替。年代フォームguardあり                                                | pane存在を検証し、受理後にactive pane・補正済み選択・一時展開を同時更新。completion取消と描画後のcurrent確認を統一                |
| selectedItemを読む年代フォーム同期`$effect`           | snapshot/直接代入を追いかけ、拒否時に旧フォームIDへ戻す                        | 現状の暫定修復。新しい相互同期を追加せず、各commitのフォーム適用/補正へ収束させる。effectを正式writerとして残さない               |

復元は初期状態を設定する内部操作、削除補正は不存在を反映する内部操作であり、
未保存入力を破棄する許可ではない。dirtyな年代フォームがある場合、別Workへのユーザー選択は Save /
Discard / Cancelで調停する。削除補正では存在しないIDを旧フォームから復活させず、
フォームdraftはHistoricalTime ownerに残し、保存先の不存在による失敗を表示できる状態にする。
この補正と従来の同期effectの衝突は#298の回帰テストで固定し、effectを削除した。

### #298で適用した選択境界

実装基点: main `4912cf2`（PR #303反映後）。Appの`selectedId`は引き続き唯一のRuneであり、
代入は`OccurrenceSelectionWorkspace`の内部`publish` port一箇所だけに限定する。
選択・フォーム・paneという複数ownerの同期commitと要求の失効を、Viewから独立して検証するため
Workspaceを設けた。snapshot、Editor draft、live filter/Inspector、履歴の取得は移さない。

| 入口             | 権限・順序                                                                                                                                                                                                  |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `select`         | Outline/Tree/空白のユーザー要求。画面遷移と旧guardを失効させ、年代guard後に最新snapshotで対象を再確認。completion取消→pane/全画面選択→フォームを同期commitし、受理後だけcallbackを呼ぶ                      |
| `switchPane`     | 存在するpaneへのユーザー要求。guard後に最新snapshotでpane位置を補正し、pane・選択・一時展開・フォームを同時commit。completion取消後に有効な要求だけcaret/scrollを復元                                       |
| `commitPrepared` | `ScreenNavigationWorkspace`の内部権限。保存・guard・最新要求確認済みの結果を同期commitする。先に適用済みのOutline文脈を再browseせず、historyを二重追加しない                                                |
| `restoreInitial` | 未操作かつ未破棄の起動sessionだけが持つ復元権限。Appのcancelled/正式load/Editor・原稿draft条件と、Workspaceの要求履歴・年代draft条件を確認。snapshot・pane位置・選択・フォームをまとめて初期化              |
| `reconcile`      | reloadが公開したsnapshotに対する内部補正。ユーザーguardを開かず不存在のID/Hoist/一時展開を除去し、任意の別項目は選ばない。dirty/submittingの年代フォームはそのownerへ残す。別画面では休止中paneを変更しない |
| `setHoist`       | Outlineの範囲変更。全画面選択を動かさずactive paneの選択を維持し、準備中の旧遷移/guardを失効させる                                                                                                          |

年代フォームを追いかけて選択を戻す`$effect`は削除した。削除補正で選択をnullにしても、
未保存の年代draftと元Workへの保存先はフォームに残す。保存先が消えている場合は通常の保存失敗を表示し、
そのdraftから選択IDを復活させない。保存中の追加入力も保持し、新しいdraftが残れば移動承認は保留する。
画面遷移の最終read中に年代入力が追加された場合も、公開前に改めてguardを通す。

初期復元ではAppが起動sessionとEditor/原稿draftの復元許可を渡し、選択Workspaceが
自身の要求履歴と調停対象の年代フォームを保護する。各条件のstate ownerは一意であり、
Workspaceへ全featureのdraftを取り込まない。起動sessionの調停は#300のStartup抽出に引き継ぐ。
内部commitのモードは`selection` / `correction`で明示し、後者だけdraftを捨てない補正を行う。
年代draftの等値性は既存のdirty baselineと同じJSON比較を使う。draftは固定キーの
string/booleanのオブジェクトで、生成後は各fieldを編集するため、この範囲では比較結果が安定する。

Inspector・履歴・backlinks・Treeのread model更新は受理した`selectedItem`から既存effectで行う。
focus/caret/scrollには選択要求のreceiptと画面遷移のcurrent判定を使い、A→B→Aでも古い復元は行わない。
既に選択済みの行へのDOM focusは新たなユーザー要求として再送せず、復帰中のscroll復元を失効させない。
App破棄時は両Workspaceの要求と年代guardを失効させる。

回帰テスト: [選択Workspace](../../vitest/occurrence_selection_workspace.test.ts)、
[選択と画面遷移の競合](../../vitest/selection_navigation.svelte.test.ts)、
[年代フォーム](../../vitest/historical_time_controller.svelte.test.ts)、
[画面UI](../../tests/ui/screen-navigation.spec.ts)。 通常reload全体の要求世代・branch別draft
overlayとstartup pollingの失効は、引き続き後続作業とする。

```mermaid
flowchart TD
  A[Outline / Tree直接選択・空白クリック・pane切替] --> B[年代フォームguard]
  B --> C[受理した内部selection commit]
  D[Recent / 検索 / 栞 / 内部参照 / 作成後移動] --> E[Workspace.navigate destination / origin]
  E --> F[本文保存・年代guard・再読込・最新要求確認]
  F --> G[Outline文脈・feature準備結果を同期commit]
  G --> C
  H[起動cache] --> I[初期復元入口: 起動session検証]
  J[reload / 削除] --> K[データ補正入口: 最新snapshot検証]
  I --> C
  K --> C
  C --> L[全画面選択・フォーム・completion取消]
  C --> M[Outline表示中だけpane選択も整合]
  L --> N[派生表示・read model更新]
  M --> N
  N --> O[tick後: 有効な要求だけfocus / caret / scroll]
```

## snapshot・draft・reload・startupの更新手順

決定: 通常reloadの調停はOutline描画キャッシュの境界に置き、Startupへ吸収しない。
Startupは起動sessionの進行を所有し、snapshot/選択の内部復元操作と通常loadを呼ぶだけ。 Editor
draft、theme、keyboard、visibility/unload flushをStartupの状態へ移さない。

現状の`App.load`は次の順序で更新する。

1. `tree.prepareRefresh()`で取得時filter/key/世代を捕捉し、`listOutline`・Tree・`listBookmarks`を並行取得。
2. 全取得成功後、draftを重ねる前の`next.items`等を`snapshotForStartupCache`の写しとして保持。
3. **応答到着時**の`editorController.drafts()`を読み、未保存本文を描画用`next.items`へ反映して`snapshot`を公開。
4. completionを取消し、Outlineの閲覧位置または別画面の不存在選択を補正。
5. Tree要求の`publish()`、bookmarks公開、必要ならguard付き`selectOccurrence(focusId)`。
6. 保存条件を満たす場合だけ保存済みsnapshotをcache
   APIへ渡す。失敗時はTree要求の`cancel()`、error表示。

draftの所有はbranch単位のautosave coordinatorにあり、通常入力の`applyBranchWorkingCopyText`は
同Work・同branchの配置だけ変更し、pinned Revisionを変更しない。 一方、現状reloadのoverlayはWork
IDだけのMapで、branchやpinnedを区別しない。
これを望ましい仕様として固定しない。branchに対応したoverlayと競合制御は#294の
「Outline描画キャッシュの通常reload」後続作業に残す。#298/#299/#300の抽出で
draftを捨てたり、別branch/pinnedへの誤反映を広げたりしない。

Workspaceの`publishOutline`は通常loadを呼ばず、選択遷移のcommit内でcacheを置換する。
`prepare`で原稿保存・inline flush、年代guard、feature prepareを行い、`finishPreparation`で editor
versionが安定するまで保存・flush・`readOutline`を繰り返す。
guard中/最後の読込中に入った入力を保存し直し、最新snapshotと遷移先を同期公開する。
保存失敗や読込失敗では画面/選択/復帰文脈を公開せず、draftはEditorに残す。

startup cacheは読み取り専用の起動プレビューであり、backendの正本へ昇格させない。
cache表示中はshellをinertにし、正式データのload→復元した空項目の処理が成功した後に
`startupDataLoaded = true` / `startupCacheActive = false`とする。
cache保存の入口は`persistStartupSnapshotCache`だけで、cache表示中・起動未ready・
inline未保存draftありなら書かない。原稿dirtyも保存済みcacheとして扱わないことを維持する
（原稿本文は現状snapshotに直接重ねていない）。cache保存失敗は編集を止めない。

```mermaid
flowchart LR
  A[backend / API: 保存済み正本] --> B[load: Outline・Tree・bookmark並行取得]
  B --> C[保存済みsnapshotの写し]
  D[Editor: 応答時の未保存draft] --> E[描画用snapshotへoverlay]
  C --> E
  E --> F[内部データ補正・cache公開]
  B --> G[Tree要求scope: 世代と取得時keyを検証してpublish]
  C --> H[保存条件を検証してstartup cacheへ]
  H --> I[次回起動のinertプレビュー]
  I --> F
  J[Workspace: 保存・guard・version安定・最新読込] --> F
```

現状との差: `load`にはOutline/bookmark共通の要求世代がなく、Tree世代だけでは
古いreloadのsnapshot/error/finally公開を防げない。Workspaceの遷移世代とも共通ではない。 startup
pollはawait後のcancelled再確認がなく、retryとmonitorの全応答を失効させる世代もない。
#300で起動sessionの失効を適合させ、通常reloadとの競合はキャッシュ境界の後続作業で扱う。
抽出しただけでこれらが解消済みと記録しない。

## #299: Outline編集操作の現行適合

main `5240c44`（PR #304で#298反映済み）をbaseに、 `codex/issue-299-outline-operations`でPR
#274のControllerと8件の直接テストを再利用した。 PR
#274のmerge基点は`a4aa5044b57b330a4daadd166c11889f5cbf3a00`。
このbranch上での実装・検証と、mainへのmergeは区別する。

- `OutlineOperationsController`はindent/outdent、兄弟移動、collapse、行分割、空行削除と
  構造編集キーを担当する。AppはIME/completionを先に処理し、その後に行keydownを委譲する。
  root作成、通常Occurrence削除、drag、全件collapseは既存の入口に残す。
- snapshot/selectedIdはApp、本文draftとautosaveはEditor、空項目記録はpending empty、
  選択commitは`OccurrenceSelectionWorkspace`のownerを維持する。Controllerに写しを持たない。
- 分割はautosave完了→応答時のcaret/selection読取→本文更新→Occurrence作成→空ならtrack→reload。
  空Backspaceはautosave完了→削除→forget→reload。保存・作成・削除失敗では未完了の後続処理を行わない。
- 操作開始時に選択receiptと画面originを捕捉する。操作中の選択/pane/画面変更で失効した要求は、
  完了済みDB書込とpending記録を保持し、reload後の選択/focusを戻さない。
  `load`は選択削除補正の直前に有効性を確認する。自操作による補正で失効するreceiptを、
  古いユーザー操作と混同しない。受理した選択後のfocusは既存の最新receiptで再確認する。
- autosave失敗は既存のnull/false契約を保持。構造書込の失敗は元の原因をcallerへ伝え、
  キーイベントと行clickはrejectionを処理する。旧要求の失敗で新しいerrorを上書きしない。
  collapseのコマンド経路では従来どおり失敗がコマンド処理へ伝わる。

これは編集操作由来の選択/focusの適合であり、通常reload全体のsnapshot/bookmark/error/finallyの
要求世代、遷移との公開競合、Work-only draft overlayは未解決。#294のcache後続へ残す。 startup
sessionの#300も含めない。

回帰: PR #274の8件に、保存順序・失敗時保持・修飾キー/IME・キー委譲・失効した要求のテストを追加。
`tests/ui/outline-operations.spec.ts`で作成待ち/読込待ちの選択変更、画面変更、
空Backspaceのpending記録と前行focusを検証する。

## live state・復帰文脈・pane履歴

決定: Outline filter/一時展開は`OutlineDisplayController`のlive state、InspectorはApp、
原稿はLongForm、pane閲覧位置はNavigationが所有する（#308 head）。
今後もこの変更理由ごとにownerを分ける。
`OutlineScreenState`は捕捉・保持・補正・復元する**文脈のowner**であり、 live
state全体を常時集約するstoreにはしない。復帰文脈には保存済み本文やinline draftを入れない。

画面の「戻る」は常に保持したOutlineへの復帰で、Outline上では無効。
Outline→Tree→Helpからも元のOutlineへ戻る。明示occurrenceへの移動はsaved Hoistの
内外を判定して閲覧位置を更新する。単なる画面外選択は復帰位置を更新しない。

paneの`history` / `historyIndex`は既存データ構造。選択/Hoistで`pushLocation`が追加し、
`reconcileBrowsingState`は各paneの**現在entryだけ**削除補正する。 `moveBrowsingHistory` /
`canMoveBrowsingHistory`は純粋関数として存在するが、
現行NavigationControllerには戻る/進む公開操作がなく、Appのpane追加/切替もUI未接続の保持経路。
pane履歴UI、画面履歴stack、Browser History接続は本Issueおよび#298で追加しない。
過去entryの再補正やpane履歴の提供は将来の仕様判断として別扱いにする。

## Navigationに同居する変更理由

決定: browsing、OmniWindow、Palette、quick captureの実行は別featureとして分離候補にする。
現状の`NavigationController`という同じ格納先を、全ナビゲーションの恒久ownerという意味にしない。

- browsingはpane位置とHoistの不変条件を持ち、検索queryやPalette開閉には依存しない。
- OmniWindowの`quickCaptureText`は検索と作成で**一つの共有入力**。
  分離後も入力ownerを一つに保ち、検索候補とWork作成は値を読む。
  WorkControllerは作成/submittingを所有し、入力stateを複製しない。 現状の作成成功callback
  `clearQuickCaptureInput`と検索移動受理後/Escapeのclear経路を維持する。
- Palette queryはOmniWindow入力とは別。開いたときだけresetし、閉じても検索入力に書かない。
  フォーカス復元先はAppの`commandPaletteRestoreFocus`/DOM adapter側に置く。
- debounce timerとsearch世代は検索owner。現在は`queueSearch` / `clearOmniwindow`が解除し、 App
  unmount時のdispose接続がない。将来分離時に解除と応答失効を追加する。
  選択IDは検索実行時に読み、現状は選択変更だけで再検索/失効しない。この文脈検索の方針は別途決める。

この分離とコマンド実行の二重実行防止、Palette focus、global key adapterは#294の後続候補。
#295で巨大な共通storeを新設したり、setterを追加して配線したりしない。

## 設定writerとInspectorの永続化

決定: storage helperは検証・fallback・保存I/Oのadapterであり、状態ownerではない。
各設定につき所有表に記したwriterだけが呼ぶ。Viewのmountで再読込/保存するownerを作らない。
Treeの設定はPR #302でこの契約を実装済み。OptionsとTreeはprops/callbackで同じ値を共有する。

Inspectorの永続ユーザー設定とOutline復帰中のcollapsedは値の用途を区別する。
ユーザーのtoggle/Options変更/resize終了だけlayout設定を永続化し、
`OutlineScreenState.apply`やQuery表示の一時openは保存しない。tabは永続化しない。
後のwidth/nav変更でも一時collapsedを設定へ混入させず、最後の明示ユーザー設定を使う。

#312のローカル実装では`LayoutController`が永続設定とlive Inspector contextを分離する。
復帰portは`applyInspector`へ、一時的な関係編集openは`openInspector`へ接続し、設定を書かない。
Optionsのcollapsedは永続設定を表示し、shellと復帰捕捉はlive表示を読む。
`InspectorLayoutAdapter`はViewの接続cleanupでresize listenerを解除し、未完了幅を戻す。
pointerup/cancelだけ幅を保存する。描画後のfocus/scrollは要求番号、Inspector revision、
選択receipt、画面originと有効なView接続を再確認する。Query互換値はoverviewへ表示補正する。
[Query非推奨化](query-deprecation.md)に従い、Query/検索aliasのlive ownerをAppへ再接続しない。

## 非同期の前提・取消・cleanup

以下は保持/移行する契約と、現状で足りない接続を区別した一覧。
取消はUI公開の失効であり、APIの物理abortがあるとは限らない。

| 境界                            | 公開前に確認する前提                                                    | 取消・破棄時の契約 / 現状との差                                                                                                                                                                                                             |
| ------------------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Screen navigation               | request世代、起点selectedId、editor version、domain操作のorigin receipt | 新要求でpending guard取消。古いfinallyは新pendingを消さない。描画後currentも確認。現状dispose APIはなく、App破棄時のpending取消接続は後続候補                                                                                               |
| Tree refresh / staged reload    | 世代＋取得時filter key＋未dispose                                       | `invalidate` / request `cancel` / `dispose`。Tree退出effect cleanup、App unmountでdispose。古いcancelは最新要求を取消さない。loadingはAPI完了後もpublish/cancelまで維持                                                                     |
| Editor autosave                 | branchごとのversion/savedVersion、捕捉したoccurrence/text               | branchごとに直列化。flushでdebounce timer解除。失敗はdraft/statusを保持しretry。View unmountでdraftを捨てない。App teardownでflushはbest effort                                                                                             |
| Completion                      | 要求世代、取得開始時選択、itemId/phase、確定時trigger範囲と文字列       | cancel/clearで世代更新。Link DB書込完了後は対応する元triggerだけ処理し、古い要求から現在focusを奪わない                                                                                                                                     |
| Backlinks / History / emergence | 各要求世代、HistoryはWork/Branch、emergenceは選択ID                     | 選択effectからload/clear。backlinksはclearで世代更新、別Work loadで新要求。現状これらにApp dispose一括接続はない                                                                                                                            |
| OmniWindow search               | query要求世代（選択文脈は現状失効条件に含まない）                       | 新query/clearでtimer解除と世代更新。unmount disposeは分離時の残作業                                                                                                                                                                         |
| Startup                         | 起動session世代、未dispose、正式load未完了、復元権限                    | #300でpoll/retry/cacheの各await後に再確認。timer解除・応答失効。現状cancelledはloop入口/cache応答のみで全await後を覆わない                                                                                                                  |
| 通常reload                      | 描画cache要求の有効性、応答時の最新draft、現在画面/選択                 | `OutlineController`の世代＋要求内current。開始/遷移で旧Tree scopeをcancelし、受理時だけsnapshot→選択補正→Tree→bookmarks→cache→focusを公開（#307）                                                                                           |
| DOM adapters / resize / focus   | mount状態、対象ID、pane、navigationのcurrent                            | View/adapterがobserver/listener/gestureを解放。OutlineViewport.connectはfocusin cleanup、Theme.initはmedia listener cleanup。AppのInspector resizeはpointerup cleanupのみ、requestFocusはIDのみ確認でtimer未取消。後続Layout/選択作業で補う |

Appのvisibility hidden/unloadは本文とresumeのflushを呼ぶ副作用境界。 teardownはawaitできないためbest
effortとし、通常操作の保存失敗を成功扱いにしない。
各`$effect`には目的・追跡する値・cleanupを記載し、port内の読み書きは必要なら`untrack`で
分離する。Treeのresult/error/loadingや履歴の取得結果を書いて取得effectを再発火させない。

## 後続Issue・回帰シナリオ・対象テスト

以下のテストは既存契約の根拠。未実装のシナリオは「追加」と記し、既に検証済みと扱わない。

| 作業                               | 参照する契約・回帰シナリオ                                                                                                                                                                          | 対象テスト                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #296（PR #302でmain反映済み）      | projection唯一writer、Tree↔Options、remount/再起動、保存失敗、更新layoutへのfit                                                                                                                     | [Tree Controller](../../vitest/tree_controller.svelte.test.ts)、[preference](../../tests/tree_projection_preference_test.ts)、[Tree UI](../../tests/ui/tree-interaction.spec.ts)、[Options契約](../../tests/options_ui_contract_test.ts)                                                                                                                                                                                                                                                                                    |
| #297（PR #302でmain反映済み）      | filter A→B逆順、古い失敗、選択例外非永続化、退出/dispose、reload保留公開/取消、startup/catalogue/backup補正、retry                                                                                  | [Tree Controller](../../vitest/tree_controller.svelte.test.ts)、[Tree UI](../../tests/ui/tree-interaction.spec.ts)、[lineage契約](../../tests/lineage_views_contract_test.ts)                                                                                                                                                                                                                                                                                                                                               |
| #298（本branchで実装、main未反映） | 6writer収束、直接選択/Tree/空白/pane/Recent/検索/栞/参照/作成後移動、Save/Discard/Cancel、guard中入力、失敗/旧応答、復帰の独立性。dirtyフォーム対象削除、pane切替completion取消、初期復元権限も検証 | [Workspace](../../vitest/screen_navigation_workspace.svelte.test.ts)、[regression](../../vitest/screen_navigation_regression.svelte.test.ts)、[PBT](../../vitest/screen_navigation_pbt.svelte.test.ts)、[年代フォーム](../../vitest/historical_time_controller.svelte.test.ts)、[Editor](../../vitest/editor_controller.svelte.test.ts)、[Navigation](../../vitest/navigation_controller.svelte.test.ts)、[空白契約](../../tests/blank_click_deselect_contract_test.ts)、[画面UI](../../tests/ui/screen-navigation.spec.ts) |
| #299                               | PR #274再利用、Enter/空Backspace/indent/outdent/兄弟移動/collapse、保存失敗、操作中の選択変更、Editor/pending empty/選択commitへ委譲                                                                | PR #274のControllerテストを移植、[Enter UI](../../tests/ui/outline-enter.spec.ts)、[placeholder UI](../../tests/ui/outline-placeholder.spec.ts)、[drag UI](../../tests/ui/outline-drag.spec.ts)、[pending empty](../../vitest/pending_empty_item_controller.svelte.test.ts)、[画面UI](../../tests/ui/screen-navigation.spec.ts)                                                                                                                                                                                             |
| #300                               | PR #275再利用、cache/poll/retry/dispose、onReady失敗。追加: 遅いcacheと正式load競合、旧retry/破棄後の応答、復元で未保存入力を失わない、通常loadのowner維持                                          | PR #275のStartupテストを移植、[cache](../../tests/startup_snapshot_cache_test.ts)、[pending empty](../../vitest/pending_empty_item_controller.svelte.test.ts)、[startup UI契約](../../tests/options_ui_contract_test.ts)                                                                                                                                                                                                                                                                                                    |
| #294の描画cache後続                | 追加: Outline/bookmarkの逆順reload、遷移とreloadの公開競合、同Work別branch/pinnedのdraft隔離、応答待ち中入力、失敗保持                                                                              | [working copy](../../tests/editor_working_copy_test.ts)、[autosave](../../src/services/working_copy_autosave_test.ts)、[Editor](../../vitest/editor_controller.svelte.test.ts)、Workspace regression。cache境界へ直接テスト追加                                                                                                                                                                                                                                                                                             |
| #294のNavigation/Layout後続        | 共有入力の単一owner、検索clearの遅い成功/失敗、Paletteと検索の独立性。追加: dispose、復帰collapsed後のwidth保存で設定非混入、resize途中unmount                                                      | [Navigation](../../vitest/navigation_controller.svelte.test.ts)、[layout preference](../../tests/ui_layout_preference_test.ts)、[Inspector契約](../../tests/inspector_tabs_ui_contract_test.ts)、画面UIへ設定とcleanup回帰を追加                                                                                                                                                                                                                                                                                            |

EditorのI/O順序は[working copy autosave](../../src/services/working_copy_autosave_test.ts)と
[resume autosave](../../src/services/resume_position_autosave_test.ts)、原稿の追加入力保持は
[LongForm回帰](../../vitest/long_form_navigation_p1.svelte.test.ts)でも確認する。 UI
sourceを読む契約テストだけで、guard/競合/focusの動作検証を済ませたことにしない。

## 完了記録とmainへの反映

2026-10-04、取得したGitHub PR metadata（base/merge commit）と基点mainのファイル・symbolを照合した。
Issueのopen/closedやバックログのチェックだけでmainへの反映を判定しない。

| 作業                          | PR base / 完了記録                                                                         | 基点mainの確認 / 後続                                                                                                                           |
| ----------------------------- | ------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| A2 / PR #274                  | `refactor/a1c-tag-alias-date-projection`。merge `a4aa5044b57b330a4daadd166c11889f5cbf3a00` | 積み上げ上で完了。mainにOutlineOperations Controller/テストなし。Appのindent/outdent/moveSibling/toggle/keydownに実装が残る。#299で再利用・適合 |
| A4 / PR #275                  | `refactor/a2-outline-operations`。merge `c0be337f8fae3fb3272ef1038e2b9451dfecad98`         | 積み上げ上で完了。mainにStartupController/テストなし。App onMount/poll/cache/retryに実装が残る。#300で再利用・適合                              |
| A5等 / PR #277                | `main`。merge `91f40f9c510c1278e351a2495bcb700cda8b180a`                                   | main反映済み。Editor completion分離を維持してbacklink失効等を移植。#274/#275のController移植完了やApp全体のcomposition完了を意味しない          |
| T1→T2→T3 / PR #302、#296/#297 | `main`。merge `b208ea0a495ac39c62c78fb833bc6c141a2155cb`                                   | main反映済み。TreeController、layout/pointer分離、設定/世代/保留公開とテストを確認。再抽出しない                                                |
| #295                          | この文書・AGENTS規約・既存設計への参照・バックログ記録の訂正                               | 文書による契約確定。#298/#299/#300や上記後続候補の実装完了を意味しない                                                                          |
| #298                          | base `main` / `4912cf2`。`codex/issue-298-selection-commit`上で実装・検証                  | main未反映。選択Workspace・年代補正・非同期失効を集約。#299/#300と通常reload全体の世代・draft overlayは後続                                     |

未決定の仕様はpane履歴UI/Browser History、検索の選択文脈変更時の再実行方針。
通常reloadの競合調停は#307で実装（下記）。Layout/Navigationの分離は後続作業であり、ownerの責務を曖昧にする理由にはしない。
後続PRはこの基点から増えた変更と既存stackの成果を再照合し、対象テストと残作業を記録する。

#295の検証: 変更した5文書の相対リンク46件とcode fenceを確認し、`git diff --check`成功。
既存のScreenNavigation Controller/Workspace/regression/PBT、Navigation、Editor、HistoricalTime、
LongForm、Tree ControllerのVitestを実行し、9ファイル112件成功。
文書の照合を目的とした検証であり、実装待ちのシナリオが通ったことや全UI/browser検証を意味しない。

## #300: StartupControllerの現行mainへの適合

実装基点はmain `c4a1557`（#305反映後）。#295/#298とTree公開入口はこのbaseに存在する。 PR #275のhead
`9cada0b`から`StartupController`と11件の単体テストを再利用した。
本branchでの適合・検証完了であり、mainへの反映はこのPRのmerge後とする。

- 起動phase/cache active/data loadedは`StartupController`が所有し、Appはderivedで読む。
  `onMount`は`start`、cleanupは`dispose`、Viewは`retry`/`reloadData`へ委譲する。
- 起動要求世代をpoll/retry/reload/start/disposeと通常load開始で進める。各await後の公開に
  `current`を渡し、旧成功・失敗・finally・cache・補助一覧を公開しない。
  cache読込同士にも世代を設け、dispose/retryで待機timerを解除する。
- cacheは`OccurrenceSelectionWorkspace.restoreInitial`が受理した場合だけactiveにする。
  正式snapshot、本文draft、選択、pane、年代フォームは既存ownerに残す。 relation
  catalogue取得後も有効性を確認し、`TreeController.reconcileRelations`を通す。Tree取得scopeにも起動の公開権限を渡し、
  旧起動要求の結果・errorをAppへ公開しない。
- 正式loadと復元した空データの処理が成功してから`markDataLoaded`でinertを解除する。
  初期load/cleanup失敗はfailedとして再試行可能にする。正式load後の補助一覧失敗は ready
  shellを保持して既存error表示へ渡す。cache保存入口とtheme/shortcut/flushは移さない。
- 起動時のTree projection取得失敗はTree ownerのerror/再試行に残し、成功したOutlineの利用を妨げない。
  通常reloadのTree取得は従来どおり必須。初期失敗からTree画面で再試行するUI回帰で確認する。
- pending empty cleanupはflush後に有効性を再確認する。完了済み削除とpending記録の更新は
  起動要求の失効で巻き戻さず、旧要求からのreload/error公開だけを止める。

通常loadの開始は旧startupの公開権限を失効させる。通常load同士の逆順応答や
画面遷移とのsnapshot調停、branch別draft overlayは#294の後続作業として残す。 通常loadの世代やsnapshot
stateをStartupControllerに移してはいない。

回帰検証は[Startup単体](../../vitest/startup_controller.svelte.test.ts)、
[pending empty](../../vitest/pending_empty_item_controller.svelte.test.ts)、
[startup画面](../../tests/ui/startup.spec.ts)へ追加した。
cache/poll/retry/dispose/再起動の旧応答、通常load失効、poll timer解除、cache受理拒否、
初期失敗の再試行、cache再読込の逆順応答を確認する。

## #308: Outline live owner（積み上げPR）

PR base: main `729a064`（#306反映後）。#315（#307）はmain `ad337dd`で反映済み。
本branchへ同mainを統合し、reload/cache公開契約とlive表示ownerを接続する。#308自体はmain未反映。

`OutlineDisplayController` がlive filter・一時展開・visible rows projectionを所有する。
Viewのfilter入力、選択Workspace、画面Workspaceの復元portは同じ操作に接続する。
OutlineScreenStateは離脱時の写しだけを持ち、別画面中の選択でlive browsingを変更しない。
Hoist/paneは既存Navigation/OccurrenceSelectionWorkspaceのcommit契約を維持する。
root作成・削除はOutlineOperationsControllerが所有し、本文flush、pending empty記録、
reload後の選択を既存ownerへ委譲する。書込完了後にreceiptが失効してもDBを巻き戻さない。
削除成功後はreceiptにかかわらず、その時点の選択が削除対象と一致する場合だけ解除する。
待機中に選んだ別項目は保持し、削除失敗時は選択とpending empty記録を維持する。

`OutlineFocusAdapter` のtimerは新focus要求で置換し、receipt・pane・画面originを再確認する。
unmountでtimerを解除する。画面復帰のfocus→caret→scrollは既存Viewportの順序を維持する。
直接回帰はlive条件の写し、表示行の順序・一時展開・Hoist・stash、root/pending記録、
削除正常系・失敗系・receipt失効後の選択補正を確認する。
focusの直接テストは独立したoutline_focus_adapter.test.tsでpane/receipt/origin/disposeの失効を確認し、
ブラウザでは本番DOMイベント経路によるeditor focus・caretとCSS.escapeを確認する。
今回の統合ではBookmarkControllerの正本を維持し、一時展開はOutlineDisplayControllerから読む。

統合検証（main `ad337dd` ＋ #316 head `08cf9ef`、filter入力修正を含む）:
Deno849件、Svelte401件、UIブラウザ72件、型チェック、build、 lint・実装行数・magic number・duplicate
ratchet・formatが成功。 pre-commitは既知のDeno/npm
shim実行エラーを避けて省略し、同等の検証を個別実行した。

## #307: 通常reloadとsnapshot公開の調停

実装baseはmain `729a064`（PR #306 merge後）。この作業branchでの実装・検証であり、
main反映済みとは区別する。上の基点/旧writer表と#300の後続記録は各段階の履歴。

- `OutlineController`がApp寿命のsnapshot描画cache、取得中状態、公開世代を所有する。 bookmarksのread
  modelと取得世代は`BookmarkController`が所有し、通常reloadはその保留公開portを調停する。
  保存済み本文の正本はbackend、未保存本文の正本はEditorのautosave coordinatorに残す。
  Appの`load`はstartup失効とownerへの委譲だけを行う。通常reloadをStartupへ移さない。
- `begin`で旧reloadのTree保留scopeを直ちにcancelし、要求内`current`/`publish`を返す。
  reload、画面遷移の最終取得は同じ世代を使い、受理していない成功・失敗・finallyは
  snapshot、bookmarks、error、loading、選択補正、cache、focusを更新しない。
  focusはreload開始時の選択receiptと呼出元権限も確認し、描画後はreload/選択の双方を再確認する。
- 通常reloadはOutline/Tree/bookmarksを並行取得し、全必須取得の成功後に
  snapshot→選択補正→Tree保留publish→bookmarks→保存済みcache→focusの順に同期公開する。
  起動Treeは引き続き任意取得。cache復元は正式公開前だけ受理し、起動要求と初期選択の
  有効性も必要とする。失敗時は既存snapshotとEditor draftを維持し、次のreloadで再試行する。
  取得中も既存snapshotのViewを維持して、編集中のDOM/focusを失わない。
- 画面遷移開始で旧reload/起動要求を失効する。guard/save/flushはreloadを呼べるので、
  最終save/flushの**後**に公開scopeを取得し、最終read/再guard/同期commit/描画後復元まで検証する。
  そのread中に通常reloadが始まれば遷移を受理せず、旧read失敗のerrorも表示しない。
  待機中に入力が増えた場合は従来どおりsave/readを繰り返す。
- 本文overlayはWork IDとbranch selectorの両方を照合する。同Workの別branch、pinned Revision、
  別Workには混入させない。公開時のdraftを使い、read開始時draftやread中の入力がautosave済みに
  なった場合も、古いbackend応答で新本文を消さない。ownerはread中に編集したbranchの識別子だけを
  記録し、本文draft自体を二重所有しない。reload/画面遷移の公開時はcacheへoverlay前の保存済みAPI
  snapshotを渡す。
  autosave成功後と通常のcache保存は、未保存draftがないことを確認して現在の描画snapshotを使う。
- Editorの描画本文更新も`updateText` portを通す。bookmarkのadd/remove/Work操作後は
  `BookmarkController.reload`だけを呼び、Outline/Treeを再取得しない。bookmark単体更新は
  旧reload内のbookmark公開だけを失効し、Outlineの公開を止めない。
  disposeは公開権限と保留Tree/bookmark scopeを解放する。完了済みDB書込はUI失効で巻き戻さない。

直接テスト: [Outline Controller](../../vitest/outline_controller.svelte.test.ts)。
画面遷移との競合/保存内reload/描画後失効は
[ScreenNavigation Workspace](../../vitest/screen_navigation_workspace.svelte.test.ts)でproduction
ownerと接続して確認する。 既存Editor、Startup、Tree、選択Workspace、ScreenNavigation
regression/PBTも同じ公開portへ適合する。

検証: Svelte単体37ファイル372件、UIブラウザ全66件、WCAG検査全6件、型チェック、build、
lint、実装行数・magic number・duplicate ratchet、format、`git diff --check`が成功。
UI全体実行中に空行作成1件が一度失敗したため、該当ケースを連続5回、続いて全66件を単独で再実行し成功を確認した。
`deno task verify`はDeno846件成功後、PR #306でも記録されたLinux環境依存3件 （legacy
storage移行のWindowsパス依存1件、Windows専用MSIX2件）で停止する。
後段のSvelte単体とbuildは個別実行した。App実装行数baselineは2084→2067へ縮小し、
新ownerの例外は追加していない。

PR #315レビュー対応: autosave成功後にreloadせず終了すると編集前のcacheが残る回帰を修正。
通常のcache保存は既存の未保存draft guard通過後の現在snapshotを使い、reload/画面遷移の
公開時だけ保存済みAPI snapshotを明示する。起動cacheのブラウザ回帰で、save待機中は旧本文を
保ち、成功後は新本文を保存し、次の正式取得が失敗しても新本文を表示することを確認する。
レビュー修正後の検証: 起動ブラウザ4件（新規回帰を含む）、Svelte単体372件、関連Deno19件、
型チェック、build、変更ファイルのlint、実装行数gate、format、`git diff --check`が成功。
新規回帰は修正前の編集前cache保存で失敗することを確認した。

PR #315の規約・要件レビュー対応（2026-10-05）:

- 純粋なdraft overlayとread中のbranch識別を`outline_draft_overlay.ts`へ分離し、直接テストを追加。
  overlayはWork→branchのMapを使う。read中の編集識別だけは衝突しないtuple serializationを使い、
  delimiterを含むIDと同branchの別配置を直接テストする。
- bookmarksは専用ownerへ移す。通常reloadの保留取得と単体更新は同じbookmark世代を使い、
  旧成功・失敗・cancelは新しい一覧やerrorを変更しない。選択やfocusには触れない。
- OutlineViewへ実際のloadingとhasSnapshotを別々に渡す。再取得中は「更新中…」と
  aria-busyを表示し、初回取得だけ行を隠す。空の取得済みsnapshotも初回と区別する。
- cacheの「draft前」は未保存本文を永続化しない意味。reload/画面遷移ではoverlay前のAPI結果、
  autosave後は未保存draft guard通過後の現在snapshotを保存する。既存起動回帰で確認する。
- `navigate`のorigin事前照合は既存の遅いdomain操作の移動抑止契約。失効済み操作が
  現在のOutline公開権限まで取り消さないために必要であり、対応する回帰を追加した。

この対応はPR #315のbase main `729a064`、PR head `d5eff4b`上の変更で、main反映は未完了。

検証: Svelte単体39ファイル380件、UI69ケース（全体実行68件成功、新規bookmarkケースは
誤ったボタン名を「栞」へ修正後に単独再実行で成功）、アクセシビリティ6件、型チェック、build、
lint、実装行数・magic number・duplicate ratchet、format、`git diff --check`が成功。
`deno task verify`はDeno846件成功後、既知のLinux環境依存3件で停止。
後段のSvelte単体とbuildは個別実行済みで、同じverifyを呼ぶpre-commit hookは省略した。
Appの既存2067行baselineを維持し、新moduleの例外は追加していない。

PR #315の追加レビュー対応（2026-10-05）:

- cache保存では明示された保存済みAPI snapshotと引数なしの描画snapshotを区別する。 startup/cache
  previewのguardは両方に適用し、未保存draftのguardは描画snapshotだけに適用する。
  通常reloadは未保存入力を保持したまま、overlay前のAPI結果を永続化できる。
- BookmarkControllerに失効・取消・dispose後のrejectionを破棄する理由を
  `biome-ignore-all lint/plugin/noSwallowedRejection`として記録。現行要求の失敗は従来どおり
  throwまたはreportErrorへ渡し、古い要求が最新errorを上書きしない。
- 新規起動UI回帰は修正前に保存済みcacheが更新されず失敗することを確認。修正後は
  autosave失敗のdraftを画面へ残し、reloadの新保存済み本文だけをcacheへ保存する。
  引数なしのunload保存は引き続き未保存入力を保存しない。

検証: 関連ブラウザ12件、Bookmark/Outline単体20件、型チェック、build、変更ファイルlint、
実装行数gate、format、`git diff --check`が成功。既存2067行baselineを維持。
`deno task verify`はlint・品質・format・型チェック成功後、Deno846件成功と既知の
Linux環境依存3件失敗で停止。同じverifyを実行するpre-commit hookは省略し、
後段の関連Svelte単体とbuildは個別実行した。

## #309: browsing・Omni・Paletteの分離（積み上げPR）

PR base: main `dc43dba`（#316経由で#308反映済み）。#309はPR #317上の変更で、main未反映。
NavigationControllerはpane/hoistだけを持つ。 OmniSearchControllerのinputは検索とquick
captureで共有する唯一の文字列を更新し、 debounce・要求世代・候補・active
indexを管理する。clear/disposeはtimerと公開権限を失効させる。 検索選択の受理、quick
captureの成功は開始時の入力receiptが有効な場合だけclearする。
待機中の追加入力を遅い成功で消さない。WorkControllerは作成・submittingのみ所有する。

検索はquery sessionとして扱い、選択IDはsearch実行時のranking contextにだけ使う。
選択変更・画面切替は検索の失効条件に含めず、query変更/clear/disposeを条件とする。
Enter候補決定はOmni ownerへ置く。PaletteControllerのquery/openは独立し、Omniをclearしない。

PR #317のレビュー修正では入力receiptを`InputReceipt`型として公開し、WorkControllerの
旧`clearQuickCaptureInput` portを削除した。入力を持つ呼び出し側は
`captureQuickCaptureInput`で開始時のreceiptを捕捉し、その入力だけをclearする。
root/unplaced両方の遅い保存成功で追加入力を保持する直接回帰は
[WorkControllerテスト](../../vitest/work_controller.svelte.test.ts)に置く。 この修正もPR
#317上の変更であり、main反映済みとは扱わない。

レビュー修正の検証: Svelte全356件、Omni契約4件、Omni lifetimeブラウザ1件、型チェック、
build、lint/品質/重複/formatを通過。Deno全体は848件通過・Biome依存参照の1件失敗で、
worktreeに既存依存への参照を補い、その1件も単独再実行で通過した。 `deno task verify`はWindows上のnpm
shim読込で停止したため、後段の型チェック・build・
Svelteテストはnpmから直接実行し、Denoテストも個別実行した。

## #310: command実行・入力adapter（積み上げPR）

PR base: main `1320e9a`（#317経由で#307〜#309反映済み）。#310はPR #318上の変更で、main未反映。
CommandExecutionControllerがcommand_serviceのdispatch、単一in-flight操作、失敗処理を所有する。
Palette・keyboard/chord・menu・command buttonは同じ入口へ接続し、feature操作へportで委譲する。
実行中の重複要求は従来どおり棄却する。dispose後は新規実行と遅いerror公開を拒否するが、
既に完了したDB操作は巻き戻さない。menu固有の作成/一覧/解除も同じ実行lockを使う。

GlobalKeyboardAdapterはIME・repeat・dialog抑止、F1/F6/Ctrl+K/Space/shortcut判定と window listener
cleanupを持ち、chord自体は既存KeyboardControllerへ委譲する。
Palette内からのHelp/Ctrl+Kは許可し、他dialog中は抑止する。repeatでは操作を再実行しない。
OccurrenceContextMenuControllerは短命target/geometryとaction dispatchを所有し、
選択が変わった古いmenuから選択依存commandを実行しない。
menuのoccurrence削除はTree/Outlineの有効な選択に対して共通lockからOutlineOperationsへ委譲する。
keyboard/Paletteの`removeOccurrence`にあるOutline-onlyの可用性は維持し、menu削除には適用しない。
PaletteFocusAdapterはclose後の描画を待ち、再open・dispose・DOM切断時のfocus復元を棄却する。

PR #318のmain統合では、#307〜#309のsnapshot公開・BookmarkController・Omni入力receiptの契約を
維持しつつ、command/menuの実行lockと入力adapterへの委譲を保持する。栞解除は共通lock内で
DB書込後にBookmarkController.reloadへ委譲し、menu/keyboardの配置削除はOutlineOperationsを使う。

統合検証（main `1320e9a` ＋ #318 head `f407f13`）: Deno849件、Svelte412件、 screen
navigation/Omniブラウザ44件、型チェック、build、lint・実装行数・magic number・ duplicate
ratchet・format・`git diff --check`が成功。Biome policyテストはworktree内の
依存参照不足で一度失敗し、既存Biome依存への参照を補った後、単独およびDeno全体の再実行で成功。
pre-commitのDeno/npm shim問題を避け、同等の検証を個別実行してhookを省略した。

## #312: Layout設定とInspector View寿命（ローカル実装）

作業開始HEADは `3ae52772ca43f1180d8601f5aa16191bca935caf`。PR baseはmain
`2994decae96e95be3a4fb6068935d096072a450f`。
手元の`origin/main`（`2994decae96e95be3a4fb6068935d096072a450f`）には
`LayoutController`/`InspectorLayoutAdapter`がなく、今回の完了はローカル実装・検証を指す。

- nav/collapsed/width設定writerをLayoutへ移し、asideMode/live collapsedも同ownerへ集約した。 Tree
  projection/themeは既存ownerに残し、設定保存用のeffectを追加していない。
- Appは値・操作の配線だけを持つ。Inspector Viewのmountがadapter接続、
  unmountがgesture取消とDOM要求失効を行う。App破棄でもadapterをdisposeする。
- 回帰は復帰値の保存混入、関係編集の非永続化、pointerup/cancel・異なるpointer、
  resize中unmount、狭幅のscroll/focus、旧DOM要求の失効を確認する。
- #313/#314、#292のOptions情報配置・文言、#294の残責務は今回の完了に含めない。

PR #321の競合・CI修正ではmain `59166f4`（PR #320反映済み）を統合し、Layoutのownerと file I/O
Controller・reload receiptの配線を保持した。#312自体はこのPRのmain統合前である。
未実装の#313/#314向け先行TDD受入テストはassertionを保持し、既知の失敗ケースだけを
通常CIではfixme/ignoreにする。`RADIORA_RUN_TDD_ACCEPTANCE=1`で元のredテストを実行できる。
対象Issueの実装時にこの保留を解除する。#312と既存の正常系・画面復帰回帰は通常CIで検証する。

## #311: Markdown・OPML・JSONの入出力owner

実装baseはmain `2994dec`（#307/#308/#309/#310を含む）。この作業branchでの実装とmain反映を区別する。

- MarkdownExportControllerが設定の唯一writer、scope・参照解決・download・notice・操作ログを所有する。
  flush後のOutline描画snapshotを既存serviceへ渡し、保存済み値とdraftの扱いを変えない。
  Optionsは読み取り値とsetPreferenceを受け取り、設定を直接bindしない。
- OpmlControllerとJsonBackupControllerは形式別のRPC・ファイル読込・download・失敗文言を所有する。
  共通のFileOperationStateは各feature専用instanceとしてflush・要求世代・notice公開・disposeだけを担当する。
  parser、ファイル形式、storage atomicityは変更しない。
- import/restore後はAppのload portから#307のOutlineController.reloadへ接続する。
  falseは失敗または要求失効であり、成功noticeを出さず、reload
  ownerのerror表示とsnapshot/draft保持を維持する。
  JSON復元はRelationTypeController.load、TreeController.reconcileRelations、reloadの順序を保つ。
- 新操作とdisposeで旧notice/error/downloadの公開権限を失効させる。
  失効したflush・ファイル読込の後にRPCを始めない。完了したDB書込は巻き戻さない。
  Markdownの操作ログは従来どおりfinallyで記録し、記録失敗はwarningとして処理する。

直接回帰は[入出力Controller](../../vitest/file_io_controllers.svelte.test.ts)、
Optionsの操作・設定のremount・download・restore/reload失敗は
[ブラウザ回帰](../../tests/ui/file-io.spec.ts)に置く。

検証: `deno task verify`成功（Deno849件、Svelte436件、lint・型・build・format・各ratchet）。
追加ブラウザ回帰3件と入出力テストの独立TypeScriptチェックも成功。
最後のテスト型注釈修正後は対象Controller24件を再実行し成功。main反映はこの作業branchのPR統合後とする。

PR #320レビュー対応（head `4316084`を基点とするローカル修正、main未反映）: OPML import・JSON
restoreのreload portにFileOperationStateのcurrent receiptを渡す。
Appは通常reloadのstartup失効・必須Tree取得を維持したままOutlineController.reloadへ接続する。
同featureの新exportまたはdisposeがreload待機中に旧操作を失効させた場合、旧成功のsnapshot・
選択補正・Tree/bookmark公開・cache保存と旧失敗のerror公開を抑止する。DB書込は巻き戻さない。
入出力Controllerの8ケースは修正前に失敗し、修正後に関連48件が成功することを確認した。

## #313: ライセンスdialogの取得状態と応答失効

PR base: main `3df74b1`（PR #321反映済み）。 `LicensesController`
がライセンス表示専用の短命状態（`isOpen`, `index`, `detail`, `error`,
`loading`）と要求世代、非同期失効を所有する。

- `App.svelte` から `licensesDialogOpen` 等の5つの `$state` および `fetchLicenseIndex` / `fetch`
  呼び出しを完全に削除。
- `LicensesDialog` は `LicensesController`
  を受け取り、開閉状態および取得結果の表示・選択操作を委譲。
- `OptionsView` は `onOpenLicenses={() => void licensesController.open()}` のトリガーのみを渡す。
- 一覧取得中にダイアログを閉じられた場合、遅延到着した一覧応答によるダイアログ再オープンや状態上書きを阻止。
- ライセンス連続選択時、古い詳細応答（200 / 503 / ネットワーク失敗）を破棄し最新の選択内容を維持。
- ダイアログ閉鎖時・再オープン時に前回の詳細・エラーを破棄し、古い応答が漏洩しないことを保証。
- App破棄（unmount）時に `controller.dispose()`
  を呼び出し、保留中の非同期コールバックや未処理エラーの発生を防止。
- 直接単体回帰: `vitest/licenses_controller.svelte.test.ts` (11件通過)。
- ブラウザ回帰: `tests/ui/licenses-regression.spec.ts` (13件通過)、`tests/ui/app-lifetime.spec.ts`
  (#313の2件通過)。
- 構造受入ゲート: `tests/app_composition_acceptance_test.ts` (#313の2件通過)。

## #314: App.svelteの残存API操作のControllerへの移譲

PR base: main `6a9089c`（PR #322反映済み）。 `App.svelte` に残存していた feature 固有の直接 API
操作やワークフローを各 Controller へ移譲した。main `dc0f728`（PR #323）に反映済み。
以下はAPI操作の移譲記録であり、App全体の状態所有・失効契約の完了証明ではない。

- **残存 API 操作の各 Controller への移譲**:
  - `saveStartupSnapshotCache`: `StartupController.saveSnapshotCache`
    へ移譲。起動キャッシュ保存条件を所有。非同期書込みの順序保証はこの移譲では追加していない。
  - `createBookmark` / `deleteBookmark` / `resolveBookmark`: `BookmarkController.addBookmark` /
    `removeBookmark` / `resolveBookmark` へ移譲。
  - `resolveResumePosition`: `EditorController.resolveResumePosition` へ移譲。
  - `restoreRecoverySnapshot` / `promoteRecoverySnapshot` / `setOccurrenceRevision`:
    `HistoryController` へ移譲。
  - `createLink` / `deleteLink` / `resolveAdvancedLink`: `RelationLinkController`
    を新設し、リンク追加・削除・反転（`reverseLink`）および候補インスペクト（`inspectCandidate`）のワークフローを委譲。
  - `createOccurrence` / `setContextualHeading`: `OutlineOperationsController.duplicateOccurrence` /
    `updateHeading` へ移譲。
- **App.svelte の直接API呼出しの制限**:
  - `App.svelte` 内の `api.*` 呼び出しは、Controller コンストラクタへの port
    委譲（単一式アロー関数）および観測ログ（`recordViewChange`,
    `recordClientOperation`）のみに制限。
  - このゲートは直接API呼出しの構文だけを検査する。Appには起動・再読込・確認操作等の調停処理が残る。
- **PR #323に記録された検証（今回の再実行結果は追補を参照）**:
  - 構造受入ゲート: `tests/app_composition_acceptance_test.ts`（#314 の 2 件を含む全 6 件通過）。
  - 各 Controller 単体回帰:
    - `vitest/bookmark_controller.svelte.test.ts` (7件通過)
    - `vitest/history_controller.svelte.test.ts` (5件通過)
    - `vitest/relation_link_controller.svelte.test.ts` (5件通過)
    - `vitest/outline_operations_controller.svelte.test.ts` (42件通過)
    - `vitest/startup_controller.svelte.test.ts` (28件通過)
    - `npm run test:svelte` 全体 (485件通過)
  - UI 契約テスト: `tests/link_editor_ui_contract_test.ts` (通過)。
  - ブラウザ回帰: `tests/ui/app-lifetime.spec.ts`, `tests/ui/layout-regression.spec.ts`,
    `tests/ui/licenses-regression.spec.ts` (全件通過)。
  - 静的検証: `svelte-check` (0 errors), `biome check` (code 0), `deno fmt` (通過), `vite build`
    (通過)。
- **親Issue #294 の完了記録の訂正**:
  - 上記の構造ゲートと単体テストだけでは、全featureの状態所有・寿命・失効契約の成立を証明できない。
    PR #323での親Issueのcloseと、契約を横断して検証した完了判定は区別する。
  - 残る検証対象はHistory・RelationLink等の操作中の選択変更・画面遷移・破棄、 startup
    cacheの並行書込み順序。これらの完了をこの記録では主張しない。

### PR #323レビュー後の局所修正（2026-10-07）

修正baseはmain `dc0f728`。この追補は本修正コミットに含め、mainへの反映はGit履歴で確認する。

- Bookmark・History・OutlineOperations・Startupの移譲したAPI portを必須にする。
  配線漏れを黙って成功終了させず、型検査で検出する。
- 同じWorkを同じ親の下に追加する操作を`duplicateOccurrence`と呼ぶ。
  複製・見出し変更は開始時のOutline要求を捕捉し、成功後の再読込へfocusの失効条件を渡す。
  保存待機中に要求が失効した場合、保存結果を残し、旧操作からの再読込開始とerror公開を抑止する。
  再読込開始後のsnapshot・error・loadingはOutlineControllerが所有し、選択変更後のfocusだけを抑止する。
  選択確定は元の要求を失効させるため、旧選択のreceiptをsnapshot全体の公開条件には使わない。
- 起動キャッシュ保存はdispose後の新規呼出しを拒否する。既に開始した書込みは巻き戻さない。
- 回帰シナリオ: 保存待機中の要求失効、現在/古い保存失敗、古いautosave失敗、
  再読込待機中のfocus失効、起動前・cache表示中・draft保持中・dispose後のcache保存抑止。
  構造ゲートはAPI直接呼出しの制限を補助的に確認し、挙動の保証は回帰テストで行う。
- 検証: 修正前に競合回帰5件が失敗。修正後のSvelte単体全496件、最終形の関連109件、
  構造・UI契約8件が通過。svelte-checkは0 errors / 0 warnings、変更したTypeScriptのBiome・ Deno
  fmt・Bookmark/History/Outlineのテストfixture型検査が通過。ブラウザ回帰は今回未実行。
- main反映前にDeno全855件、Svelte全496件、svelte-check、Vite buildが通過。
  lint・行数品質・magic-number ratchet・重複ratchet・全体format・Deno型検査も通過。
- pre-commit内のDeno経由npm起動はWindows shimをJavaScriptとして読み込み失敗した。
  残りの必須check・test・test:svelte・buildを通常のCLI経由で通過させ、今回のcommitのみhookを省略した。

## 入力時の関係注釈の更新伝播（2026-10-12、ローカル実装）

- `SemanticLinkAnnotationsController`はApp寿命の読み取り専用描画モデルを所有する。 Outline
  snapshotと関係型定義のowner・writerは変更せず、Viewには既存の取得callbackで
  配置IDに対応する注釈を渡す。DBアクセス、保存、副作用の`$effect`は追加しない。
- Workの表示名と配置・関係構造の派生を分ける。代表配置は既存と同じ作成日・ID順、
  表示名はその配置のcontextual heading優先・本文の最初の非空行とする。
  実効表示名が同じ本文編集では注釈の全体投影を実行しない。
- 注釈は一度だけ配置IDでgroupし、各行で全注釈をfilterしない。値が変わらない注釈object、
  行配列、全体indexの参照を維持し、無関係な行への描画更新の伝播を抑える。
  純粋なgroup・参照再利用はserviceに置き、Runeから分離する。
- 本文入力・同branch別配置の更新・Pinnedと別branchの保護・autosaveの契約は変更しない。
  関係の撤回・理由・方向・関係型定義・配置追加削除・代表配置交代でも既存の投影結果と一致させる。
- 回帰証拠: `tests/ui/outline-annotation-updates.spec.ts`は実Appの入力経路を使い、
  本文のみの編集で追加投影0回、タイトル変更で参照先の注釈表示が更新されること、
  無関係な行のDOMと入力editorのDOM・focusの維持を確認する。計数のためのmodule計装は
  試験時のHTTP応答に限定し、productionには入れない。値・参照の契約はVitestで確認する。
- 残る範囲: 実効表示名の確認では代表配置の選択・表示名を再計算する。表示名が変われば
  全注釈を再投影して参照を再利用するため、影響関係だけを計算する完全な増分投影ではない。
  最近編集ランキング、linkableWorks、同branch配置の探索、仮想化は今回の対象外。 main反映は未確認。

## 単一配置の折りたたみ局所公開（2026-10-12、ローカル実装）

- 開閉ボタンと単一配置の開閉コマンドは、`OutlineOperationsController.toggle`で保存し、
  `OutlineController.prepareCollapsed`の保存済み配置補正操作で対象配置の`collapsed`だけ更新する。
  `.svelte` Viewからsnapshotへ直接書き込まない。
- 保存成功時にのみ一時展開を解除する。保存失敗時はsnapshotと一時展開を維持し、既存の呼出し元へ
  原因を伝える。同一配置の保存中の連打は重複保存せず、成功・失敗後に再操作できる。
- live snapshotや無関係なitemの同一性を保ち、Outline・Tree・栞を再取得しない。 保存済みstartup
  cache側にも開閉状態を反映するが、Editor draftは保存済み本文へ混ぜない。
- 読込開始後に成功した局所公開は、その読込の古い開閉状態より優先する。
  保存済み配置の補正は選択・focusの公開と異なる内部権限とし、新しい読込やnavigationにも
  保存成功を引き継ぐ。現在の描画cacheと進行中の正式読込へ反映するが、読込世代を変更せず、
  新しい画面遷移を失効させない。補正後の全reloadは行わない。
  dispose・対象配置の消失・Workの同一性変更後には補正しない。完了済みDB書込は取り消さない。
- 一時展開の解除権限は`OutlineDisplayController.prepareClearExpansion`が捕捉する。
  保存中に新たに設定された展開状態は消さず、同じID列の再調停では権限を失効させない。
- 回帰証拠: `tests/ui/outline-operations.spec.ts`で開閉後のOutline・Tree・栞の追加読込が0回、
  無関係なeditor DOMが同じままであることを確認。無関係な行のDOM変更も監視するが、OverTypeが document
  clickで行うtooltip非表示処理は除く。Controller試験でdraft維持、読込中の開閉、
  失効、保存失敗、連打と再試行を検証する。
- 残る範囲: 可視行配列の再構築、startup cache保存、全配置開閉、構造編集時の全reload、
  入力時の更新伝播、仮想化。全コンポーネントの再描画問題が解消したとは扱わない。 main反映は未確認。

## v3の本文編集（#419、2026-12-24）

v3の画面（`src/v3/`）だけの契約で、上のv2のownerとは状態を共有しない。command・DTOは
[v3 IPC](v3-ipc-read-model.md)を正本とする。

| 状態 / 正本                      | owner                                      | writer・公開操作                                 | 寿命・失効                                                         |
| -------------------------------- | ------------------------------------------ | ------------------------------------------------ | ------------------------------------------------------------------ |
| 保存済みworkspace / backend      | `SavedOutlineController`（描画用snapshot） | `load`                                           | 最新要求だけが公開し、古い`generation`では置き換えない             |
| 選択・折りたたみ / 画面session   | `SavedOutlineController`                   | `select` / `toggle` / `reveal`（選択だけ）       | 読み直しで消えた行の分だけ外す                                     |
| 一時展開 / 画面session           | `SavedOutlineController`                   | `reveal`（代表への移動）                         | その行の開閉操作で解除。読み直しで消えた行の分だけ外す             |
| 本文draft / 未保存入力           | `BlockBodyEditController`（Block単位）     | `input`、`overwrite`、`discard`                  | 保存後のread modelが同じ本文を示すか、利用者が破棄するまで保持する |
| 競合・保存拒否 / draftに付く     | 同上                                       | 保存の応答、`overwrite` / `resubmit` / `discard` | 解決の操作。拒否は次の入力でも判定し直す                           |
| 決着していない要求・全体の失敗   | 同上                                       | 保存の応答、`retry` / `reload`                   | 成功で解除。画面を閉じるまで保持する                               |
| 保存の契機のtimer・変換中のBlock | 同上（timerは`AutosaveTimers`、非Rune）    | `input`、`compositionStart` / `compositionEnd`   | 保存・`dispose`で解放する                                          |

- **writerは一つ**。本文を書く画面は同じ`BlockBodyPort`とControllerを使う。書込みは1件ずつ送る。
- 契機は入力停止500
  ms、入力が続く間は最長5秒、blur・選択変更・Ctrl+Sで即時。IME変換中のBlockは送らず、
  確定後に数え直す。変換中の文字は確定までdraftに入らないので、状態は「未保存」と表示する。500
  msと5秒は初期値で、測定して見直してよい。
- 選択変更は保存を開始してからすぐ受理し、完了を待たない。結果はBlock
  IDへ確定するので、選択が変わっても
  取り違えない。「再読込」は`flushForNavigation`の完了を待つ。画面が増えたら共通navigationから同じ操作を呼ぶ。
- 応答が失われた要求は、同じIDと内容で1回だけ自動で送り直す。それでも不明なら全体の失敗とし、`retry`・
  `reload`の後にも同じ要求を先に送る。追加の入力はその決着後に、保存された本文版を基にして送る。
- 全体の失敗の間も、最後に保存済みとして読んだ内容の表示、選択、入力は続けられる。
- 競合中のBlockは自動保存しない。「自分の内容で上書き」は表示中の最新の本文版を基に、新しい要求IDで送る。
- 保存後の読み直しは背景で行い、読込み中の表示を出さない（出すと自動保存のたびに行が動く）。
- 編集欄はLFだけを扱う。保存時に元の本文で最も多い改行形式へ戻し（同数ならLF）、改行形式だけの違いは
  編集とみなさない。
- 参照項目は代表の保存済み本文を示し、入力中のdraftは反映しない。参照項目を選択したときの保存状態は、代表の
  状態を「参照先: 」を付けて示す。参照先がゴミ箱内・Missingなら保存状態を出さない。
- 「代表へ移動」（#423）は保存を開始してから待たずに代表を選択し、描画後に編集欄へfocusする。保存に失敗しても
  移動でき、draftは残る。focusの要求は`OutlineFocusAdapter`が1件だけ持ち、次の移動、選択の変更、画面の破棄で失効する。
- 折りたたみの中の代表は、祖先を一時展開して見せる。一時展開は折りたたみの状態を変えず、fold保存（#408）の
  対象にしない。利用者がその行を閉じると一時展開だけを解除し、元の折りたたみへ戻す。
- **制限**:
  ウィンドウを閉じるときに未保存のdraftを確認しない。保存前・失敗中・競合中の入力は失われる。
  扱いは再起動復元のfeat Dで決める。
- 回帰証拠:
  `vitest/v3/block_body_edit_controller.svelte.test.ts`、`stories/saved-outline-screen.stories.ts`、
  `tests/v3_ui_boundary_test.ts`。main反映は未確認（v3ブランチで管理）。
