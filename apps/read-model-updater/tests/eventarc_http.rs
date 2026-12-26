mod common;

use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode};
use firestore::FirestoreDb;
use morecat_read_model_updater::http::router;
use sqlx::PgPool;
use tower::ServiceExt;

async fn test_router() -> axum::Router {
    assert!(
        !std::env::var("FIRESTORE_EMULATOR_HOST")
            .unwrap()
            .trim()
            .is_empty()
    );
    let db = FirestoreDb::new("demo-morecat").await.unwrap();
    let pool = PgPool::connect_lazy(&std::env::var("TEST_DATABASE_URL").unwrap()).unwrap();
    router(db, pool)
}

fn document_created_request() -> Request<Body> {
    common::document_created_request("demo-morecat", "articles/article-a/events/3").map(Body::from)
}

#[tokio::test]
async fn accepts_firestore_document_created_notification() {
    let response = test_router()
        .await
        .oneshot(document_created_request())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn rejects_notification_without_ce_document() {
    let mut request = document_created_request();
    request.headers_mut().remove("ce-document");

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_empty_ce_document() {
    let mut request = document_created_request();
    request
        .headers_mut()
        .insert("ce-document", HeaderValue::from_static(""));

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_whitespace_only_ce_document() {
    let mut request = document_created_request();
    request
        .headers_mut()
        .insert("ce-document", HeaderValue::from_static("   "));

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_document_in_users_collection() {
    let mut request = document_created_request();
    request.headers_mut().insert(
        "ce-document",
        HeaderValue::from_static("users/user-a/events/3"),
    );

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_non_firestore_source() {
    let mut request = document_created_request();
    request.headers_mut().insert(
        "ce-source",
        HeaderValue::from_static(
            "//storage.googleapis.com/projects/demo-morecat/databases/(default)",
        ),
    );

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

async fn assert_source_path_rejected(path: &str) {
    let mut request = document_created_request();
    let source = format!("//firestore.googleapis.com/{path}");
    request
        .headers_mut()
        .insert("ce-source", HeaderValue::from_str(&source).unwrap());

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_source_from_another_project() {
    assert_source_path_rejected("projects/other-project/databases/(default)").await;
}

#[tokio::test]
async fn rejects_source_from_another_database() {
    assert_source_path_rejected("projects/demo-morecat/databases/other-db").await;
}

#[tokio::test]
async fn rejects_source_with_wrong_projects_segment() {
    assert_source_path_rejected("users/demo-morecat/databases/(default)").await;
}

#[tokio::test]
async fn rejects_source_with_empty_project_id() {
    assert_source_path_rejected("projects//databases/(default)").await;
}

#[tokio::test]
async fn rejects_source_with_wrong_databases_segment() {
    assert_source_path_rejected("projects/demo-morecat/collections/(default)").await;
}

#[tokio::test]
async fn rejects_source_with_empty_database_id() {
    assert_source_path_rejected("projects/demo-morecat/databases/").await;
}

#[tokio::test]
async fn rejects_source_with_missing_database_path() {
    assert_source_path_rejected("projects/demo-morecat").await;
}

#[tokio::test]
async fn rejects_source_with_extra_segment() {
    assert_source_path_rejected("projects/demo-morecat/databases/(default)/documents").await;
}

#[tokio::test]
async fn rejects_source_with_trailing_slash() {
    assert_source_path_rejected("projects/demo-morecat/databases/(default)/").await;
}

#[tokio::test]
async fn rejects_notification_without_ce_source() {
    let mut request = document_created_request();
    request.headers_mut().remove("ce-source");

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_empty_ce_source() {
    let mut request = document_created_request();
    request
        .headers_mut()
        .insert("ce-source", HeaderValue::from_static(""));

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_whitespace_only_ce_source() {
    let mut request = document_created_request();
    request
        .headers_mut()
        .insert("ce-source", HeaderValue::from_static("   "));

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_notification_without_ce_id() {
    let mut request = document_created_request();
    request.headers_mut().remove("ce-id");

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_empty_ce_id() {
    let mut request = document_created_request();
    request
        .headers_mut()
        .insert("ce-id", HeaderValue::from_static(""));

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_whitespace_only_ce_id() {
    let mut request = document_created_request();
    request
        .headers_mut()
        .insert("ce-id", HeaderValue::from_static("   "));

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_notification_without_ce_specversion() {
    let mut request = document_created_request();
    request.headers_mut().remove("ce-specversion");

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_unsupported_ce_specversion() {
    let mut request = document_created_request();
    request
        .headers_mut()
        .insert("ce-specversion", HeaderValue::from_static("0.3"));

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_notification_without_ce_type() {
    let mut request = document_created_request();
    request.headers_mut().remove("ce-type");

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_firestore_document_updated_notification() {
    let mut request = document_created_request();
    request.headers_mut().insert(
        "ce-type",
        HeaderValue::from_static("google.cloud.firestore.document.v1.updated"),
    );

    let response = test_router().await.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
