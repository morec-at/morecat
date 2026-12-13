# Tasks

## 1. 認証と下書き API

- [x] 1.1 ZIO HTTP と Auth0 を接続し、執筆者、指定外アカウント、未認証の各ケースでセッション API の許可・拒否を確認する。
  - 実際の Auth0 テナントとローカル API を使用。執筆者が Universal Login と PKCE で取得したアクセストークンでは、`GET /api/session` が HTTP 200 を返した（[PR #126](https://github.com/morec-at/morecat/pull/126) のリファクタリング前）。
  - PR #126 のマージ後、指定外アカウントで Universal Login に成功し、PKCE で取得したアクセストークンを送ると、`GET /api/session` が HTTP 401 を返した。
  - マージ後のローカル API で、トークンなしの `GET /api/session` は HTTP 401、`GET /health` は HTTP 200 を返した。
- [x] 1.2 Firestore へのイベント追記、下書き一覧と取得を実装し、空欄の保存、履歴からの復元、古い連番での保存拒否を検証する。
  - Firestore エミュレーターと執筆者の署名済みテストトークンで確認した。`POST /api/drafts` は、タイトルと本文が空でも HTTP 201 と記事 ID を返し、連番 `1` の `DraftSaved` を空文字のまま保存した。
  - 下書きの一覧と詳細は HTTP 200 と JSON を返し、イベント履歴から記事ごとの最新のタイトル・本文・連番を復元した。トークンなしの一覧リクエストは HTTP 401 を返し、一覧取得処理を呼ばなかった。
  - 最新の連番が `2` の記事を `PUT /api/drafts/{articleId}` で更新した。連番 `1` を送ると HTTP 409 が返り、履歴は変わらなかった。連番 `2` を送ると HTTP 200 と連番 `3` の JSON が返り、元の2件を保持したまま `DraftSaved` が1件追記された。
  - Nix シェルで Firestore エミュレーターを使って `sbt test` を実行し、全17テストが成功した。`scalafmtCheckAll` も成功した。
- [ ] 1.3 PostgreSQL に記事ごとの最新の下書きと最終反映連番を保持する。Read Model Updater で Firestore の履歴を適用し、条件付き UPSERT により通知の重複・逆順・並行処理で内容が巻き戻らないこと、履歴から再構築できること、一覧・詳細が PostgreSQL から取得できることを確認する。
- [ ] 1.4 API で記事 ID と保存イベントの連番に対応する反映状況を提供する。追記済み・反映待ちと反映済みを区別でき、イベントを再追記せずに同じ保存の反映状況を再確認できることを検証する。
- [ ] 1.5 新規 POST の `Idempotency-Key` を `CommandId` として検証し、サーバー発行の記事 ID・連番をイベントと同時に記録する。再送と並行要求で 1 件だけ保存され、異なる入力の再利用は 409 になることを確認する。
- [ ] 1.6 新規受付停止後も API の保存処理や Updater のコミットが残る場合と、結果が不明な場合に、全処理の終了を確認するまで復元・初期化に進まないことを検証する。復元時に下書きと進捗を初期化し、Firestore から再構築する手順を整備する。PostgreSQL が先行・遅延する両ケースで、再通知なしで復旧し、整合確認後にのみ読み取りを再開できることを検証する。

## 2. 執筆画面

- [ ] 2.1 Scala.js と Laminar で下書き一覧、編集、Markdown プレビューを実装し、対象の構文と生 HTML の扱いを確認する。
- [ ] 2.2 保存中、保存完了、競合時の表示を実装する。新規保存の応答消失時は同じキーと入力で再送し、応答取得後は反映状況だけを照会する。対象の連番まで反映されてから完了を表示し、競合や反映待ちのタイムアウト時にはタイトルと本文が残ることを確認する。

## 3. 本番確認

- [ ] 3.1 Auth0、執筆用 SPA、Cloud Run API、Firestore、Eventarc、Read Model Updater、Cloud SQL for PostgreSQL を本番に設定し、Firestore と Cloud SQL の日次バックアップが 7 日間保持される設定を確認する。
- [ ] 3.2 本番で本人限定のログイン、反映後の保存完了表示、別の PC からの再開、古い画面からの保存拒否と入力保持を確認する。
*** Add File: docs/adr/0005-use-auth0-for-editor-login.md
---
status: accepted
---

# 執筆画面のログインに Auth0 を使う

## Context and Problem Statement

複数の PC から執筆するため、運営者本人を識別して編集権限を確認する必要がある。

## Decision Drivers

* 既存アカウントでのログインと、運営者一人へのアクセス制限。

## Considered Options

* Auth0
* CMS 独自の認証

## Decision Outcome

Auth0 を採用する。認証サービスを実際に使って設定と運用を経験したいことに加え、パスワードの管理を認証サービスに委ねられる。

### Consequences

設定した Auth0 のユーザー ID を API で照合する。アカウントの紐付けとログイン設定は Auth0 に依存する。

### Confirmation

指定した運営者だけが下書きを読み書きでき、未認証または指定外の利用者が拒否されることを確認する。

## Pros and Cons of the Options

### Auth0

* 長所。認証の運用を委ねられる。
* 短所。外部サービスの設定とアカウントの紐付けを管理する。

### CMS 独自の認証

* 長所。認証の仕様を CMS で制御できる。
* 短所。パスワード管理や再発行を CMS 側で担う。

## More Information

[執筆画面と下書き保存の設計](../../openspec/changes/add-draft-editor/design.md) を参照。
