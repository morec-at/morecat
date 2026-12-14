use morecat_read_model_updater::draft::{DraftSaved, apply_event};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::time::Duration;

const DRAFTS_SQL: &str = include_str!("../../../shared/database/read-models/drafts.sql");
type DraftRow = (String, String, String, i64);

fn first_draft() -> DraftSaved {
    DraftSaved {
        article_id: "article-a".into(),
        title: "最初の記事".into(),
        body: "こんにちは".into(),
        sequence: 1,
    }
}

#[tokio::test]
async fn projects_the_first_draft_saved_as_one_row() -> Result<(), Box<dyn std::error::Error>> {
    let first = first_draft();
    assert_projection(&[&first], &first).await
}

#[tokio::test]
async fn updates_the_same_draft_at_sequence_two_without_adding_a_row()
-> Result<(), Box<dyn std::error::Error>> {
    let first = first_draft();
    let updated = updated_draft();
    assert_projection(&[&first, &updated], &updated).await
}

fn updated_draft() -> DraftSaved {
    DraftSaved {
        article_id: "article-a".into(),
        title: "更新した記事".into(),
        body: "こんにちは、世界".into(),
        sequence: 2,
    }
}

#[tokio::test]
async fn ignores_an_older_sequence() -> Result<(), Box<dyn std::error::Error>> {
    let updated = updated_draft();
    let older = first_draft();
    assert_projection(&[&updated, &older], &updated).await
}

#[tokio::test]
async fn ignores_the_same_sequence_even_if_content_differs()
-> Result<(), Box<dyn std::error::Error>> {
    let updated = updated_draft();
    let same_sequence = DraftSaved {
        title: "別のタイトル".into(),
        body: "別の本文".into(),
        ..updated_draft()
    };
    assert_projection(&[&updated, &same_sequence], &updated).await
}

#[tokio::test]
async fn keeps_sequence_three_after_blocked_sequence_two_commits()
-> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("TEST_DATABASE_URL")?;
    let mut a = PgConnection::connect(&url).await?;
    let mut b = PgConnection::connect(&url).await?;
    let b_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut b)
        .await?;
    // Only the numeric backend PID is interpolated into these DDL statements.
    let schema = format!("draft_test_{b_pid}");
    sqlx::query(AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&mut a)
        .await?;
    let latest = DraftSaved {
        title: "最新の記事".into(),
        body: "最新の本文".into(),
        sequence: 3,
        ..first_draft()
    };
    let result = concurrent_projection(&mut a, b, b_pid, &schema, &latest).await;
    sqlx::query(AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&mut a)
        .await?;
    assert_single_draft(&result?, &latest);
    Ok(())
}

async fn concurrent_projection(
    a: &mut PgConnection,
    mut b: PgConnection,
    b_pid: i32,
    schema: &str,
    latest: &DraftSaved,
) -> Result<Vec<DraftRow>, Box<dyn std::error::Error>> {
    for connection in [&mut *a, &mut b] {
        sqlx::query("SELECT set_config('search_path', $1, false)")
            .bind(schema)
            .execute(connection)
            .await?;
    }
    sqlx::query(DRAFTS_SQL).execute(&mut *a).await?;
    apply_event(a, &first_draft()).await?;
    let mut newer = a.begin().await?;
    apply_event(&mut newer, latest).await?;
    let older = tokio::spawn(async move {
        let mut tx = b.begin().await?;
        sqlx::query("SET LOCAL lock_timeout = '10s'")
            .execute(&mut *tx)
            .await?;
        apply_event(&mut tx, &updated_draft()).await?;
        tx.commit().await
    });

    tokio::time::timeout(Duration::from_secs(5), async {
        while !sqlx::query_scalar::<_, bool>("SELECT pg_backend_pid() = ANY(pg_blocking_pids($1))")
            .bind(b_pid)
            .fetch_one(&mut *newer)
            .await?
        {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    newer.commit().await?;
    older.await??;
    Ok(read_drafts(a).await?)
}

async fn assert_projection(
    events: &[&DraftSaved],
    expected: &DraftSaved,
) -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("TEST_DATABASE_URL")?;
    let mut connection = PgConnection::connect(&url).await?;
    let mut tx = connection.begin().await?;
    // Keep the table local to this session so tests can run in parallel.
    sqlx::query("SET LOCAL search_path TO pg_temp")
        .execute(&mut *tx)
        .await?;
    sqlx::query(DRAFTS_SQL).execute(&mut *tx).await?;
    for event in events {
        apply_event(&mut tx, event).await?;
    }

    let rows = read_drafts(&mut tx).await?;
    tx.rollback().await?;
    assert_single_draft(&rows, expected);
    Ok(())
}

async fn read_drafts(connection: &mut PgConnection) -> Result<Vec<DraftRow>, sqlx::Error> {
    sqlx::query_as("SELECT article_id, title, body, sequence FROM drafts")
        .fetch_all(connection)
        .await
}

fn assert_single_draft(rows: &[DraftRow], expected: &DraftSaved) {
    assert_eq!(rows.len(), 1);
    let (article_id, title, body, sequence) = &rows[0];
    assert_eq!(article_id, &expected.article_id);
    assert_eq!(title, &expected.title);
    assert_eq!(body, &expected.body);
    assert_eq!(*sequence, expected.sequence);
}
