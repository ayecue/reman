use std::time::{Duration, SystemTime};

use reman_protocol_client::host_client;
use reman_test_worker::ProbeHost;
use reman_worker_manager::WorkerKind;

use crate::support::WorkerFixture;

const TOKEN: &str = "probe-secret-4711";

#[test]
fn should_send_the_token_to_a_declared_origin() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);
    fixture.server.add_file("tag", b"");

    let manager = fixture.open(&lock, &[]);

    manager
        .set_token(0, WorkerKind::Host, ProbeHost::NAME, TOKEN)
        .unwrap();

    let tags = WorkerFixture::read_releases(&manager, &[fixture.server.url("tag")]).unwrap();
    let requests = fixture.probe_requests();

    assert_eq!(tags, [true]);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].header("authorization"),
        Some(format!("Probe {TOKEN}").as_str())
    );
}

#[test]
fn should_send_a_request_without_a_token_when_reman_has_none() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);

    let manager = fixture.open(&lock, &[]);

    WorkerFixture::read_releases(&manager, &[fixture.server.url("tag")]).unwrap();

    assert_eq!(fixture.probe_requests()[0].header("authorization"), None);
}

#[test]
fn should_refuse_an_origin_the_host_doesnt_declare() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);

    let manager = fixture.open(&lock, &[]);

    manager
        .set_token(0, WorkerKind::Host, ProbeHost::NAME, TOKEN)
        .unwrap();

    let error = format!(
        "{:#}",
        WorkerFixture::read_releases(&manager, &["http://127.0.0.1:1/tag".to_owned()]).unwrap_err()
    );

    assert!(
        error.contains(&format!(
            "the host probe declares no token origin http://127.0.0.1:1: reman sends its requests to {}",
            fixture.server.base_url
        )),
        "{error}"
    );
    assert!(error.contains("reman sent no request: "), "{error}");
    assert!(!error.contains(TOKEN), "{error}");
    assert!(fixture.probe_requests().is_empty());
}

#[test]
fn should_refuse_a_worker_authorization_header() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);

    let manager = fixture.open(&lock, &[]);
    let tag = format!(
        "{}{}",
        ProbeHost::AUTHORIZATION_PREFIX,
        fixture.server.url("tag")
    );

    let error = format!(
        "{:#}",
        WorkerFixture::read_releases(&manager, &[tag]).unwrap_err()
    );

    assert!(
        error.contains("a worker's request sets no `Authorization`: reman sets it"),
        "{error}"
    );
    assert!(fixture.probe_requests().is_empty());
}

#[test]
fn should_stream_a_file_body_from_disk() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();
    let asset = fixture.root().join("asset.bin");
    let bytes = (0..200_000u32)
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();

    std::fs::write(&asset, &bytes).unwrap();
    fixture.install(&lock);

    let traffic = fixture.root().join("traffic");
    let manager = fixture.open(
        &lock,
        &[("REMAN_TEST_TRAFFIC_FILE", traffic.to_str().unwrap())],
    );

    WorkerFixture::upload(&manager, &fixture.server.url("upload"), &asset).unwrap();
    drop(manager);

    let requests = fixture.probe_requests();
    let sent = std::fs::read(&traffic).unwrap();

    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].body, bytes);
    assert!(
        sent.len() < bytes.len(),
        "reman sent the worker {} bytes",
        sent.len()
    );
}

#[test]
fn should_never_send_the_token_to_the_worker() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);
    fixture.server.add_file("tag", b"");

    let traffic = fixture.root().join("traffic");
    let manager = fixture.open(
        &lock,
        &[
            ("REMAN_TEST_TRAFFIC_FILE", traffic.to_str().unwrap()),
            (ProbeHost::TOKEN_VARIABLE, TOKEN),
        ],
    );

    manager
        .set_token(0, WorkerKind::Host, ProbeHost::NAME, TOKEN)
        .unwrap();
    WorkerFixture::read_releases(&manager, &[fixture.server.url("tag")]).unwrap();
    WorkerFixture::read_releases(&manager, &["http://127.0.0.1:1/tag".to_owned()]).unwrap_err();
    assert_eq!(
        WorkerFixture::probe(&manager, &format!("env:{}", ProbeHost::TOKEN_VARIABLE)),
        None
    );
    drop(manager);

    let sent = std::fs::read(&traffic).unwrap();

    assert!(!sent.is_empty());
    assert!(
        !sent
            .windows(TOKEN.len())
            .any(|window| window == TOKEN.as_bytes()),
        "the worker received the token"
    );
    assert_eq!(
        fixture.probe_requests()[0].header("authorization"),
        Some(format!("Probe {TOKEN}").as_str())
    );
}

#[test]
fn should_send_a_worker_get_again_after_a_server_error() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);
    fixture.server.add_file("tag", b"");
    fixture.server.queue_responses(
        "tag",
        vec![reman_test_support::ServerResponse {
            status: 503,
            headers: vec![("Retry-After".to_owned(), "0".to_owned())],
        }],
    );

    let manager = fixture.open(&lock, &[]);

    let tags = WorkerFixture::read_releases(&manager, &[fixture.server.url("tag")]).unwrap();

    assert_eq!(tags, [true]);
    assert_eq!(fixture.probe_requests().len(), 2);
}

#[test]
fn should_reuse_the_response_of_an_identical_request() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);
    fixture.server.add_file("tag", b"");

    let manager = fixture.open(&lock, &[]);
    let read = |tag: &str| {
        manager
            .collect_stream_reusable::<reman_protocol_client::host_client::Reman, _, _>(
                0,
                reman_protocol_client::host_client::ReadReleases {
                    host: ProbeHost::NAME.into(),
                    repository: "probe".into(),
                    tags: vec![tag.to_owned()].into(),
                },
            )
            .unwrap()
    };

    read(&fixture.server.url("tag"));
    read(&fixture.server.url("tag"));
    read(&fixture.server.url("other"));

    assert_eq!(fixture.probe_requests().len(), 2);
}

#[test]
fn should_report_the_wait_before_a_request_goes_again() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);
    fixture.server.add_file("tag", b"");
    fixture.server.queue_responses(
        "tag",
        vec![reman_test_support::ServerResponse {
            status: 429,
            headers: vec![("Retry-After".to_owned(), "1".to_owned())],
        }],
    );

    let manager = fixture.open(&lock, &[]);
    let start = SystemTime::now();
    let mut progress = Vec::new();

    manager
        .call_stream::<host_client::Reman, _, _>(
            0,
            host_client::ReadReleases {
                host: ProbeHost::NAME.into(),
                repository: "probe".into(),
                tags: vec![fixture.server.url("tag")].into(),
            },
            &mut |item| progress.push(item),
        )
        .unwrap();

    let [
        host_client::ReadReleasesProgress::Waiting { until, reason },
        host_client::ReadReleasesProgress::Release { state },
    ] = progress.as_slice()
    else {
        panic!("{progress:?}");
    };
    let until = SystemTime::UNIX_EPOCH + Duration::from_millis(*until);

    assert!(reason.contains("429"), "{reason}");
    assert!(until >= start + Duration::from_secs(1) && until <= start + Duration::from_secs(3));
    assert!(state.has_tag);
}
