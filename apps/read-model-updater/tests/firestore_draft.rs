mod common;

use axum::body::Body;
use axum::http::StatusCode;
use firestore::FirestoreDb;
use morecat_read_model_updater::eventarc::{ArticleEventPath, project_notification};
use morecat_read_model_updater::firestore_events::{load_draft, load_history};
use morecat_read_model_updater::http::router;
use morecat_read_model_updater::rebuild::{rebuild_all_drafts, rebuild_draft};
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgPoolOptions;
use sqlx::{Connection, PgConnection};
use std::process::Command;
use std::time::SystemTime;
use tower::ServiceExt;

#[derive(Serialize, Deserialize)]
struct SavedDocument {
    r#type: String,
    title: String,
    body: String,
    sequence: i64,
}

async fn seed_history(
    sequences: &[i64],
) -> Result<(FirestoreDb, String), Box<dyn std::error::Error>> {
    let host = std::env::var("FIRESTORE_EMULATOR_HOST")?;
    assert!(!host.trim().is_empty());
    let db = FirestoreDb::new("demo-morecat").await?;
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let article_id = format!("rust-history-{nonce}");
    insert_history(&db, &article_id, "", sequences).await?;
    Ok((db, article_id))
}

async fn insert_history(
    db: &FirestoreDb,
    article_id: &str,
    prefix: &str,
    sequences: &[i64],
) -> firestore::FirestoreResult<()> {
    for &sequence in sequences {
        let document = SavedDocument {
            r#type: "DraftSaved".into(),
            title: format!("記事 {prefix}{sequence}"),
            body: format!("本文 {prefix}{sequence}"),
            sequence,
        };
        db.fluent()
            .insert()
            .into("events")
            .document_id(sequence.to_string())
            .parent(db.parent_path("articles", article_id)?)
            .object(&document)
            .execute::<SavedDocument>()
            .await?;
    }

    Ok(())
}

async fn empty_read_model() -> Result<PgConnection, Box<dyn std::error::Error>> {
    let mut connection = PgConnection::connect(&std::env::var("TEST_DATABASE_URL")?).await?;
    sqlx::query("SET search_path TO pg_temp")
        .execute(&mut connection)
        .await?;
    sqlx::query(include_str!(
        "../../../shared/database/read-models/drafts.sql"
    ))
    .execute(&mut connection)
    .await?;
    Ok(connection)
}

type DraftRow = (String, String, String, i64);

async fn read_drafts(connection: &mut PgConnection) -> Result<Vec<DraftRow>, sqlx::Error> {
    sqlx::query_as("SELECT article_id, title, body, sequence FROM drafts ORDER BY article_id")
        .fetch_all(connection)
        .await
}

async fn http_projection_fixture(
    sequences: &[i64],
) -> Result<(String, FirestoreDb, sqlx::PgPool), Box<dyn std::error::Error>> {
    assert!(!std::env::var("FIRESTORE_EMULATOR_HOST")?.trim().is_empty());
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let project_id = format!("demo-http-{nonce}");
    let db = FirestoreDb::new(&project_id).await?;
    insert_history(&db, "article-a", "A-", sequences).await?;
    // Keep the temporary table on the same session for the handler and assertions.
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&std::env::var("TEST_DATABASE_URL")?)
        .await?;
    sqlx::query("SET search_path TO pg_temp")
        .execute(&pool)
        .await?;
    sqlx::query(include_str!(
        "../../../shared/database/read-models/drafts.sql"
    ))
    .execute(&pool)
    .await?;
    Ok((project_id, db, pool))
}

#[tokio::test]
async fn projects_latest_draft_on_http_notification() -> Result<(), Box<dyn std::error::Error>> {
    let (project_id, db, pool) = http_projection_fixture(&[1, 2, 3]).await?;
    insert_history(&db, "article-b", "B-", &[1]).await?;
    let request = common::document_created_request(&project_id, "articles/article-a/events/2")
        .map(Body::from);
    let app = router(db, pool.clone());
    let response = app.oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let mut connection = pool.acquire().await?;
    let rows = read_drafts(&mut connection).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0],
        ("article-a".into(), "記事 A-3".into(), "本文 A-3".into(), 3)
    );
    Ok(())
}

