use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use duplex_driver_process::{Command, Exit, Process, ProcessThread, StderrMode};
use duplex_tokio::{LocalCaller, LocalThread};
use tokio::io::DuplexStream;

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

pub(super) enum WorkerThread {
    Program(ProcessThread<ChannelSet>),
    InProcess(LocalThread<(Process, ChannelSet)>),
}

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
        setup: impl FnOnce(&Process) -> ChannelSet + Send + 'static,
    ) -> io::Result<WorkerThread> {
        let thread_name = format!("worker {name}");

        match self {
            WorkerStart::Program { path, environment } => environment
                .iter()
                .fold(
                    Command::new(path).current_dir(root).env_clear(),
                    |command, (name, value)| command.env(name, value),
                )
                .stderr(StderrMode::tail(Self::ERROR_OUTPUT_BYTES))
                .kill_tree(true)
                .spawn_on_thread(&thread_name, setup)
                .map(WorkerThread::Program),
            WorkerStart::InProcess(serve) => {
                let serve = Arc::clone(serve);

                LocalThread::start(&thread_name, move || {
                    let process =
                        Process::in_process("in-process worker", move |reader, writer| {
                            serve(reader, writer);
                        })?;
                    let channels = setup(&process);

                    Ok((process, channels))
                })
                .map(WorkerThread::InProcess)
            }
        }
    }
}

impl WorkerThread {
    pub(super) fn caller(&self) -> LocalCaller<(Process, ChannelSet)> {
        match self {
            WorkerThread::Program(thread) => thread.caller(),
            WorkerThread::InProcess(thread) => thread.caller(),
        }
    }
}

impl WorkerThread {
    /// Closes channels and input, then kills after `Process::STOP_GRACE`.
    pub(super) fn stop(&self) -> anyhow::Result<Exit> {
        Ok(self
            .caller()
            .call_sync(|state| async move { state.0.stop(Process::STOP_GRACE).await })??)
    }
}

impl Drop for WorkerThread {
    /// Program threads stop themselves; in-process workers stop when their stream closes.
    fn drop(&mut self) {
        if let WorkerThread::InProcess(_) = self {
            let _ = self.stop();
        }
    }
}
