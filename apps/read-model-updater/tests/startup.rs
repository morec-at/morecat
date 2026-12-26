mod common;

use axum::http::Request;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn starts_http_server_with_valid_config() {
    let status = post_to_rmu(Request::post("/").body(Vec::new()).unwrap());
    assert!(status.starts_with("HTTP/1.1 400 "), "{status}");
}

#[test]
fn accepts_valid_eventarc_notification() {
    let status = post_to_rmu(common::document_created_request(
        "demo-morecat",
        "articles/article-a/events/3",
    ));
    assert!(status.starts_with("HTTP/1.1 204 "), "{status}");
}

fn post_to_rmu(request: Request<Vec<u8>>) -> String {
    assert!(
        !std::env::var("FIRESTORE_EMULATOR_HOST")
            .unwrap()
            .trim()
            .is_empty()
    );
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_morecat-read-model-updater"))
            .env("FIRESTORE_PROJECT_ID", "demo-morecat")
            .env("FIRESTORE_DATABASE_ID", "(default)")
            .env("DATABASE_URL", std::env::var("TEST_DATABASE_URL").unwrap())
            .env("PORT", addr.port().to_string())
            .spawn()
            .unwrap(),
    );

    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    let mut stream = loop {
        match TcpStream::connect_timeout(&addr, Duration::from_millis(100)) {
            Ok(stream) => break stream,
            Err(error) => {
                if let Some(status) = server.0.try_wait().unwrap() {
                    panic!("RMU exited with {status} before accepting connections: {error}");
                }
                assert!(Instant::now() < deadline, "RMU startup timed out: {error}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    stream.set_read_timeout(Some(timeout)).unwrap();
    stream.set_write_timeout(Some(timeout)).unwrap();
    let (parts, body) = request.into_parts();
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: {addr}\r\n",
        parts.method, parts.uri
    );
    for (name, value) in &parts.headers {
        head.push_str(&format!("{name}: {}\r\n", value.to_str().unwrap()));
    }
    write!(
        stream,
        "{head}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .unwrap();
    stream.write_all(&body).unwrap();
    let mut status = String::new();
    BufReader::new(stream).read_line(&mut status).unwrap();
    status
}

#[test]
fn fails_to_start_without_project_id() {
    let output = Command::new(env!("CARGO_BIN_EXE_morecat-read-model-updater"))
        .env_remove("FIRESTORE_PROJECT_ID")
        .env("FIRESTORE_DATABASE_ID", "test-database")
        .output()
        .unwrap();

    assert_ne!(output.status.code().expect("expected an exit code"), 0);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("FIRESTORE_PROJECT_ID"), "{stderr}");
}
