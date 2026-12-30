use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use reman_test_support::FileServer;

#[test]
fn should_read_a_chunked_request_to_its_end_before_responding() {
    let server = FileServer::new();
    let mut stream = TcpStream::connect(server.base_url.trim_start_matches("http://")).unwrap();
    let mut response = String::new();

    for part in [
        "POST /resource HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
        "5\r\nhello\r\n",
        "0\r\n\r\n",
    ] {
        stream.write_all(part.as_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }

    stream.read_to_string(&mut response).unwrap();

    assert!(response.starts_with("HTTP/1.1 201 "), "{response}");
    assert_eq!(server.request_log()[0].body, b"hello");
}
