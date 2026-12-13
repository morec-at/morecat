# Proposal

## Why

本番で運営者本人が記事を書き始め、別の PC から続きを書けるようにする。

## What Changes

* 運営者本人向けに、下書きの一覧、作成、再編集と Markdown プレビューを提供する。
* 下書きをサーバーに保存し、古い画面からの上書き時には入力内容を保持して競合を知らせる。
* 下書きが一覧・詳細で読めるようになってから、保存完了を表示する。
* 新規保存の応答が失われても、同じ操作の再送で記事を重複作成しない。
* 公開、公開取り消し、記事の削除、画像アップロードは後続の変更で扱う。

## Capabilities

### New Capabilities

* `draft-editor` — 運営者本人が下書きを執筆、保存、再開する。

### Modified Capabilities

## Impact

執筆用 SPA、Auth0、Firestore を追加する。Scala 製の執筆 API と Rust 製の Read Model Updater を独立した Cloud Run サービスとして配置する。Updater は Eventarc の通知を受けて PostgreSQL の下書きリードモデルを更新し、API が一覧と詳細を読み取る。
