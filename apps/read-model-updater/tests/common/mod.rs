use axum::http::Request;

pub fn document_created_request(project: &str, document: &str) -> Request<Vec<u8>> {
    let database = format!("projects/{project}/databases/(default)");
    let name = format!("{database}/documents/{document}");
    // DocumentEventData.value.name with single-byte protobuf lengths.
    assert!(name.len() + 2 < 128);
    let len = name.len() as u8;
    let mut data = vec![0x0a, len + 2, 0x0a, len];
    data.extend_from_slice(name.as_bytes());
    Request::post("/")
        .header("content-type", "application/protobuf")
        .header("ce-specversion", "1.0")
        .header("ce-id", "event-001")
        .header("ce-type", "google.cloud.firestore.document.v1.created")
        .header(
            "ce-source",
            format!("//firestore.googleapis.com/{database}"),
        )
        .header("ce-document", document)
        .body(data)
        .unwrap()
}
