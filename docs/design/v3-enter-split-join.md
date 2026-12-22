# v3 Enter分割・行頭Backspace結合: core実装メモ（#404）

状態: 2026-12-11。#404のうち **coreの純粋計算だけ** を実装した記録。
command/DTO・Loro適用・Outline UI・共通Undo・実WebView確認は未着手で、#404の完了を意味しない。
製品仕様の正本は[v3決定事項](v3-model-decisions.md)の「Enter分割の同一性の採用契約」
「Block結合の同一性の採用契約」。本書は契約を再決定しない。

## 実装した境界（`radiora-core`）

| module                        | 責務                                                                                      |
| ----------------------------- | ----------------------------------------------------------------------------------------- |
| `model/split_point.rs`        | caret位置の分類（先頭/中間/末尾）。内部リンク記法内→リンク直後、書記素の途中→書記素の直後 |
| `model/outline/split_join.rs` | 構造操作: 直下への挿入、直前への挿入、表示上の直前Block、結合（子の移動とIDの廃止）       |
| `model/line_edit.rs`          | 分割/結合のplan（本文と配置）、結合を拒否する付随情報の集計                               |

- `plan_split`: rootと参照項目は常に「空Blockを直下」。本文ありの先頭は「空Blockを直前の兄弟」、
  末尾/空本文は「空Blockを直下」、中間は`head`（元ID）と`tail`（新ID）に分ける。
  新Blockは本文だけを受け取り、リンク・Relation・参照・別名・fold・legacyは元IDに残る。
- 直下の位置: 元Blockが子を持ち展開中なら最初の子、それ以外は次の兄弟。rootは常に最初の子。
- `plan_join`: rootの先頭、rootの最初の子、参照項目（B/Pどちらか）は`Skipped`（何もしない）。
  構造上の拒否を付随情報より先に判定する。付随情報（内部リンク〔ゴミ箱内・自分自身から含む〕、
  Relation〔向き・状態を問わない〕、参照項目、別名、legacy件数）が1件でもあれば`Referenced`で件数を返し、
  何も変えない。結合後の本文は`P + B`、caretは継ぎ目（`seam`）。
- 結合で消えたIDは`Outline`の廃止済み集合へ入り、再発行されない（完全削除と同じ集合）。
- fold状態はLoro文書外のローカルUI設定なので、呼び出し側が`expanded`/`is_expanded`で渡す。

## 単位と残る判断

- **caret位置**: coreはUTF-8 byte offsetで受け取り、文字境界でなければ`NotCharBoundary`で拒否する。
  DTO上の単位（UTF-16等）は#385のcommand境界で決めて変換する。coreで推測しない。
- **IME**: 変換中のEnter/Backspaceを分割/結合へ渡さないのはViewの責務。coreには入力経路がない。
- **リンク判定**: 対象は`radiora://block/<UUID>`の内部リンクだけ（inline・autolink・参照定義）。
  code span内の同じ文字列や外部リンクではcaretを動かさない。

### 要確認: 直前Blockが親の場合の子の位置

契約は「Bの子はPの子の末尾へ順序を保って移す」「Pは表示上の直前Blockなので表示順は変わらない」と書く。
Bが最初の子でPがその親の場合、両者は両立しない（Bの子を末尾へ移すと、Bの後の兄弟より後ろへ移る）。
実装は表示順不変の意図を優先し、この場合に限りBの子をBのあった位置へ入れた
（それ以外はPの子の末尾）。例: `P → [B → [x, y], C]` を結合すると `P → [x, y, C]`。
契約の文言どおり `P → [C, x, y]` とする場合は`Outline::join_into`の1分岐を変える。

## 検証

- `tests/model_split_point.rs`: 結合文字・ZWJ絵文字・国旗・CRLF・日本語、リンク内caret
  （label/URL/参照定義、リンク直後の結合文字）、code span/外部リンクの非対象。PBTで
  「前方のみ・文字境界・書記素境界・リンク外・再調整で不変」を確認。
- `tests/model_line_edit.rs`: 分割位置（中間・先頭・末尾・root・参照項目・子あり展開/折りたたみ・葉）、
  付随情報が元IDに残ること、ゴミ箱/未知Blockの拒否、ID再利用の拒否、表示上の直前Block、
  結合の子移動3パターン、拒否条件ごとの件数、分割→結合の往復。PBTで任意本文・caret・fold状態の
  分割→結合が本文と全Blockの子順序を復元することを確認。

## 後続（#404の残り）

1. #385のport/DTO/単一writerへcommandとして接続し、分割/結合をそれぞれ共通履歴1項目で適用する
   （#385 feat E前提）。Undo/RedoでのID・本文・順序の試験。
2. 結合拒否時の件数表示と参照元確認の導線（UI）。
3. Outline UIのEnter/Backspace配線、IME確定、caret復帰、実WebView確認。
4. caretのDTO単位の決定と変換の試験。
