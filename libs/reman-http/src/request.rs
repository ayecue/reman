use std::path::PathBuf;

use anyhow::{Context, Result, bail};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: HttpBody,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HttpBody {
    Empty,
    Bytes(Vec<u8>),
    File(PathBuf),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Worker requests receive registry or host credentials through reman.
pub trait AuthorizedClient: Send + Sync {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse>;
}

/// The scheme, host and non-default port of a URL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Origin(String);

impl HttpRequest {
    pub fn new(method: &str, url: &str) -> Self {
        HttpRequest {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            body: HttpBody::Empty,
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));

        self
    }

    pub fn body(mut self, body: HttpBody) -> Self {
        self.body = body;

        self
    }
}

impl HttpResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The first header of the name, in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(other, _)| other.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

impl Origin {
    /// HTTPS, or HTTP on the local host; the default port is left out.
    pub fn parse(url: &str) -> Result<Self> {
        let (scheme, remainder) = url
            .split_once("://")
            .with_context(|| format!("`{url}` is no URL"))?;
        let authority = remainder
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();

        if authority.is_empty() || authority.contains('@') {
            bail!("`{url}` names no host");
        }

        let (host, port) = match authority.strip_prefix('[') {
            Some(address) => {
                let (address, remainder) = address
                    .split_once(']')
                    .with_context(|| format!("`{url}` has an unclosed IPv6 address"))?;

                (format!("[{address}]"), remainder.strip_prefix(':'))
            }
            None => match authority.split_once(':') {
                Some((host, port)) => (host.to_owned(), Some(port)),
                None => (authority.clone(), None),
            },
        };

        if port
            .is_some_and(|port| port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()))
        {
            bail!("`{url}` has an invalid port");
        }

        let scheme = scheme.to_ascii_lowercase();
        let is_local = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]");

        match scheme.as_str() {
            "https" => {}
            "http" if is_local => {}
            _ => bail!("`{url}` is not HTTPS; HTTP is for the local host only"),
        }

        let port = port
            .filter(|port| !matches!((scheme.as_str(), *port), ("https", "443") | ("http", "80")));

        Ok(Origin(match port {
            Some(port) => format!("{scheme}://{host}:{port}"),
            None => format!("{scheme}://{host}"),
        }))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
