use std::fmt;
use std::process::ExitStatus;

use duplex_client_driver_worker::process::Exit;

/// How a process ended, in the same words on every system; the standard library writes `exit status: 1` on Unix and
/// `exit code: 1` on Windows.
pub struct ExitDescription {
    status: Option<ExitStatus>,
    is_kill: bool,
}

impl ExitDescription {
    pub fn from_status(status: ExitStatus) -> Self {
        ExitDescription {
            status: Some(status),
            is_kill: false,
        }
    }

    pub fn from_exit(exit: &Exit) -> Self {
        ExitDescription {
            status: exit.status,
            is_kill: exit.is_kill,
        }
    }

    fn write_status(status: ExitStatus, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(code) = status.code() {
            return write!(formatter, "exit code {code}");
        }

        #[cfg(unix)]
        if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
            return write!(formatter, "signal {signal}");
        }

        write!(formatter, "{status}")
    }
}

impl fmt::Display for ExitDescription {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.status {
            Some(status) if self.is_kill => {
                formatter.write_str("reman stopped it (")?;
                Self::write_status(status, formatter)?;

                formatter.write_str(")")
            }
            Some(status) => Self::write_status(status, formatter),
            None => formatter.write_str("its thread ended"),
        }
    }
}
