use std::fmt::Debug;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use duplex_core::{Channel, ChannelOptions, Message, OutboundMessage, ValueResponse};
use duplex_driver_stream::StreamDriver;
use reman_worker_protocol::client::{Describe, Reman, WorkerFailure};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use typecast_binary::Binary;

use super::WorkerUsage;
use super::description::Description;

type WorkerChannel = Channel<Reman, StreamDriver, Binary>;
type Job = Box<dyn FnOnce(WorkerChannel) -> Pin<Box<dyn Future<Output = ()>>> + Send>;

/// Stops the worker when dropped.
pub struct WorkerProcess {
    name: String,
    path: PathBuf,
    build: Option<String>,
    root: PathBuf,
    usage: Arc<WorkerUsage>,
    session: Mutex<Option<Result<Arc<WorkerSession>, String>>>,
    description: OnceLock<Description>,
}

struct WorkerSession {
    jobs: Mutex<Option<UnboundedSender<Job>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    status: Arc<SessionStatus>,
}

#[derive(Default)]
struct SessionStatus {
    exit: Mutex<Option<ExitStatus>>,
    error_output: Mutex<String>,
    refusal: Mutex<Option<String>>,
}

enum Response<T, F> {
    Value(T),
    Failure(F),
    End(String),
}

impl WorkerProcess {
    const ERROR_OUTPUT: usize = 4096;
    const EXIT_WAIT: Duration = Duration::from_secs(2);
    const STOP_WAIT: Duration = Duration::from_secs(5);

