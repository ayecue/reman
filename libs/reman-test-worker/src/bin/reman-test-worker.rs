use std::fs::File;
use std::io::Write;
use std::pin::Pin;
use std::process::ExitCode;
use std::task::{Context, Poll};

use reman_test_worker::{HistoryFake, ProbeHost};
use reman_worker::Worker;
use tokio::io::{AsyncRead, ReadBuf};

struct InputRecorder {
    input: tokio::io::Stdin,
    log: File,
}

impl AsyncRead for InputRecorder {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let start = buffer.filled().len();
        let poll = Pin::new(&mut self.input).poll_read(context, buffer);

        if let Poll::Ready(Ok(())) = &poll {
            let read = buffer.filled()[start..].to_vec();

            self.log.write_all(&read)?;
        }

        poll
    }
}

/// `REMAN_TEST_TRAFFIC_FILE` records reman's input; `REMAN_TEST_EXIT_FILE` is written after disconnection.
fn main() -> ExitCode {
    let worker = Worker::new().ecosystem(HistoryFake).host(ProbeHost);
    let exit_code = match std::env::var_os("REMAN_TEST_TRAFFIC_FILE") {
        Some(path) => {
            let input = InputRecorder {
                input: tokio::io::stdin(),
                log: File::create(path).expect("creating the traffic file"),
            };

            worker.serve_stream(input, tokio::io::stdout())
        }
        None => worker.serve(),
    };

    if let Some(path) = std::env::var_os("REMAN_TEST_EXIT_FILE") {
        std::fs::write(path, "stopped\n").expect("writing the exit file");
    }

    exit_code
}
