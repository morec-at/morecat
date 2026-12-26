use crate::firestore_events::load_history;
use crate::rebuild::apply_history;
use firestore::FirestoreDb;
use firestore::errors::FirestoreError;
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

#[derive(Debug, PartialEq, Eq)]
pub struct ArticleEventPath<'a> {
    article_id: &'a str,
}

impl<'a> ArticleEventPath<'a> {
    pub fn parse(document: &'a str) -> Option<Self> {
        let (article_id, rest) = document.strip_prefix("articles/")?.split_once('/')?;
        let sequence = rest.strip_prefix("events/")?.parse::<i64>().ok()?;
        (!article_id.is_empty() && sequence > 0).then_some(Self { article_id })
    }

    pub fn article_id(&self) -> &'a str {
        self.article_id
    }
}

pub async fn project_notification(
    db: &FirestoreDb,
    connection: &mut PgConnection,
    path: &ArticleEventPath<'_>,
) -> Result<(), ProjectionError> {
    let history = load_history(db, path.article_id())
        .await
        .map_err(ProjectionError::LoadHistory)?;
    apply_history(connection, &history)
        .await
        .map_err(ProjectionError::ApplyHistory)
}

#[cfg(test)]
mod tests {
    use super::ArticleEventPath;

    #[test]
    fn extracts_article_id_from_event_document_path() {
        assert_eq!(
            ArticleEventPath::parse("articles/article-a/events/3").map(|path| path.article_id()),
            Some("article-a")
        );
    }

    #[test]
    fn rejects_events_in_the_users_collection() {
        assert_eq!(ArticleEventPath::parse("users/user-a/events/3"), None);
    }

    #[test]
    fn rejects_non_event_subcollections() {
        assert_eq!(
            ArticleEventPath::parse("articles/article-a/comments/3"),
            None
        );
    }

    #[test]
    fn rejects_missing_sequence() {
        assert_eq!(ArticleEventPath::parse("articles/article-a/events"), None);
    }

    #[test]
    fn rejects_extra_path_segments() {
        assert_eq!(
            ArticleEventPath::parse("articles/article-a/events/3/extra"),
            None
        );
    }

    #[test]
    fn rejects_empty_article_id() {
        assert_eq!(ArticleEventPath::parse("articles//events/3"), None);
    }

    #[test]
    fn rejects_empty_sequence() {
        assert_eq!(ArticleEventPath::parse("articles/article-a/events/"), None);
    }

    #[test]
    fn rejects_non_numeric_sequence() {
        assert_eq!(
            ArticleEventPath::parse("articles/article-a/events/abc"),
            None
        );
    }

    #[test]
    fn rejects_zero_sequence() {
        assert_eq!(ArticleEventPath::parse("articles/article-a/events/0"), None);
    }
}
