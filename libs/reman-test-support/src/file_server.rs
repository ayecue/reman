use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

pub struct FileServer {
    pub base_url: String,
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    responses: Arc<Mutex<BTreeMap<String, VecDeque<ServerResponse>>>>,
    /// Per path, how many more GETs end after half the body.
    cutoffs: Arc<Mutex<BTreeMap<String, usize>>>,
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
    const WRITE_SIZE: usize = 64 << 10;

    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = FileServer {
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            files: Arc::default(),
            responses: Arc::default(),
            cutoffs: Arc::default(),
            requests: Arc::default(),
            errors: Arc::default(),
        };
        let files = Arc::clone(&server.files);
        let responses = Arc::clone(&server.responses);
        let cutoffs = Arc::clone(&server.cutoffs);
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
                let is_cutoff = status == 200
                    && cutoffs
                        .lock()
                        .unwrap()
                        .get_mut(&request.path)
                        .is_some_and(|count| {
                            let is_cutoff = *count > 0;

                            *count = count.saturating_sub(1);

                            is_cutoff
                        });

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

                let response_body = if is_cutoff {
                    &body[..body.len() / 2]
                } else {
                    &body
                };

                match Self::write_response(&mut stream, head.as_bytes(), response_body) {
                    Ok(()) => {}
                    // A failed write can be partial, so a retry could send bytes twice.
                    Err(error) if Self::is_buffer_shortage(&error) => {}
                    Err(error) => report(format!(
                        "{peer}: writing the response to {path} ({status}, {} bytes): {error}",
                        body.len()
                    )),
                }
            }
        });

        server
    }

    fn write_response(stream: &mut TcpStream, head: &[u8], body: &[u8]) -> std::io::Result<()> {
        for chunk in std::iter::once(head).chain(body.chunks(Self::WRITE_SIZE)) {
            stream.write_all(chunk)?;
        }

        Ok(())
    }

    /// macOS uses `ENOBUFS` when socket buffers are exhausted, possibly after a partial write.
    fn is_buffer_shortage(error: &std::io::Error) -> bool {
        const ENOBUFS: i32 = 55;

        cfg!(target_os = "macos") && error.raw_os_error() == Some(ENOBUFS)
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

        let is_chunked = headers.iter().any(|(name, value)| {
            name == "transfer-encoding" && value.eq_ignore_ascii_case("chunked")
        });
        let body = if is_chunked {
            Self::read_chunks(&mut reader)?
        } else {
            let content_length = headers
                .iter()
                .find(|(name, _)| name == "content-length")
                .and_then(|(_, value)| value.parse::<usize>().ok())
                .unwrap_or(0);
            let mut body = vec![0; content_length];

            reader
                .read_exact(&mut body)
                .map_err(|error| format!("reading the body of {content_length} bytes: {error}"))?;

            body
        };

        Ok(ServerRequest {
            method,
            path,
            headers,
            body,
        })
    }

    /// Closing the connection before the last chunk is read can abort it on Windows before the client has the response.
    fn read_chunks(reader: &mut impl BufRead) -> Result<Vec<u8>, String> {
        let mut body = Vec::new();

        loop {
            let mut line = String::new();

            reader
                .read_line(&mut line)
                .map_err(|error| format!("reading the size of a chunk: {error}"))?;

            let size = usize::from_str_radix(line.trim_end(), 16)
                .map_err(|error| format!("the chunk size `{}`: {error}", line.trim_end()))?;
            let mut chunk = vec![0; size];

            reader
                .read_exact(&mut chunk)
                .and_then(|()| reader.read_line(&mut String::new()))
                .map_err(|error| format!("reading a chunk of {size} bytes: {error}"))?;

            if size == 0 {
                return Ok(body);
            }

            body.extend(chunk);
        }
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

    /// The next `count` GETs of `path` send half of its body and close the connection.
    pub fn queue_cutoffs(&self, path: &str, count: usize) {
        self.cutoffs
            .lock()
            .unwrap()
            .insert(format!("/{path}"), count);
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
