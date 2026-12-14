use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct FileServer {
    pub base_url: String,
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    responses: Arc<Mutex<BTreeMap<String, VecDeque<ServerResponse>>>>,
    requests: Arc<Mutex<Vec<ServerRequest>>>,
    errors: Arc<Mutex<Vec<String>>>,
}

/// Status 0 closes the connection without a response.
#[derive(Clone, Debug)]
pub struct ServerResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct ServerRequest {
    pub method: String,
    pub path: String,
    /// Names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl FileServer {
    const BUFFER_WAIT: Duration = Duration::from_secs(10);
    const WRITE_SIZE: usize = 64 << 10;

    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = FileServer {
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            files: Arc::default(),
            responses: Arc::default(),
            requests: Arc::default(),
            errors: Arc::default(),
        };
        let files = Arc::clone(&server.files);
        let responses = Arc::clone(&server.responses);
        let requests = Arc::clone(&server.requests);
        let errors = Arc::clone(&server.errors);
        let report = move |error: String| {
            eprintln!("test server: {error}");
            errors.lock().unwrap().push(error);
        };

        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = match stream {
                    Ok(stream) => stream,
                    Err(error) => {
                        report(format!("accepting a connection: {error}"));

                        continue;
                    }
                };
                let peer = stream
                    .peer_addr()
                    .map_or_else(|error| error.to_string(), |address| address.to_string());
                let request = match Self::read_request(&mut stream) {
                    Ok(request) => request,
                    Err(error) => {
                        report(format!("{peer}: no request read, so no response: {error}"));

                        continue;
                    }
                };
                let path = request.path.clone();
                let next_response = responses
                    .lock()
                    .unwrap()
                    .get_mut(&request.path)
                    .and_then(VecDeque::pop_front);
                let (status, headers, body) = match next_response {
                    Some(response) => (response.status, response.headers, Vec::new()),
                    None if request.method == "GET" => {
                        match files.lock().unwrap().get(&request.path).cloned() {
                            Some(body) => (200, Vec::new(), body),
                            None => (404, Vec::new(), Vec::new()),
                        }
                    }
                    None => (201, Vec::new(), Vec::new()),
                };

                requests.lock().unwrap().push(request);

                if status == 0 {
                    continue;
                }

                let headers = headers
                    .iter()
                    .map(|(name, value)| format!("{name}: {value}\r\n"))
                    .collect::<String>();
                let head = format!(
                    "HTTP/1.1 {status} Status\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );

                if let Err(error) = Self::write_response(&mut stream, head.as_bytes(), &body) {
                    report(format!(
                        "{peer}: writing the response to {path} ({status}, {} bytes): {error}",
                        body.len()
                    ));
                }
            }
        });

        server
    }

    /// macOS fails a socket write with `ENOBUFS` while the kernel's network buffers are exhausted, as when several
    /// servers send large bodies at once; the write succeeds once the readers have drained some.
    fn write_response(stream: &mut TcpStream, head: &[u8], body: &[u8]) -> std::io::Result<()> {
        const ENOBUFS: i32 = 55;

        for chunk in std::iter::once(head).chain(body.chunks(Self::WRITE_SIZE)) {
            let mut offset = 0;
            let start = Instant::now();

            while offset < chunk.len() {
                match stream.write(&chunk[offset..]) {
                    Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
                    Ok(count) => offset += count,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(error)
                        if cfg!(target_os = "macos")
                            && error.raw_os_error() == Some(ENOBUFS)
                            && start.elapsed() < Self::BUFFER_WAIT =>
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => return Err(error),
                }
            }
        }

        Ok(())
    }

    fn read_request(stream: &mut TcpStream) -> Result<ServerRequest, String> {
        let mut reader = BufReader::new(stream.try_clone().map_err(|error| error.to_string())?);
        let mut line = String::new();

        reader
            .read_line(&mut line)
            .map_err(|error| format!("reading the request line: {error}"))?;

        let mut request_parts = line.split(' ');
        let (Some(method), Some(path)) = (request_parts.next(), request_parts.next()) else {
            return Err(format!(
                "the request line `{}` names no path",
                line.trim_end()
            ));
        };
        let (method, path) = (method.to_owned(), path.to_owned());
        let mut headers = Vec::new();

        loop {
            let mut header = String::new();

            if reader
                .read_line(&mut header)
                .map_err(|error| format!("reading the headers: {error}"))?
                <= 2
            {
                break;
            }

            if let Some((name, value)) = header.trim_end().split_once(':') {
                headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
            }
        }

        let content_length = headers
            .iter()
            .find(|(name, _)| name == "content-length")
            .and_then(|(_, value)| value.parse::<usize>().ok())
            .unwrap_or(0);
        let mut body = vec![0; content_length];

        reader
            .read_exact(&mut body)
            .map_err(|error| format!("reading the body of {content_length} bytes: {error}"))?;

        Ok(ServerRequest {
            method,
            path,
            headers,
            body,
        })
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base_url)
    }

    pub fn add_file(&self, path: &str, body: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(format!("/{path}"), body.to_vec());
    }

    pub fn queue_responses(&self, path: &str, responses: Vec<ServerResponse>) {
        self.responses
            .lock()
            .unwrap()
            .insert(format!("/{path}"), responses.into());
    }

    pub fn request_count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    pub fn request_log(&self) -> Vec<ServerRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl ServerRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(other, _)| other == name)
            .map(|(_, value)| value.as_str())
    }
}

impl Drop for FileServer {
    fn drop(&mut self) {
        let errors = self.errors.lock().unwrap();

        if !errors.is_empty() && !std::thread::panicking() {
            panic!("the test server failed: {}", errors.join("; "));
        }
    }
}

impl Default for FileServer {
    fn default() -> Self {
        Self::new()
    }
}