#[tokio::test]
async fn projects_latest_draft_on_other_event_notification()
-> Result<(), Box<dyn std::error::Error>> {
    let (project_id, db, pool) = http_projection_fixture(&[1, 3]).await?;
    insert_other_event(&db, "article-a", 2).await?;
    let request = common::document_created_request(&project_id, "articles/article-a/events/2")
        .map(Body::from);

    let response = router(db, pool.clone()).oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let mut connection = pool.acquire().await?;
    let rows = read_drafts(&mut connection).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0],
        ("article-a".into(), "記事 A-3".into(), "本文 A-3".into(), 3)
    );
    Ok(())
}

#[derive(Clone, Default)]
struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl LogBuffer {
    fn capture(&self) -> tracing::subscriber::DefaultGuard {
        let writer = self.clone();
        let subscriber = morecat_read_model_updater::log_subscriber(move || writer.clone());
        tracing::subscriber::set_default(subscriber)
    }

    fn error_log(&self) -> serde_json::Value {
        let bytes = self.0.lock().unwrap();
        assert!(!bytes.is_empty(), "expected an error log");
        let log: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(log["severity"], "ERROR");
        assert_eq!(log["event_id"], "event-001");
        assert_eq!(log["article_id"], "article-a");
        log
    }
}

impl std::io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn returns_500_when_database_connection_is_unavailable()
-> Result<(), Box<dyn std::error::Error>> {
    let (project_id, db, pool) = http_projection_fixture(&[1]).await?;
    let app = router(db, pool.clone());
    pool.close().await;

    let logs = LogBuffer::default();
    let _guard = logs.capture();
    let request = common::document_created_request(&project_id, "articles/article-a/events/1")
        .map(Body::from);
    let response = app.oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let log = logs.error_log();
    assert_eq!(log["message"], "Failed to acquire PostgreSQL connection");
    assert_eq!(log["operation"], "acquire_connection");
    assert_eq!(log["error_kind"], "pool_closed");
    assert!(
        !log.to_string()
            .contains(&std::env::var("TEST_DATABASE_URL")?)
    );
    Ok(())
}

#[tokio::test]
async fn returns_500_when_draft_projection_fails() -> Result<(), Box<dyn std::error::Error>> {
    let (project_id, db, pool) = http_projection_fixture(&[1, 2, 3]).await?;
    sqlx::query("ALTER TABLE drafts ADD CONSTRAINT reject_sequence_three CHECK (sequence <> 3)")
        .execute(&pool)
        .await?;
    let logs = LogBuffer::default();
    let _guard = logs.capture();
    assert_500_preserves_first_draft(&project_id, db, pool).await?;
    let log = logs.error_log();
    assert_eq!(log["message"], "Failed to apply draft history");
    assert_eq!(log["operation"], "apply_history");
    assert_eq!(log["error_kind"], "check_violation");
    let output = log.to_string();
    assert!(!output.contains("記事 A-3"));
    assert!(!output.contains("本文 A-3"));
    assert!(!output.contains("reject_sequence_three"));
    assert!(!output.contains(&std::env::var("TEST_DATABASE_URL")?));
    Ok(())
}

#[tokio::test]
async fn returns_500_when_loading_history_fails() -> Result<(), Box<dyn std::error::Error>> {
    #[derive(Serialize, Deserialize)]
    struct DraftSavedWithoutBody {
        r#type: String,
        title: String,
        sequence: i64,
    }

    let (project_id, db, pool) = http_projection_fixture(&[1, 2]).await?;
    let document = DraftSavedWithoutBody {
        r#type: "DraftSaved".into(),
        title: "記事 A-3".into(),
        sequence: 3,
    };
    db.fluent()
        .insert()
        .into("events")
        .document_id("3")
        .parent(db.parent_path("articles", "article-a")?)
        .object(&document)
        .execute::<DraftSavedWithoutBody>()
        .await?;

    let logs = LogBuffer::default();
    let _guard = logs.capture();
    assert_500_preserves_first_draft(&project_id, db, pool).await?;
    let log = logs.error_log();
    assert_eq!(log["message"], "Failed to load Firestore history");
    assert_eq!(log["operation"], "load_history");
    assert_eq!(log["error_kind"], "deserialize");
    assert!(!log.to_string().contains(&document.title));
    assert!(!log.to_string().contains("本文 A-2"));
    Ok(())
}

