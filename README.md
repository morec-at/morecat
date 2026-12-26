# morecat

## 開発環境

Nix で Node.js 24、pnpm、JDK、sbt、Rust、Firestore エミュレーター、PostgreSQL を用意します。Nix パッケージは `flake.lock`、読者サイトの依存関係は `apps/reader/pnpm-lock.yaml` で固定しています。

```sh
nix develop path:.
cd apps/reader
pnpm install --frozen-lockfile
pnpm run dev
```

Flakes が無効な環境では `nix --extra-experimental-features 'nix-command flakes' develop path:.` を使います。

読者サイトのソースと Astro・Wrangler の設定は `apps/reader/` にあります。このディレクトリで `pnpm run dev` を実行すると、Astro のローカルサーバーで記事一覧を表示します。Cloudflare Workers のランタイムで確認するときは `pnpm run dev:workers`、ビルドには `pnpm run build` を使います。

OpenSpec の変更を検証するには、開発シェルで次を実行します。

```sh
pnpm dlx @fission-ai/openspec@2.2.0 validate deploy-public-blog-shell --strict
```

本番デプロイは、Cloudflare の認証後に `apps/reader/` で `pnpm run deploy` を実行します。

## 執筆 API と Read Model Updater の CI

リポジトリのルートで GitHub Actions と同じチェックを実行できます。

```sh
nix develop path:. --command bash .github/scripts/check-backend.sh api
nix develop path:. --command bash .github/scripts/check-backend.sh rmu
```

Firestore エミュレーターのバージョンと SHA-256 は `flake.nix` で固定しています。Nix は取得時にハッシュを検証し、Nix Store にある JAR を再利用します。各チェックは開発シェルの `firestore-emulator` コマンドで起動し、API はポート 8089、RMU は 8090 を使います。

- API は整形チェックと `testFull` で Scala の全テストを実行します。
- RMU は一時的な PostgreSQL も起動し、Rust の整形チェック、Clippy、ビルド、全テストを実行します。

終了時に各サービスを停止し、テスト用の一時データを削除します。

## アプリケーションの構成

| ディレクトリ | 役割 | 主な技術 |
| --- | --- | --- |
| `apps/reader/` | 読者サイト | Astro |
| `apps/api/` | 執筆 API | Scala、ZIO |
| `apps/read-model-updater/` | Read Model Updater（RMU） | Rust、Axum、SQLx |
| `shared/database/read-models/` | API と RMU が共有するリードモデルのスキーマ | PostgreSQL |

## RMU の起動と Eventarc 通知の動作確認

RMU は `POST /` で Firestore のドキュメント作成通知を受け取ります。`ce-document` から記事 ID を取り出し、その記事のイベント履歴を Firestore から連番順に読み、PostgreSQL の下書きを更新します。

| 環境変数 | 用途 | 未設定時 |
| --- | --- | --- |
| `FIRESTORE_PROJECT_ID` | Firestore のプロジェクト ID | 必須 |
| `FIRESTORE_DATABASE_ID` | Firestore のデータベース ID | `(default)` |
| `FIRESTORE_EMULATOR_HOST` | ローカルのエミュレーターの接続先 | 実サービスに接続 |
| `DATABASE_URL` | RMU が使う PostgreSQL 接続 URL | 必須 |
| `PORT` | RMU の HTTP ポート | `8080` |

リポジトリのルートで `nix develop path:. --command bash` を実行し、以下を同じ Bash セッションで順に実行します。`curl` と空きポート 8090、8080 が必要です。RMU は `0.0.0.0` で待ち受けるため、外部から接続できない開発環境で試してください。

### 起動

一時ディレクトリに PostgreSQL を初期化し、Unix ソケット経由で接続します。シェル終了時に今回起動したプロセスを停止し、一時データを削除します。

```bash
set -e
work=$(mktemp -d /tmp/morecat.XXXXXXXX)
cleanup() {
  if [[ -n ${rmu_pid:-} ]]; then kill "$rmu_pid" 2>/dev/null || true; fi
  if [[ -n ${emulator_pid:-} ]]; then kill "$emulator_pid" 2>/dev/null || true; fi
  if [[ -f "$work/pg/postmaster.pid" ]]; then
    pg_ctl -D "$work/pg" -m fast -w stop
  fi
  rm -rf "$work"
}
trap cleanup EXIT

export FIRESTORE_PROJECT_ID=demo-morecat FIRESTORE_DATABASE_ID='(default)'
export FIRESTORE_EMULATOR_HOST=127.0.0.1:8090 PORT=8080
export DATABASE_URL="postgresql://$(id -un)@localhost/postgres?host=$work"
initdb -D "$work/pg" -A trust --no-locale -E UTF8
pg_ctl -D "$work/pg" -l "$work/postgres.log" -o "-k $work -c listen_addresses=" -w start
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f shared/database/read-models/drafts.sql

firestore-emulator --host=127.0.0.1 --port=8090 &
emulator_pid=$!
curl -fsS --retry 30 --retry-connrefused --retry-delay 1 "http://$FIRESTORE_EMULATOR_HOST/"
cargo run --locked --manifest-path apps/read-model-updater/Cargo.toml &
rmu_pid=$!
```

### 通知の送信と確認

Cargo の `Running` 表示を待ちます。記事 A の連番 1〜3 を登録し、連番 2 の通知を模擬します。ここでは RMU が参照する CloudEvents ヘッダーだけを送り、実際の Eventarc 配信は使いません。

```bash
database="projects/$FIRESTORE_PROJECT_ID/databases/$FIRESTORE_DATABASE_ID"
for n in 1 2 3; do
  curl -fsS -X PATCH "http://$FIRESTORE_EMULATOR_HOST/v1/$database/documents/articles/article-a/events/$n" \
    -H 'Content-Type: application/json' -d @- >/dev/null <<JSON
{"fields":{
  "type":{"stringValue":"DraftSaved"},
  "sequence":{"integerValue":"$n"},
  "title":{"stringValue":"Title $n"},
  "body":{"stringValue":"Body $n"}
}}
JSON
done

curl -sS -o /dev/null -w 'HTTP %{http_code}\n' -X POST "http://127.0.0.1:$PORT/" \
  -H 'ce-specversion: 1.0' -H 'ce-id: event-2' \
  -H 'ce-type: google.cloud.firestore.document.v1.created' \
  -H "ce-source: //firestore.googleapis.com/$database" \
  -H 'ce-document: articles/article-a/events/2'
psql "$DATABASE_URL" -Atc 'SELECT article_id, title, body, sequence FROM drafts'
```

成功時は次のように、通知より新しい連番 3 の下書きが 1 件だけ表示されます。

```text
HTTP 204
article-a|Title 3|Body 3|3
```

ヘッダーの検証に失敗すると HTTP 400、Firestore の読み取りや PostgreSQL への接続・反映に失敗すると HTTP 500 が返ります。確認が終わったら `exit` で Bash を終了します。

## GitHub Actions の実行とキャッシュ

API、RMU、読者サイトの 3 ジョブは OS、アーキテクチャ、`flake.nix` と `flake.lock` のハッシュを使った共通キーで Nix Store を復元します。保存するのは main への push 時の API ジョブだけです。同じ PR に新しいコミットを push すると古い実行をキャンセルします。main で実行中の CI は継続します。
