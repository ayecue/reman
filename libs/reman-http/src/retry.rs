use std::time::{Duration, SystemTime};

use super::request::{HttpRequest, HttpResponse};

/// When reman sends a request again. `GET` and `HEAD` are sent again after 429, 5xx and GitHub's secondary rate limit
/// (403 with `Retry-After` or `X-RateLimit-Remaining: 0`); other methods only after 429 or 503 with `Retry-After`, which
/// say the server didn't process them; `GET` and `HEAD` also after a reset connection or a timeout. The wait is `Retry-After` or `X-RateLimit-Reset`, else an exponential backoff.
#[derive(Clone, Copy, Debug)]
pub struct RetryPolicy {
    pub attempts: u32,
    pub total_wait: Duration,
    pub backoff: Duration,
}

pub type RetryListener = std::sync::Arc<dyn Fn(&RetryNotice) + Send + Sync>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RetryNotice {
    Wait {
        until: SystemTime,
        reason: String,
    },
    /// Stops retrying and returns the last response.
    Stop {
        reason: String,
    },
}

#[derive(Debug, Eq, PartialEq)]
pub enum RetryDecision {
    Accept,
    Wait(Duration),
    GiveUp(String),
}

impl RetryPolicy {
    pub const STANDARD: RetryPolicy = RetryPolicy {
        attempts: 5,
        total_wait: Duration::from_secs(180),
        backoff: Duration::from_secs(2),
    };

    /// `attempt` counts from 1; `wait_total` is the time spent waiting before this response.
    pub fn decide(
        &self,
        request: &HttpRequest,
        response: &HttpResponse,
        attempt: u32,
        wait_total: Duration,
        now: SystemTime,
    ) -> RetryDecision {
        let server_wait = Self::read_server_wait(response, now);
        let is_idempotent = matches!(request.method.to_ascii_uppercase().as_str(), "GET" | "HEAD");
        let is_retryable = match response.status {
            429 | 500..=599 if is_idempotent => true,
            403 if is_idempotent => {
                server_wait.is_some() || response.header("x-ratelimit-remaining") == Some("0")
            }
            429 | 503 => response.header("retry-after").is_some(),
            _ => false,
        };

        if !is_retryable {
            return RetryDecision::Accept;
        }

        if attempt >= self.attempts {
            return RetryDecision::GiveUp(format!(
                "{} {} returned HTTP {} after {} attempts",
                request.method, request.url, response.status, self.attempts
            ));
        }

        let wait = server_wait.unwrap_or_else(|| self.backoff * 2u32.pow(attempt - 1));
        let remainder = self.total_wait.saturating_sub(wait_total);

        if wait > remainder {
            return RetryDecision::GiveUp(format!(
                "{} {} returned HTTP {} with a wait of {} s, more than the {} s left to wait",
                request.method,
                request.url,
                response.status,
                wait.as_secs(),
                remainder.as_secs()
            ));
        }

        RetryDecision::Wait(wait)
    }

    /// `attempt` counts from 1.
    pub fn decide_failure(
        &self,
        request: &HttpRequest,
        transient: bool,
        attempt: u32,
        wait_total: Duration,
    ) -> Option<Duration> {
        let is_idempotent = matches!(request.method.to_ascii_uppercase().as_str(), "GET" | "HEAD");
        let wait = self.backoff * 2u32.pow(attempt - 1);

        (transient
            && is_idempotent
            && attempt < self.attempts
            && wait <= self.total_wait.saturating_sub(wait_total))
        .then_some(wait)
    }

    /// `Retry-After` in seconds or as an HTTP date, else `X-RateLimit-Reset` in seconds since the Unix epoch.
    fn read_server_wait(response: &HttpResponse, now: SystemTime) -> Option<Duration> {
        let until = |time: SystemTime| time.duration_since(now).unwrap_or_default();

        if let Some(value) = response.header("retry-after") {
            if let Ok(seconds) = value.trim().parse::<u64>() {
                return Some(Duration::from_secs(seconds));
            }

            if let Ok(time) = jiff::fmt::rfc2822::parse(value.trim()) {
                return Some(until(time.timestamp().into()));
            }
        }

        if response.header("x-ratelimit-remaining") == Some("0")
            && let Some(reset) = response.header("x-ratelimit-reset")
            && let Ok(seconds) = reset.trim().parse::<u64>()
        {
            return Some(until(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)));
        }

        None
    }
}

impl RetryNotice {
    pub const INTERVAL: Duration = Duration::from_secs(30);

    pub fn describe(&self) -> String {
        match self {
            RetryNotice::Wait { until, reason } => format!(
                "{reason}: sending it again in {} s",
                until
                    .duration_since(SystemTime::now())
                    .unwrap_or_default()
                    .as_secs_f64()
                    .ceil()
            ),
            RetryNotice::Stop { reason } => format!("{reason}: giving up"),
        }
    }
}
