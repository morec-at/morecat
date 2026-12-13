# Design

## Context

読者向け Astro サイトは Cloudflare Workers で公開済み。執筆機能は独立した SPA と API として本番に追加する。

## Goals / Non-Goals

運営者が PC のブラウザーで下書きをプレビュー、保存し、別の PC で再開できるようにする。公開・公開取り消し・削除・画像アップロードは後続の変更で扱う。

## Decisions

* 執筆用 SPA は Scala.js と Laminar で作る。Scala.js でリアクティブな UI を試したいことが選定理由で、Markdown 入力とプレビューの連動に使う。
* Auth0 で認証し、事前に指定したユーザー ID にだけ執筆機能を許可する。すべての編集 API で認証と権限を確認し、ログインの入口に `noindex` を付ける。[ADR 0005](../../../docs/adr/0005-use-auth0-for-editor-login.md)
* Scala と ZIO HTTP で API を実装し、Cloud Run の最小インスタンス数は 0 にする。[ADR 0006](../../../docs/adr/0006-use-zio-for-backend.md)
* Firestore を記事履歴の正本とする。保存時は、編集開始時点の連番と現在の連番を Firestore の同じトランザクションで照合してからイベントを追記する。[ADR 0003](../../../docs/adr/0003-event-sourcing-with-firestore.md)
* Eventarc で Firestore のイベントを受けた Read Model Updater が、PostgreSQL に記事ごとの最新の下書きを保持する。一覧・詳細は PostgreSQL から取得する。Updater は記事ごとの履歴を連番順に適用し、下書きのタイトル・本文・連番と処理の進捗を同じトランザクションで更新する。通知の重複や順序の逆転でも内容を巻き戻さず、Firestore の履歴から再構築できるようにする。[ADR 0007](../../../docs/adr/0007-project-drafts-to-postgresql.md)
* API は記事 ID と保存イベントの連番で反映状況を判定する。PostgreSQL でその連番まで反映済みになった後に、画面は保存完了を表示する。待機がタイムアウトした場合は入力を保持し、イベントを再追記せずに同じ保存の反映状況を確認できるようにする。
* Markdown は見出し、リスト、引用、リンク、コードブロックを扱い、生 HTML は無効にする。描画ルールは将来の公開ページでも再利用できる形にする。
* 記事データを保存する段階で Firestore の日次バックアップを有効にし、7 日間保持する。[ADR 0004](../../../docs/adr/0004-cloud-sql-tokyo-and-daily-backups.md)

## Risks / Trade-offs

保存が競合した場合はサーバー側の内容を保持し、入力中の内容は画面に残す。最新版との統合は執筆者が行う。Cloud Run の初回リクエストやイベント配信・反映の遅延により、保存完了までの待ち時間が延びることがある。
