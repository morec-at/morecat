use firestore::FirestoreDb;
use morecat_read_model_updater::firestore_events::{load_draft, load_history};
use morecat_read_model_updater::rebuild::{rebuild_all_drafts, rebuild_draft};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::process::Command;
use std::time::SystemTime;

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

#[tokio::test]
async fn rebuilds_the_latest_draft_for_each_article() -> Result<(), Box<dyn std::error::Error>> {
    let host = std::env::var("FIRESTORE_EMULATOR_HOST")?;
    assert!(!host.trim().is_empty());
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let db = FirestoreDb::new(format!("demo-all-{nonce}")).await?;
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
