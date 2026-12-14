use sqlx::PgConnection;

pub struct DraftSaved {
    pub article_id: String,
    pub title: String,
    pub body: String,
    pub sequence: i64,
}

pub async fn apply_event(
    connection: &mut PgConnection,
    event: &DraftSaved,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO drafts (article_id, title, body, sequence)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (article_id) DO UPDATE SET
             title = EXCLUDED.title,
             body = EXCLUDED.body,
             sequence = EXCLUDED.sequence
         WHERE EXCLUDED.sequence > drafts.sequence",
    )
    .bind(&event.article_id)
    .bind(&event.title)
    .bind(&event.body)
    .bind(event.sequence)
    .execute(connection)
    .await?;
    Ok(())
}
