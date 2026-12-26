use crate::{
    draft::{DraftSaved, apply_event},
    firestore_events::{load_all_histories, load_history},
};
use firestore::FirestoreDb;
use sqlx::{Connection, PgConnection};

pub async fn rebuild_all_drafts(
    db: &FirestoreDb,
    connection: &mut PgConnection,
) -> Result<(), Box<dyn std::error::Error>> {
    let events = load_all_histories(db).await?;
    for history in events.chunk_by(|a, b| a.article_id == b.article_id) {
        apply_history(connection, history).await?;
    }
    Ok(())
}

pub async fn rebuild_draft(
    db: &FirestoreDb,
    connection: &mut PgConnection,
    article_id: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let events = load_history(db, article_id).await?;
    apply_history(connection, &events).await?;
    Ok(())
}

pub(crate) async fn apply_history(
    connection: &mut PgConnection,
    events: &[DraftSaved],
) -> Result<(), sqlx::Error> {
    let mut tx = connection.begin().await?;
    for event in events {
        apply_event(&mut tx, event).await?;
    }
    tx.commit().await
}
