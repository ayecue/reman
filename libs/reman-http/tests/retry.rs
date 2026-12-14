use std::time::{Duration, Instant, SystemTime};

use reman_http::{HttpRequest, HttpResponse, RetryDecision, RetryPolicy};

use crate::support::RetryFixture;

#[test]
fn should_send_a_get_again_after_a_server_error() {
    let fixture = RetryFixture::new();

    let (response, log) = fixture.send(
        "GET",
        vec![
            RetryFixture::create_response(502, &[]),
            RetryFixture::create_response(500, &[]),
        ],
    );

    assert_eq!(response.status, 404);
    assert_eq!(fixture.server.request_count(), 3);
    assert_eq!(log.len(), 2);
    assert!(
        log[0].ends_with("returned HTTP 502: sending it again in 1 s"),
        "{log:?}"
    );
}

#[test]
fn should_wait_as_retry_after_says() {
    let fixture = RetryFixture::new();
    let start = Instant::now();

    let (response, log) = fixture.send(
        "GET",
        vec![RetryFixture::create_response(429, &[("Retry-After", "1")])],
    );

    assert_eq!(response.status, 404);
    assert!(start.elapsed() >= Duration::from_secs(1));
    assert!(
        log[0].ends_with("returned HTTP 429: sending it again in 1 s"),
        "{log:?}"
    );
}

#[test]
fn should_wait_for_the_reset_of_github_secondary_rate_limit() {
    let fixture = RetryFixture::new();
    let reset = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 1;

    let (response, _) = fixture.send(
        "GET",
        vec![RetryFixture::create_response(
            403,
            &[
                ("X-RateLimit-Remaining", "0"),
                ("X-RateLimit-Reset", &reset.to_string()),
            ],
        )],
    );

    assert_eq!(response.status, 404);
    assert_eq!(fixture.server.request_count(), 2);
}

#[test]
fn should_accept_a_forbidden_get_without_a_rate_limit() {
    let fixture = RetryFixture::new();

    let (response, log) = fixture.send("GET", vec![RetryFixture::create_response(403, &[])]);

    assert_eq!(response.status, 403);
    assert_eq!(fixture.server.request_count(), 1);
    assert!(log.is_empty());
}

#[test]
fn should_send_a_post_again_only_when_the_server_says_it_didnt_process_it() {
    let server_error = RetryFixture::new();
    let retryable_server_error = RetryFixture::new();
    let rate_limit_without_header = RetryFixture::new();

    let (server_error_response, _) =
        server_error.send("POST", vec![RetryFixture::create_response(500, &[])]);
    let (retry_response, _) = retryable_server_error.send(
        "POST",
        vec![RetryFixture::create_response(503, &[("Retry-After", "0")])],
    );
    let (rate_limit_response, _) =
        rate_limit_without_header.send("POST", vec![RetryFixture::create_response(429, &[])]);

    assert_eq!(server_error_response.status, 500);
    assert_eq!(server_error.server.request_count(), 1);
    assert_eq!(retry_response.status, 201);
    assert_eq!(retryable_server_error.server.request_count(), 2);
    assert_eq!(rate_limit_response.status, 429);
    assert_eq!(rate_limit_without_header.server.request_count(), 1);
}

#[test]
fn should_give_up_after_the_last_attempt() {
    let fixture = RetryFixture::new();
    let attempts = fixture.policy.attempts as usize;

    let (response, log) = fixture.send(
        "GET",
        vec![RetryFixture::create_response(500, &[]); attempts + 1],
    );

    assert_eq!(response.status, 500);
    assert_eq!(fixture.server.request_count(), attempts);
    assert!(
        log.last()
            .unwrap()
            .ends_with("returned HTTP 500 after 5 attempts: giving up"),
        "{log:?}"
    );
}

#[test]
fn should_give_up_on_a_wait_beyond_the_total() {
    let fixture = RetryFixture::new();

    let (response, log) = fixture.send(
        "GET",
        vec![RetryFixture::create_response(
            429,
            &[("Retry-After", "3600")],
        )],
    );

    assert_eq!(response.status, 429);
    assert_eq!(fixture.server.request_count(), 1);
    assert!(
        log[0].ends_with(
            "returned HTTP 429 with a wait of 3600 s, more than the 180 s left to wait: giving up"
        ),
        "{log:?}"
    );
}

#[test]
fn should_read_retry_after_as_an_http_date() {
    let request = HttpRequest::new("GET", "https://api.github.com/repos/o/n");
    let response = HttpResponse {
        status: 503,
        headers: vec![(
            "retry-after".to_owned(),
            "Sat, 12 Dec 2026 14:05:09 GMT".to_owned(),
        )],
        body: Vec::new(),
    };
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_084_309 - 30);

    assert_eq!(
        RetryPolicy::STANDARD.decide(&request, &response, 1, Duration::ZERO, now),
        RetryDecision::Wait(Duration::from_secs(30))
    );
}

#[test]
fn should_send_a_get_again_after_a_reset_connection() {
    let fixture = RetryFixture::new();

    let (response, log) = fixture.send("GET", vec![RetryFixture::create_response(0, &[])]);

    assert_eq!(response.status, 404);
    assert_eq!(fixture.server.request_count(), 2);
    assert!(log[0].contains("failed ("), "{log:?}");
}

#[test]
fn should_fail_a_post_on_a_reset_connection() {
    let fixture = RetryFixture::new();

    fixture
        .server
        .queue_responses("resource", vec![RetryFixture::create_response(0, &[])]);

    let error = reman_http::HttpClient::new()
        .send_with_retries(
            &HttpRequest::new("POST", &fixture.server.url("resource")),
            None,
            1 << 20,
            &fixture.policy,
            &mut |notice| panic!("a POST is never sent again: {notice:?}"),
        )
        .unwrap_err();

    assert!(format!("{error:#}").starts_with("POST "), "{error:#}");
    assert_eq!(fixture.server.request_count(), 1);
}
