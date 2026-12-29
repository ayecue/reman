use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use duplex_client_driver_worker::process::{
    ClientProcess, Command, PreparedProcess, ProcessThread, StderrMode,
};
use duplex_transport::TransportOptions;
use tokio::io::DuplexStream;

use super::WorkerDriver;
use super::channel_set::ChannelSet;

/// The worker serves until either stream closes.
pub type InProcessWorker = Arc<dyn Fn(DuplexStream, DuplexStream) + Send + Sync>;

#[derive(Clone)]
pub enum WorkerStart {
    /// Starts with exactly `environment`.
    Program {
        path: PathBuf,
        environment: Vec<(OsString, OsString)>,
    },
    /// Runs in this process for tests.
    InProcess(InProcessWorker),
}

/// Dropping the thread stops its worker.
pub(super) type WorkerThread = ProcessThread<WorkerDriver, ChannelSet>;

impl WorkerStart {
    const ERROR_OUTPUT_BYTES: usize = 4096;

    pub(super) fn describe_origin(&self) -> String {
        match self {
            WorkerStart::Program { path, .. } => path.display().to_string(),
            WorkerStart::InProcess(_) => "in this process".to_owned(),
        }
    }

    pub(super) fn start(
        &self,
        name: &str,
        root: &Path,
        setup: impl FnOnce() -> ChannelSet + Send + 'static,
    ) -> io::Result<WorkerThread> {
        let thread_name = format!("worker {name}");

        match self {
            WorkerStart::Program { path, environment } => environment
                .iter()
                .fold(
                    Command::new(path).set_current_dir(root).clear_env(),
                    |command, (name, value)| command.set_env(name, value),
                )
                .set_stderr(StderrMode::capture_tail(Self::ERROR_OUTPUT_BYTES))
                .kill_tree(true)
                .spawn_on_thread(&thread_name, ClientProcess, move |_| Ok(setup())),
            WorkerStart::InProcess(serve) => {
                let serve = Arc::clone(serve);

                ProcessThread::start(&thread_name, move || {
                    let process = PreparedProcess::spawn_thread(
                        ClientProcess,
                        "in-process worker",
                        move |reader, writer| serve(reader, writer),
                        TransportOptions::default(),
                    )?;

                    Ok((process, setup()))
                })
            }
        }
    }
}