async fn assert_500_preserves_first_draft(
    project_id: &str,
    db: FirestoreDb,
    pool: sqlx::PgPool,
) -> Result<(), Box<dyn std::error::Error>> {
    sqlx::query(
        "INSERT INTO drafts (article_id, title, body, sequence) VALUES ('article-a', '記事 A-1', '本文 A-1', 1)",
    )
    .execute(&pool)
    .await?;

    let request =
        common::document_created_request(project_id, "articles/article-a/events/3").map(Body::from);
    let response = router(db, pool.clone()).oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

    let mut connection = pool.acquire().await?;
    let rows = read_drafts(&mut connection).await?;
    assert_eq!(
        rows,
        [("article-a".into(), "記事 A-1".into(), "本文 A-1".into(), 1)]
    );
    Ok(())
}

#[tokio::test]
async fn projects_latest_draft_on_notification() -> Result<(), Box<dyn std::error::Error>> {
    let host = std::env::var("FIRESTORE_EMULATOR_HOST")?;
    assert!(!host.trim().is_empty());
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let db = FirestoreDb::new(format!("demo-proj-{nonce}")).await?;
    insert_history(&db, "article-a", "A-", &[1, 2, 3]).await?;
    insert_history(&db, "article-b", "B-", &[1]).await?;
    let mut connection = empty_read_model().await?;

    let path = ArticleEventPath::parse("articles/article-a/events/2").unwrap();
    project_notification(&db, &mut connection, &path).await?;

    let rows = read_drafts(&mut connection).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0],
        ("article-a".into(), "記事 A-3".into(), "本文 A-3".into(), 3)
    );
    Ok(())
}

async fn assert_notifications_match_rebuild(
    sequences: &[i64],
) -> Result<(), Box<dyn std::error::Error>> {
    let host = std::env::var("FIRESTORE_EMULATOR_HOST")?;
    assert!(!host.trim().is_empty());
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let db = FirestoreDb::new(format!("demo-cmp-{nonce}")).await?;
    insert_history(&db, "article-a", "A-", &[1, 2, 3]).await?;
    let mut projected = empty_read_model().await?;
    let mut rebuilt = empty_read_model().await?;

    for sequence in sequences {
        let document = format!("articles/article-a/events/{sequence}");
        let path = ArticleEventPath::parse(&document).unwrap();
        project_notification(&db, &mut projected, &path).await?;
    }
    rebuild_draft(&db, &mut rebuilt, "article-a").await?;

    let rows = read_drafts(&mut projected).await?;
    assert_eq!(rows, read_drafts(&mut rebuilt).await?);
    assert_eq!(
        rows,
        [("article-a".into(), "記事 A-3".into(), "本文 A-3".into(), 3)]
    );
    Ok(())
}

#[tokio::test]
async fn duplicate_notifications_match_rebuild() -> Result<(), Box<dyn std::error::Error>> {
    assert_notifications_match_rebuild(&[1, 2, 2, 3, 3]).await
}

#[tokio::test]
async fn reverse_order_notifications_match_rebuild() -> Result<(), Box<dyn std::error::Error>> {
    assert_notifications_match_rebuild(&[3, 2, 1]).await
}

#[tokio::test]
async fn loads_only_the_notified_article_history() -> Result<(), Box<dyn std::error::Error>> {
    let host = std::env::var("FIRESTORE_EMULATOR_HOST")?;
    assert!(!host.trim().is_empty());
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let db = FirestoreDb::new(format!("demo-evt-{nonce}")).await?;
    insert_history(&db, "article-a", "A-", &[3, 1, 2]).await?;
    insert_history(&db, "article-b", "B-", &[1]).await?;

    let path =
        ArticleEventPath::parse("articles/article-a/events/3").expect("valid event document path");
    let history = load_history(&db, path.article_id()).await?;

    assert_eq!(history.len(), 3);
    for (event, sequence) in history.iter().zip(1..=3) {
        assert_eq!(event.article_id, "article-a");
        assert_eq!(event.sequence, sequence);
        assert_eq!(event.title, format!("記事 A-{sequence}"));
        assert_eq!(event.body, format!("本文 A-{sequence}"));
    }
    Ok(())
}