    pub fn new(
        name: &str,
        path: PathBuf,
        build: Option<String>,
        root: &Path,
        usage: Arc<WorkerUsage>,
    ) -> Self {
        WorkerProcess {
            name: name.to_owned(),
            path,
            build,
            root: root.to_owned(),
            usage,
            session: Mutex::new(None),
            description: OnceLock::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Starts the worker on the first call.
    pub fn description(&self) -> Result<&Description> {
        if let Some(description) = self.description.get() {
            return Ok(description);
        }

        let description = self
            .call(
                "Describe",
                Describe {
                    root: self.root.to_string_lossy().into_owned().into(),
                },
            )?
            .map_err(|failure| self.convert_failure(failure))?;
        let description = Description::new(description)
            .with_context(|| format!("the description of the worker `{}`", self.name))?;

        Ok(self.description.get_or_init(|| description))
    }

    pub fn convert_failure(&self, failure: WorkerFailure) -> anyhow::Error {
        match failure {
            WorkerFailure::Failure { message } => anyhow!(message),
            WorkerFailure::Unknown { name } => {
                anyhow!("the worker `{}` serves no `{name}`", self.name)
            }
        }
    }

    /// The outer error is from the worker process; the inner error is from the operation.
    pub fn call<M, T, F>(&self, operation: &str, message: M) -> Result<Result<T, F>>
    where
        M: OutboundMessage<Binary>
            + Message<Sender = Reman, Exchange = ValueResponse<T, F>>
            + Send
            + 'static,
        T: Send + 'static,
        F: Debug + Send + 'static,
    {
        if operation != "Describe" {
            self.description()?;
        }

        let session = self.start()?;

        self.usage.count_call(operation);

        let (sender, receiver) = std::sync::mpsc::channel();
        let job: Job = Box::new(move |channel| {
            Box::pin(async move {
                let response = match channel.send(&message) {
                    Ok(response) => match response.await {
                        Ok(value) => Response::Value(value),
                        Err(duplex_core::Error::Failure(failure)) => Response::Failure(failure),
                        Err(error) => Response::End(error.to_string()),
                    },
                    Err(error) => Response::End(error.to_string()),
                };
                let _ = sender.send(response);
            })
        });
        let is_sent = Self::lock(&session.jobs)
            .as_ref()
            .is_some_and(|jobs| jobs.send(job).is_ok());
        let response = if is_sent {
            receiver
                .recv()
                .unwrap_or_else(|_| Response::End("stopped".to_owned()))
        } else {
            Response::End("stopped".to_owned())
        };

        match response {
            Response::Value(value) => Ok(Ok(value)),
            Response::Failure(failure) => Ok(Err(failure)),
            Response::End(reason) => Err(self.describe_end(&session, operation, &reason)),
        }
    }

    fn start(&self) -> Result<Arc<WorkerSession>> {
        let mut session = Self::lock(&self.session);

        if session.is_none() {
            *session = Some(
                self.spawn()
                    .map(Arc::new)
                    .map_err(|error| format!("{error:#}")),
            );
        }

        match session.as_ref() {
            Some(Ok(session)) => Ok(Arc::clone(session)),
            Some(Err(error)) => Err(anyhow!("{error}")),
            None => unreachable!("the session is set above"),
        }
    }

    fn spawn(&self) -> Result<WorkerSession> {
        if let Some(build) = &self.build {
            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg(build)
                .current_dir(&self.root)
                .output()
                .with_context(|| format!("running `{build}`; `sh` must be on PATH"))?;

            if !output.status.success() {
                bail!(
                    "building the worker `{}`: `{build}` failed ({}):\n{}",
                    self.name,
                    output.status,
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        }

        if !self.path.is_file() {
            bail!(
                "the worker `{}` is missing: {} is no file",
                self.name,
                self.path.display()
            );
        }

        let (jobs, job_receiver) = mpsc::unbounded_channel();
        let (start_sender, start_receiver) = std::sync::mpsc::channel();
        let status = Arc::new(SessionStatus::default());
        let path = self.path.clone();
        let root = self.root.clone();
        let thread_status = Arc::clone(&status);
        let thread = std::thread::Builder::new()
            .name(format!("worker {}", self.name))
            .spawn(move || Self::run(&path, &root, job_receiver, &thread_status, &start_sender))?;

        start_receiver
            .recv()
            .context("the worker's thread stopped")?
            .with_context(|| {
                format!(
                    "starting the worker `{}` ({})",
                    self.name,
                    self.path.display()
                )
            })?;
        self.usage.count_spawn();

        Ok(WorkerSession {
            jobs: Mutex::new(Some(jobs)),
            thread: Mutex::new(Some(thread)),
            status,
        })
    }

    fn run(
        path: &Path,
        root: &Path,
        mut jobs: UnboundedReceiver<Job>,
        status: &Arc<SessionStatus>,
        start_sender: &std::sync::mpsc::Sender<std::io::Result<()>>,
    ) {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                let _ = start_sender.send(Err(error));

                return;
            }
        };

        tokio::task::LocalSet::new().block_on(&runtime, async {
            let child = tokio::process::Command::new(path)
                .current_dir(root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn();
            let mut child = match child {
                Ok(child) => child,
                Err(error) => {
                    let _ = start_sender.send(Err(error));

                    return;
                }
            };
            let (Some(stdin), Some(stdout), Some(mut stderr)) =
                (child.stdin.take(), child.stdout.take(), child.stderr.take())
            else {
                let _ =
                    start_sender.send(Err(std::io::Error::other("the worker's pipes are missing")));

                return;
            };
            let transport = StreamDriver::create_named_transport("stdio", stdout, stdin);
            let channel = WorkerChannel::new(&transport, ChannelOptions::default());
            let refusal_status = Arc::clone(status);
            let output_status = Arc::clone(status);

            channel.subscribe_failure(move |failure| {
                if let Some(refusal) = failure.version_refusal() {
                    *Self::lock(&refusal_status.refusal) = Some(refusal.to_string());
                }
            });
            tokio::task::spawn_local(async move {
                let mut buffer = [0; 1024];

                while let Ok(count @ 1..) = stderr.read(&mut buffer).await {
                    let mut output = Self::lock(&output_status.error_output);

                    output.push_str(&String::from_utf8_lossy(&buffer[..count]));

                    if output.len() > Self::ERROR_OUTPUT {
                        let cut = output.ceil_char_boundary(output.len() - Self::ERROR_OUTPUT);

                        output.drain(..cut);
                    }
                }
            });

            let _ = start_sender.send(Ok(()));

            let mut is_running = true;

            loop {
                tokio::select! {
                    job = jobs.recv() => match job {
                        Some(job) => {
                            tokio::task::spawn_local(job(channel.clone()));
                        }
                        None => break,
                    },
                    exit = child.wait(), if is_running => {
                        is_running = false;
                        *Self::lock(&status.exit) = exit.ok();
                    }
                }
            }

            drop(channel);
            drop(transport);

            if is_running
                && tokio::time::timeout(Self::STOP_WAIT, child.wait())
                    .await
                    .is_err()
            {
                let _ = child.kill().await;
            }
        });
    }

    fn describe_end(
        &self,
        session: &WorkerSession,
        operation: &str,
        reason: &str,
    ) -> anyhow::Error {
        let worker = format!("the worker `{}` ({})", self.name, self.path.display());

        if let Some(refusal) = Self::lock(&session.status.refusal).clone() {
            return anyhow!("{worker} is incompatible with this reman: {refusal}");
        }

        let deadline = Instant::now() + Self::EXIT_WAIT;

        while Self::lock(&session.status.exit).is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }

        let output = Self::lock(&session.status.error_output).trim().to_owned();
        let output = if output.is_empty() {
            String::new()
        } else {
            format!("; its error output:\n{output}")
        };

        match *Self::lock(&session.status.exit) {
            Some(exit) => anyhow!("{worker} stopped during `{operation}`: {exit}{output}"),
            None => anyhow!("{worker} gave no response to `{operation}`: {reason}{output}"),
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        let Some(Ok(session)) = Self::lock(&self.session).take() else {
            return;
        };

        Self::lock(&session.jobs).take();

        if let Some(thread) = Self::lock(&session.thread).take() {
            let _ = thread.join();
        }
    }
}
