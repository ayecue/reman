use std::fmt::Debug;

use duplex_client_driver_worker::process::{Exit, Process, ProcessError};
use duplex_core::ErrorCode;
use duplex_tokio::CallError;
use duplex_transport::Error;

use super::WorkerDriver;

pub(super) enum Response<T, F> {
    Value(T),
    Failure(F),
    /// The message's timeout elapsed: no response, or no stream item, in time.
    Timeout,
    End(CallEnd),
}

/// A call that ended without the worker's response.
pub(super) struct CallEnd {
    pub exit: Option<Exit>,
    pub reason: String,
    pub stderr_tail: String,
}

pub enum WorkerFailure {
    Error(String),
    Unknown(String),
}

impl CallEnd {
    /// The connection thread ended before the call did.
    pub fn from_call(error: CallError) -> Self {
        CallEnd {
            exit: None,
            reason: error.to_string(),
            stderr_tail: String::new(),
        }
    }

    pub fn new(process: &Process<WorkerDriver>, reason: String) -> Self {
        CallEnd {
            exit: None,
            reason,
            stderr_tail: process.stderr_tail(),
        }
    }

    pub async fn convert<T, F: Debug>(
        process: &Process<WorkerDriver>,
        error: Error<F>,
    ) -> Response<T, F> {
        match error {
            Error::Failure(failure) => Response::Failure(failure),
            Error::Rejection(ErrorCode::Timeout) => Response::Timeout,
            error => Response::End(Self::explain(process, error).await),
        }
    }

    /// Waits briefly for worker exit after disconnection.
    pub async fn explain<F: Debug>(process: &Process<WorkerDriver>, error: Error<F>) -> Self {
        match process.explain(error).await {
            ProcessError::Exit {
                error,
                exit,
                stderr_tail,
            } => CallEnd {
                exit: Some(exit),
                reason: error.to_string(),
                stderr_tail,
            },
            ProcessError::Unhealthy(_) => {
                Self::new(process, "it stopped responding to health checks".to_owned())
            }
            ProcessError::Call(error) => Self::new(process, error.to_string()),
            ProcessError::Wait { error, wait } => {
                Self::new(process, format!("{error}; its exit can't be read: {wait}"))
            }
        }
    }
}
