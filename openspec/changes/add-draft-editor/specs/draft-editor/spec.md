# Spec Delta

## Purpose

運営者本人が、PC のブラウザーで記事の下書きを書き、保存した内容を別の PC から開いて続きを書けるようにする。

## ADDED Requirements

### Requirement: 執筆機能は運営者本人に限定する

The system SHALL restrict access to the editor and all draft APIs to the configured operator account.

#### Scenario: 運営者がログインする

* **WHEN** 事前に指定した運営者がログインする
* **THEN** 下書きの一覧と編集機能を利用できる

#### Scenario: 未認証または別のアカウントでアクセスする

* **WHEN** 未認証の利用者、または指定外のアカウントで認証した利用者が執筆画面や下書き API にアクセスする
* **THEN** 下書きの内容を取得・変更できない

### Requirement: Markdown をプレビューできる

The editor SHALL preview Markdown with headings, lists, block quotes, links, and fenced code blocks, with raw HTML disabled.

#### Scenario: 本文を入力する

* **WHEN** 運営者が Markdown を入力する
* **THEN** 保存前にプレビューでき、生 HTML は実行されない

### Requirement: 下書きを保存して別の PC から再開できる

The editor SHALL save the draft on explicit request and allow the operator to reopen its latest saved title and body.

#### Scenario: 空欄のある下書きを保存する

* **WHEN** タイトルまたは本文が空の下書きを運営者が保存する
* **THEN** 下書きとして保存される

#### Scenario: 別の PC で再開する

* **WHEN** 運営者が別の PC でログインし、下書き一覧から保存済みの記事を開く
* **THEN** 最後に保存したタイトルと本文を編集できる

### Requirement: 下書きを読み取れるようになってから保存完了を表示する

The editor SHALL display save completion only after the saved revision is visible in the draft list and detail. If waiting for the revision times out, the editor SHALL preserve the entered title and body and allow the author to check the status of the same save without appending another event.

#### Scenario: 保存した下書きがリードモデルに反映される

* **WHEN** 下書きの保存が受け付けられ、保存イベントがまだ PostgreSQL の下書きリードモデルに反映されていない
* **THEN** 画面は保存中と表示し、対象の連番まで反映されてから保存完了を表示する
* **AND** 保存完了後に一覧または詳細を開くと、その連番以降の下書きを取得できる

#### Scenario: 反映を待つ間にタイムアウトする

* **WHEN** 保存イベントの追記後、リードモデルへの反映を待つ処理がタイムアウトする
* **THEN** 画面は反映待ちであることを示し、入力したタイトルと本文を保持する
* **AND** 執筆者はイベントを再追記せずに、同じ保存の反映状況を確認できる

### Requirement: 新規保存の再送で記事を重複作成しない

The API SHALL generate article IDs on the server and treat the required Idempotency-Key on creation as a CommandId scoped to the authenticated author.

#### Scenario: 初回の応答が失われる

* **WHEN** 新規保存の追記後に応答が届かず、画面が同じキーと同じ入力で再送する
* **THEN** API は初回の記事 ID と連番 1 を返し、記事と保存イベントは各 1 件に留まる
* **AND** 画面はその記事 ID と連番で反映状況を確認する

#### Scenario: 同じ新規保存が並行して届く

* **WHEN** 同じ執筆者から同じキーと入力の新規保存が同時に届く
* **THEN** どちらにも同じ記事 ID と連番を返し、保存イベントは 1 件だけ作成される

#### Scenario: 同じキーで内容が変わる

* **WHEN** 使用済みのキーでタイトルまたは本文を変えて新規保存を要求する
* **THEN** API は HTTP 409 を返し、記事と履歴を変更しない

### Requirement: 下書きの反映順序と復元後の整合性を保つ

The system SHALL prevent concurrent deliveries from regressing draft content or progress and rebuild both from Firestore after either database is restored.

#### Scenario: 古い処理が後から完了する

* **WHEN** 同じ記事の連番 3 の反映後に並行処理中だった連番 2 の更新が試みられる
* **THEN** 一覧・詳細は連番 3 の内容を保持し、連番 3 の保存は反映済みのままとなる

#### Scenario: 復元開始前に実行中の処理が残っている

* **WHEN** 下書き API と通常の Updater の新規受付を停止した時点で、受付済みの処理が残っているか、書き込みの成否が不明である
* **THEN** 全処理の終了と書き込み結果を確認できるまで、データベースの復元もリードモデルの初期化も開始しない
* **AND** 再構築後の整合性を確認するまで、新規受付を停止したままにする

#### Scenario: 復元時点が異なる

* **WHEN** 復元により PostgreSQL の進捗が Firestore の履歴より遅れる、または先行する
* **THEN** 再構築中は一覧・詳細・反映状況を提供しない
* **AND** 再開後は配信済みのイベントも含め、Firestore に残る履歴だけから復元した内容と進捗を返す

### Requirement: 古い画面からの上書きを防ぐ

The editor SHALL reject a save based on a stale revision and preserve the unsaved input on screen.

#### Scenario: 別の PC で先に保存された

* **WHEN** PC A が保存した後、以前の版を開いたままの PC B が保存を試みる
* **THEN** PC A の保存内容は維持され、PC B には競合が表示され、入力内容が画面に残る
