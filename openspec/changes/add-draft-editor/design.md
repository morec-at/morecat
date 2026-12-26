# Design

## Context

読者向け Astro サイトは Cloudflare Workers で公開済み。執筆機能は独立した SPA と API として本番に追加する。

## Goals / Non-Goals

運営者が PC のブラウザーで下書きをプレビュー、保存し、別の PC で再開できるようにする。公開・公開取り消し・削除・画像アップロードは後続の変更で扱う。

## Decisions

* 執筆用 SPA は Scala.js と Laminar で作る。Scala.js でリアクティブな UI を試したいことが選定理由で、Markdown 入力とプレビューの連動に使う。
* Auth0 で認証し、事前に指定したユーザー ID にだけ執筆機能を許可する。すべての編集 API で認証と権限を確認し、ログインの入口に `noindex` を付ける。[ADR 0005](../../../docs/adr/0005-use-auth0-for-editor-login.md)
* Scala と ZIO HTTP で API を実装し、Cloud Run の最小インスタンス数は 0 にする。[ADR 0006](../../../docs/adr/0006-use-zio-for-backend.md)
* Read Model Updater は `apps/read-model-updater/` に独立した Rust の Cargo プロジェクトとして作成する。API とは別の Cloud Run サービスにデプロイし、最小インスタンス数は 0 にする。[ADR 0008](../../../docs/adr/0008-use-rust-for-read-model-updater.md)
* Updater の Cloud Run サービスは Ingress を Internal に限定し、同一プロジェクトの Eventarc から既定の `run.app` URL に配信する。Invoker IAM チェックを有効にし、Cloud Run がコンテナへの転送前に呼び出し元を認証・認可する。Updater は CloudEvents ヘッダーで通知の対象と形式を検証する。ヘッダーの値だけで呼び出し元を認証しない。[Cloud Run の認証](https://docs.cloud.google.com/run/docs/authenticating/overview)・[Ingress](https://docs.cloud.google.com/run/docs/securing/ingress)
* Eventarc トリガー専用のサービスアカウントに、プロジェクトで `roles/eventarc.eventReceiver`、Updater のサービスに限って `roles/run.invoker` を付与する。Updater の実行用サービスアカウントは別に用意し、Firestore の読み取りや PostgreSQL への接続など、処理に必要な権限だけを付与する。[Eventarc の IAM ロール](https://docs.cloud.google.com/eventarc/docs/roles-permissions)
* Scala の API が Firestore に書き込むイベントのパス、フィールド名、型、記事ごとの連番の意味を両サービスの契約として管理する。Rust の Updater は Eventarc の通知を契機に Firestore の履歴を読み、PostgreSQL を更新する。API は一覧・詳細・反映状況の取得にこのリードモデルを使う。
* Firestore を記事履歴の正本とする。保存時は、編集開始時点の連番と現在の連番を Firestore の同じトランザクションで照合してからイベントを追記する。[ADR 0003](../../../docs/adr/0003-event-sourcing-with-firestore.md)
* 新規保存では SPA が操作ごとに UUID を生成し、`POST /api/drafts` の `Idempotency-Key` に指定する。API は認証・認可と UUID の形式検証後、キーを執筆者ごとの `CommandId` として扱う。初回はサーバーが記事 ID を生成し、連番 1 の `DraftSaved` とコマンドの記録（入力のハッシュ、記事 ID、連番）を同一の Firestore トランザクションで作成する。並行要求も同じ記録を照合し、同じ入力なら初回の記事 ID と連番を返す。入力が違えば追記せず HTTP 409 を返す。
* 応答が失われたら送信時のキーと入力で再送する。記事 ID と連番を取得した後は反映状況だけを照会する。
* Eventarc で Firestore のイベントを受けた Read Model Updater が、PostgreSQL に記事ごとの最新の下書きを保持する。一覧・詳細は PostgreSQL から取得する。Updater は記事ごとの履歴を連番順に適用し、下書きのタイトル・本文・連番と処理の進捗を同じトランザクションで更新する。記事 ID を一意キーとする条件付き UPSERT で初回は挿入し、以後は候補の連番が最終反映連番を上回る場合だけ内容と進捗を更新する。[ADR 0007](../../../docs/adr/0007-project-drafts-to-postgresql.md)
* 通常の Eventarc 通知では、反映済みの履歴を毎回読み直すコストを抑えるため、対象記事の最終反映連番を PostgreSQL から取得し、それを上回るイベントだけを Firestore から連番の昇順で取得する。通知の連番を上限にせず、すでに追記された後続イベントも反映する。初回反映とリードモデルの再構築では対象記事の全履歴を使う。
* API は記事 ID と保存イベントの連番で反映状況を判定する。PostgreSQL でその連番まで反映済みになった後に、画面は保存完了を表示する。待機がタイムアウトした場合は入力を保持し、イベントを再追記せずに同じ保存の反映状況を確認できるようにする。
* Markdown は見出し、リスト、引用、リンク、コードブロックを扱い、生 HTML は無効にする。描画ルールは将来の公開ページでも再利用できる形にする。
* 記事データを保存する段階で Firestore の日次バックアップを有効にし、7 日間保持する。[ADR 0004](../../../docs/adr/0004-cloud-sql-tokyo-and-daily-backups.md)
* Firestore または PostgreSQL の復元前に、下書きの読み書き・反映状況の照会と通常の Updater の新規受付を再試行も含めて全リビジョンで停止する。受付済みの保存や反映が再構築中に確定すると履歴と進捗がずれるため、API と Updater の全インスタンスで実行中の処理が 0 件になり、両データベースへの書き込みがすべてコミットまたはロールバックされたことを確認する。確認できない場合は停止を維持し、復元にも初期化にも進まない。対象のデータベースを復元した後、PostgreSQL の下書きと進捗を初期化し、復元後の Firestore の全履歴を記事ごとに連番順で再生する。再通知に頼らず、内容と進捗が履歴に一致することを確認してから再開する。

## Risks / Trade-offs

保存が競合した場合はサーバー側の内容を保持し、入力中の内容は画面に残す。最新版との統合は執筆者が行う。Cloud Run の初回リクエストやイベント配信・反映の遅延により、保存完了までの待ち時間が延びることがある。
