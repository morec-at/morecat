---
status: accepted
date: 2026-12-14
---

# Read Model Updater に Rust を採用する

## Context and Problem Statement

個人ブログでは保存の間隔が長く、最小インスタンス数を 0 とする Cloud Run では、保存時に Read Model Updater（RMU）が起動することがある。画面は PostgreSQL への反映を待つため、起動時間も執筆者の待ち時間に影響する。執筆 API と独立してデプロイする RMU をどの言語で実装するか。

## Decision Drivers

* Rust を実際のサービスで使い、テストから本番運用まで経験したい。
* インスタンスを常駐させずに、起動時間とメモリ使用量を抑えたい。
* 異なる言語で実装したサービスをイベントで連携させ、互換性を保つ方法を学びたい。
* Firestore の履歴から、通知の重複や順序に左右されずに PostgreSQL の状態を再構築できるようにする。

## Considered Options

* Rust
* Scala + ZIO
* Go
* TypeScript + Node.js

## Decision Outcome

Rust を採用する。ネイティブ実行による起動時の負荷軽減を期待でき、Rust でイベント処理を実装・運用するという学習目的にも合う。性能上の効果は本番で検証する。

[ADR 0006](0006-use-zio-for-backend.md) のうち RMU に関する言語とフレームワークの決定を置き換える。執筆 API は Scala + ZIO を継続する。Rust のライブラリは各機能の実装時に選定する。

### Consequences

* API と RMU を個別にビルド、テスト、デプロイできる。両言語のツールチェーンと依存関係を保守する必要がある。
* Firestore に保存するイベント形式を両サービスの契約として管理する。Rust 側で Firestore の履歴取得と Eventarc の通知受信に使うライブラリの対応範囲を確認する。
* 既存のテーブル定義を再利用する。Rust で同等の 5 件のテストが通るまで、Scala の更新処理とテストをローカルに残す。

### Confirmation

* PostgreSQL を使い、初回反映、更新、古い連番、同じ連番、並行更新の 5 ケースで内容と最終反映連番を検証する。
* Scala API が保存したイベントを Rust で読み取り、Eventarc 経由の反映と履歴の再生で同じ下書きを取得できることを確認する。
* 本番でコールドスタート時と起動済みの場合を分け、RMU の起動時間、イベント追記から反映までの時間、メモリ使用量を記録する。配信やデータベース接続にかかる時間も考慮する。

## Pros and Cons of the Options

### Rust

* 長所。ネイティブバイナリで実行でき、Rust の型やエラー処理をイベント処理で学べる。
* 短所。Rust の開発環境を追加し、Firestore との連携方法を検証する必要がある。

### Scala + ZIO

* 長所。API の開発環境と検証済みの更新処理・テストを再利用できる。
* 短所。コールドスタート時に JVM と依存ライブラリの初期化が加わる。

### Go

* 長所。ネイティブ実行と Firestore の公式 Go クライアントを組み合わせられる。
* 短所。別の開発環境を保守する負担が増え、今回の Rust の学習目的も満たせない。

### TypeScript + Node.js

* 長所。読者サイトの Node.js と pnpm を利用できる。
* 短所。起動時に Node.js と依存モジュールの初期化が必要になる。

## More Information

* [ADR 0003](0003-event-sourcing-with-firestore.md) にイベントの保存と配信の仕組みを記録している。
* [ADR 0007](0007-project-drafts-to-postgresql.md) に反映順序、復元手順、保存完了の条件を記録している。
