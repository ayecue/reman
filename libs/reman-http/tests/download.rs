use std::sync::{Arc, Mutex};

use reman_http::HttpClient;
use reman_test_support::{FileServer, ServerResponse};

/// Writing a body in one call fails with `ENOBUFS` on macOS when the kernel lacks buffers for it, as when several
/// servers send large files at once.
#[test]
fn should_download_large_files_from_several_servers_at_once() {
    let body = (0..32 << 20)
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let servers = (0..12).map(|_| FileServer::new()).collect::<Vec<_>>();

    for server in &servers {
        server.add_file("large", &body);
    }

    std::thread::scope(|scope| {
        let downloads = servers
            .iter()
            .map(|server| scope.spawn(|| HttpClient::new().get(&server.url("large"), 64 << 20)))
            .collect::<Vec<_>>();

        for download in downloads {
            assert!(download.join().unwrap().unwrap().unwrap() == body);
        }
    });
}

#[test]
fn should_download_again_after_a_server_error() {
    let server = FileServer::new();
    let waits = Arc::new(Mutex::new(Vec::new()));
    let notices = Arc::clone(&waits);

    server.add_file("worker", b"binary");
    server.queue_responses(
        "worker",
        vec![ServerResponse {
            status: 503,
            headers: vec![("Retry-After".to_owned(), "1".to_owned())],
        }],
    );

    let body = HttpClient::new()
        .with_notices(move |notice| notices.lock().unwrap().push(notice.describe()))
        .get(&server.url("worker"), 1 << 10)
        .unwrap();

    assert_eq!(body.as_deref(), Some(&b"binary"[..]));
    assert_eq!(server.request_count(), 2);
    assert_eq!(waits.lock().unwrap().len(), 1);
}

#[test]
fn should_download_again_after_a_reset_connection() {
    let server = FileServer::new();

    server.add_file("worker", b"binary");
    server.queue_responses(
        "worker",
        vec![ServerResponse {
            status: 0,
            headers: Vec::new(),
        }],
    );

    let body = HttpClient::new()
        .get(&server.url("worker"), 1 << 10)
        .unwrap();

    assert_eq!(body.as_deref(), Some(&b"binary"[..]));
    assert_eq!(server.request_count(), 2);
}