#[tokio::test]
async fn loads_events_newer_than_the_notification() -> Result<(), Box<dyn std::error::Error>> {
    let host = std::env::var("FIRESTORE_EMULATOR_HOST")?;
    assert!(!host.trim().is_empty());
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let db = FirestoreDb::new(format!("demo-late-{nonce}")).await?;
    insert_history(&db, "article-a", "A-", &[3, 1, 2]).await?;

    let path =
        ArticleEventPath::parse("articles/article-a/events/2").expect("valid event document path");
    let history = load_history(&db, path.article_id()).await?;

    let sequences: Vec<_> = history.iter().map(|event| event.sequence).collect();
    assert_eq!(sequences, [1, 2, 3]);
    assert_eq!(history[2].article_id, "article-a");
    assert_eq!(history[2].title, "記事 A-3");
    assert_eq!(history[2].body, "本文 A-3");
    Ok(())
}

async fn isolated_firestore() -> Result<FirestoreDb, Box<dyn std::error::Error>> {
    let host = std::env::var("FIRESTORE_EMULATOR_HOST")?;
    assert!(!host.trim().is_empty());
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    Ok(FirestoreDb::new(format!("demo-all-{nonce}")).await?)
}

#[tokio::test]
async fn rebuilds_the_latest_draft_for_each_article() -> Result<(), Box<dyn std::error::Error>> {
    let db = isolated_firestore().await?;
    insert_history(&db, "article-a", "A-", &[3, 1, 2]).await?;
    insert_history(&db, "article-b", "B-", &[2, 1]).await?;
    let mut connection = empty_read_model().await?;

    rebuild_all_drafts(&db, &mut connection).await?;

    let rows = read_drafts(&mut connection).await?;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        ("article-a".into(), "記事 A-3".into(), "本文 A-3".into(), 3)
    );
    assert_eq!(
        rows[1],
        ("article-b".into(), "記事 B-2".into(), "本文 B-2".into(), 2)
    );
    Ok(())
}

#[tokio::test]
async fn skips_other_events_when_rebuilding_all_drafts() -> Result<(), Box<dyn std::error::Error>> {
    let db = isolated_firestore().await?;
    insert_history(&db, "article-a", "A-", &[1, 3]).await?;
    insert_other_event(&db, "article-a", 2).await?;
    insert_history(&db, "article-b", "B-", &[1]).await?;
    insert_other_event(&db, "article-b", 2).await?;
    insert_other_event(&db, "article-c", 1).await?;
    let mut connection = empty_read_model().await?;

    rebuild_all_drafts(&db, &mut connection).await?;

    let rows = read_drafts(&mut connection).await?;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        ("article-a".into(), "記事 A-3".into(), "本文 A-3".into(), 3)
    );
    assert_eq!(
        rows[1],
        ("article-b".into(), "記事 B-1".into(), "本文 B-1".into(), 1)
    );
    Ok(())
}

#[tokio::test]
async fn rebuilds_one_draft_from_three_events() -> Result<(), Box<dyn std::error::Error>> {
    let (db, article_id) = seed_history(&[1, 2, 3]).await?;
    let mut connection = empty_read_model().await?;

    rebuild_draft(&db, &mut connection, &article_id).await?;

    let rows = read_drafts(&mut connection).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0], (article_id, "記事 3".into(), "本文 3".into(), 3));
    Ok(())
}

#[tokio::test]
async fn rebuilding_the_same_history_preserves_the_latest_draft()
-> Result<(), Box<dyn std::error::Error>> {
    let (db, article_id) = seed_history(&[1, 2, 3]).await?;
    let mut connection = empty_read_model().await?;

    rebuild_draft(&db, &mut connection, &article_id).await?;
    let first = read_drafts(&mut connection).await?;

    rebuild_draft(&db, &mut connection, &article_id).await?;
    let second = read_drafts(&mut connection).await?;

    assert_eq!(first, [(article_id, "記事 3".into(), "本文 3".into(), 3)]);
    assert_eq!(second, first);
    Ok(())
}

