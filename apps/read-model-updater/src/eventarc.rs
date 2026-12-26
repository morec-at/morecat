use crate::draft::DraftSaved;
use crate::firestore_events::load_history;
use crate::rebuild::apply_history;
use firestore::errors::FirestoreError;
use firestore::{FirestoreDb, FirestoreResult};
use sqlx::PgConnection;
use std::fmt;

#[derive(Debug)]
pub enum ProjectionError {
    LoadHistory(FirestoreError),
    ApplyHistory(sqlx::Error),
}

impl fmt::Display for ProjectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LoadHistory(_) => "Failed to load Firestore history",
            Self::ApplyHistory(_) => "Failed to apply draft history",
        })
    }
}

impl std::error::Error for ProjectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::LoadHistory(error) => Some(error),
            Self::ApplyHistory(error) => Some(error),
        }
    }
}

pub async fn project_notification(
    db: &FirestoreDb,
    connection: &mut PgConnection,
    document: &str,
) -> Result<(), ProjectionError> {
    if let Some(history) = load_notification_history(db, document)
        .await
        .map_err(ProjectionError::LoadHistory)?
    {
        apply_history(connection, &history)
            .await
            .map_err(ProjectionError::ApplyHistory)?;
    }
    Ok(())
}

pub async fn load_notification_history(
    db: &FirestoreDb,
    document: &str,
) -> FirestoreResult<Option<Vec<DraftSaved>>> {
    let Some(article_id) = extract_article_id(document) else {
        return Ok(None);
    };
    load_history(db, article_id).await.map(Some)
}

pub fn extract_article_id(document: &str) -> Option<&str> {
    let (article_id, rest) = document.strip_prefix("articles/")?.split_once('/')?;
    let sequence = rest.strip_prefix("events/")?.parse::<i64>().ok()?;
    (!article_id.is_empty() && sequence > 0).then_some(article_id)
}

#[cfg(test)]
mod tests {
    use super::extract_article_id;

    #[test]
    fn extracts_article_id_from_event_document_path() {
        assert_eq!(
            extract_article_id("articles/article-a/events/3"),
            Some("article-a")
        );
    }

    #[test]
    fn rejects_events_in_the_users_collection() {
        assert_eq!(extract_article_id("users/user-a/events/3"), None);
    }

    #[test]
    fn rejects_non_event_subcollections() {
        assert_eq!(extract_article_id("articles/article-a/comments/3"), None);
    }

    #[test]
    fn rejects_missing_sequence() {
        assert_eq!(extract_article_id("articles/article-a/events"), None);
    }

    #[test]
    fn rejects_extra_path_segments() {
        assert_eq!(
            extract_article_id("articles/article-a/events/3/extra"),
            None
        );
    }

    #[test]
    fn rejects_empty_article_id() {
        assert_eq!(extract_article_id("articles//events/3"), None);
    }

    #[test]
    fn rejects_empty_sequence() {
        assert_eq!(extract_article_id("articles/article-a/events/"), None);
    }

    #[test]
    fn rejects_non_numeric_sequence() {
        assert_eq!(extract_article_id("articles/article-a/events/abc"), None);
    }

    #[test]
    fn rejects_zero_sequence() {
        assert_eq!(extract_article_id("articles/article-a/events/0"), None);
    }
}
