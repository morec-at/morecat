use crate::eventarc::{ArticleEventPath, ProjectionError, project_notification};
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use firestore::FirestoreDb;
use firestore::errors::FirestoreError;
use sqlx::PgPool;
use std::env::{self, VarError};
use std::fmt;

#[derive(Debug, PartialEq)]
pub enum ConfigError {
    Env(&'static str, VarError),
    Blank(&'static str),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Env(name, VarError::NotPresent) => write!(f, "{name} is not set"),
            Self::Env(name, VarError::NotUnicode(_)) => write!(f, "{name} is not valid Unicode"),
            Self::Blank(name) => write!(f, "{name} must not be blank"),
        }
    }
}

impl std::error::Error for ConfigError {}

pub struct FirestoreConfig {
    pub project_id: String,
    pub database_id: String,
}

impl FirestoreConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_env_with(|name| env::var(name))
    }

    fn from_env_with(get: impl Fn(&str) -> Result<String, VarError>) -> Result<Self, ConfigError> {
        let read_id = |name: &'static str| match get(name) {
            Ok(value) if value.trim().is_empty() => Err(ConfigError::Blank(name)),
            Ok(value) => Ok(value),
            Err(error) => Err(ConfigError::Env(name, error)),
        };

        Ok(Self {
            project_id: read_id("FIRESTORE_PROJECT_ID")?,
            database_id: match read_id("FIRESTORE_DATABASE_ID") {
                Ok(value) => value,
                Err(ConfigError::Env(_, VarError::NotPresent)) => "(default)".to_owned(),
                Err(error) => return Err(error),
            },
        })
    }
}

#[derive(Clone)]
struct AppState {
    source: String,
    db: FirestoreDb,
    pool: PgPool,
}

pub fn router(db: FirestoreDb, pool: PgPool) -> Router {
    let source = format!("//firestore.googleapis.com/{}", db.get_database_path());
    Router::new()
        .route("/", post(handle_event))
        .with_state(AppState { source, db, pool })
}

fn non_blank_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.trim().is_empty())
}

fn sql_error_kind(error: &sqlx::Error) -> &'static str {
    match error {
        sqlx::Error::PoolClosed => "pool_closed",
        sqlx::Error::PoolTimedOut => "pool_timeout",
        sqlx::Error::Database(source) if source.is_check_violation() => "check_violation",
        sqlx::Error::Database(_) => "database",
        sqlx::Error::Io(_) => "io",
        _ => "other",
    }
}

async fn handle_event(State(state): State<AppState>, headers: HeaderMap) -> StatusCode {
    let Some(document) = non_blank_header(&headers, "ce-document") else {
        return StatusCode::BAD_REQUEST;
    };
    let (Some(event_id), Some(path)) = (
        non_blank_header(&headers, "ce-id"),
        ArticleEventPath::parse(document),
    ) else {
        return StatusCode::BAD_REQUEST;
    };
    if non_blank_header(&headers, "ce-source") != Some(state.source.as_str())
        || non_blank_header(&headers, "ce-specversion") != Some("1.0")
        || non_blank_header(&headers, "ce-type")
            != Some("google.cloud.firestore.document.v1.created")
    {
        return StatusCode::BAD_REQUEST;
    }

    let article_id = path.article_id();
    let mut connection = match state.pool.acquire().await {
        Ok(connection) => connection,
        Err(error) => {
            tracing::error!(
                severity = "ERROR",
                operation = "acquire_connection",
                error_kind = sql_error_kind(&error),
                event_id,
                article_id,
                "Failed to acquire PostgreSQL connection"
            );
            return StatusCode::INTERNAL_SERVER_ERROR;
        }
    };
    match project_notification(&state.db, &mut connection, &path).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(error) => {
            let (operation, error_kind) = match &error {
                ProjectionError::LoadHistory(source) => {
                    let kind = match source {
                        FirestoreError::DeserializeError(_) => "deserialize",
                        FirestoreError::DatabaseError(_) => "database",
                        FirestoreError::NetworkError(_) => "network",
                        _ => "other",
                    };
                    ("load_history", kind)
                }
                ProjectionError::ApplyHistory(source) => ("apply_history", sql_error_kind(source)),
            };
            tracing::error!(
                severity = "ERROR",
                operation,
                error_kind,
                event_id,
                article_id,
                "{error}"
            );
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ConfigError, FirestoreConfig};
    use std::env::VarError;

    #[test]
    fn loads_firestore_config_from_env() {
        let config = FirestoreConfig::from_env_with(|name| match name {
            "FIRESTORE_PROJECT_ID" => Ok("demo-morecat".to_owned()),
            "FIRESTORE_DATABASE_ID" => Ok("test-database".to_owned()),
            _ => Err(VarError::NotPresent),
        })
        .unwrap();

        assert_eq!(config.project_id, "demo-morecat");
        assert_eq!(config.database_id, "test-database");
    }

    #[test]
    fn uses_default_database_when_database_id_is_missing() {
        let config = FirestoreConfig::from_env_with(|name| match name {
            "FIRESTORE_PROJECT_ID" => Ok("demo-morecat".to_owned()),
            _ => Err(VarError::NotPresent),
        })
        .unwrap();

        assert_eq!(config.project_id, "demo-morecat");
        assert_eq!(config.database_id, "(default)");
    }

    #[test]
    fn returns_error_when_project_id_is_missing() {
        let result = FirestoreConfig::from_env_with(|name| match name {
            "FIRESTORE_PROJECT_ID" => Err(VarError::NotPresent),
            "FIRESTORE_DATABASE_ID" => Ok("test-database".to_owned()),
            _ => panic!("unexpected environment variable: {name}"),
        });

        assert_eq!(
            result.err(),
            Some(ConfigError::Env(
                "FIRESTORE_PROJECT_ID",
                VarError::NotPresent
            ))
        );
    }

    fn assert_blank_rejected(variable: &'static str, value: &str) {
        let result = FirestoreConfig::from_env_with(|name| match name {
            _ if name == variable => Ok(value.to_owned()),
            "FIRESTORE_PROJECT_ID" => Ok("demo-morecat".to_owned()),
            "FIRESTORE_DATABASE_ID" => Ok("test-database".to_owned()),
            _ => panic!("unexpected environment variable: {name}"),
        });
        assert_eq!(result.err(), Some(ConfigError::Blank(variable)));
    }

    #[test]
    fn rejects_empty_project_id() {
        assert_blank_rejected("FIRESTORE_PROJECT_ID", "");
    }

    #[test]
    fn rejects_whitespace_only_project_id() {
        assert_blank_rejected("FIRESTORE_PROJECT_ID", "   ");
    }

    #[test]
    fn rejects_empty_database_id() {
        assert_blank_rejected("FIRESTORE_DATABASE_ID", "");
    }

    #[test]
    fn rejects_whitespace_only_database_id() {
        assert_blank_rejected("FIRESTORE_DATABASE_ID", "   ");
    }
}