#[tokio::test]
async fn failed_rebuild_rolls_back_sequence_two() -> Result<(), Box<dyn std::error::Error>> {
    let (db, article_id) = seed_history(&[1, 2, 3]).await?;
    let mut connection = empty_read_model().await?;
    sqlx::query(
        "INSERT INTO drafts (article_id, title, body, sequence) VALUES ($1, '記事 1', '本文 1', 1)",
    )
    .bind(&article_id)
    .execute(&mut connection)
    .await?;
    sqlx::query("ALTER TABLE drafts ADD CONSTRAINT reject_sequence_three CHECK (sequence <> 3)")
        .execute(&mut connection)
        .await?;

    let error = rebuild_draft(&db, &mut connection, &article_id)
        .await
        .expect_err("sequence 3 must violate the test constraint");
    let database_error = error
        .downcast_ref::<sqlx::Error>()
        .and_then(sqlx::Error::as_database_error)
        .expect("expected a PostgreSQL error");
    assert_eq!(database_error.code().as_deref(), Some("23514"));
    assert_eq!(database_error.constraint(), Some("reject_sequence_three"));

    let rows = read_drafts(&mut connection).await?;
    assert_eq!(rows, [(article_id, "記事 1".into(), "本文 1".into(), 1)]);
    Ok(())
}

async fn insert_other_event(
    db: &FirestoreDb,
    article_id: &str,
    sequence: i64,
) -> firestore::FirestoreResult<()> {
    #[derive(Serialize, Deserialize)]
    struct OtherEvent {
        r#type: String,
        sequence: i64,
    }

    db.fluent()
        .insert()
        .into("events")
        .document_id(sequence.to_string())
        .parent(db.parent_path("articles", article_id)?)
        .object(&OtherEvent {
            r#type: "OtherEvent".into(),
            sequence,
        })
        .execute::<OtherEvent>()
        .await?;
    Ok(())
}

#[tokio::test]
async fn skips_other_events_in_draft_history() -> Result<(), Box<dyn std::error::Error>> {
    let (db, article_id) = seed_history(&[3, 1]).await?;
    insert_other_event(&db, &article_id, 2).await?;

    let history = load_history(&db, &article_id).await?;
    assert_eq!(history.len(), 2);
    for (event, sequence) in history.iter().zip([1, 3]) {
        assert_eq!(event.article_id, article_id);
        assert_eq!(event.sequence, sequence);
        assert_eq!(event.title, format!("記事 {sequence}"));
        assert_eq!(event.body, format!("本文 {sequence}"));
    }
    Ok(())
}

#[tokio::test]
async fn reads_history_in_numeric_sequence_order() -> Result<(), Box<dyn std::error::Error>> {
    let (db, article_id) = seed_history(&[3, 10, 1, 2]).await?;
    let history = load_history(&db, &article_id).await?;
    assert_eq!(history.len(), 4);
    for (event, sequence) in history.iter().zip([1, 2, 3, 10]) {
        assert_eq!(event.article_id, article_id);
        assert_eq!(event.sequence, sequence);
        assert_eq!(event.title, format!("記事 {sequence}"));
        assert_eq!(event.body, format!("本文 {sequence}"));
    }
    Ok(())
}

#[tokio::test]
async fn reads_draft_saved_by_scala_api() -> Result<(), Box<dyn std::error::Error>> {
    let host = std::env::var("FIRESTORE_EMULATOR_HOST")?;
    assert!(!host.trim().is_empty());
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let article_id = format!("rust-contract-{nonce}");
    let status = Command::new("sbt")
        .current_dir("../api")
        .args(["--server", "--no-server"])
        .arg(format!(
            "Test / runMain morecat.SaveDraftFixture {article_id}"
        ))
        .status()?;
    assert!(status.success(), "Scala fixture failed");

    let db = FirestoreDb::new("demo-morecat").await?;
    let event = load_draft(&db, &article_id, 1)
        .await?
        .expect("missing DraftSaved");
    assert_eq!(event.article_id, article_id);
    assert_eq!(event.title, "最初の記事");
    assert_eq!(event.body, "こんにちは");
    assert_eq!(event.sequence, 1);
    Ok(())
}
