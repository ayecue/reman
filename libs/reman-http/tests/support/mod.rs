use std::time::Duration;

use reman_http::{HttpClient, HttpRequest, HttpResponse, RetryPolicy};
use reman_test_support::{FileServer, ServerResponse};

pub struct RetryFixture {
    pub server: FileServer,
    pub policy: RetryPolicy,
}

impl RetryFixture {
    pub fn new() -> Self {
        RetryFixture {
            server: FileServer::new(),
            policy: RetryPolicy {
                backoff: Duration::from_millis(10),
                ..RetryPolicy::STANDARD
            },
        }
    }

    pub fn create_response(status: u16, headers: &[(&str, &str)]) -> ServerResponse {
        ServerResponse {
            status,
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    pub fn send(
        &self,
        method: &str,
        responses: Vec<ServerResponse>,
    ) -> (HttpResponse, Vec<String>) {
        let mut log = Vec::new();

        self.server.queue_responses("resource", responses);

        let response = HttpClient::new()
            .send_with_retries(
                &HttpRequest::new(method, &self.server.url("resource")),
                None,
                1 << 20,
                &self.policy,
                &mut |notice| log.push(notice.describe()),
            )
            .unwrap();

        (response, log)
    }
}
