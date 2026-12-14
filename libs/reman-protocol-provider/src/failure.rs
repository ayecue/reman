use duplex_driver_process::HandlerError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownName {
    pub name: String,
}

macro_rules! convert_failure {
    (errors $protocol:ident $(if $feature:literal)?) => {
        $(#[cfg(feature = $feature)])?
        impl TryFrom<HandlerError> for super::$protocol::Failure {
            type Error = HandlerError;

            fn try_from(error: HandlerError) -> Result<Self, HandlerError> {
                Ok(Self::Error {
                    message: error.to_string(),
                })
            }
        }

        $(#[cfg(feature = $feature)])?
        impl From<anyhow::Error> for super::$protocol::Failure {
            fn from(error: anyhow::Error) -> Self {
                Self::Error {
                    message: format!("{error:#}"),
                }
            }
        }
    };
    (kind $protocol:ident if $feature:literal) => {
        convert_failure!(errors $protocol if $feature);

        #[cfg(feature = $feature)]
        impl From<duplex_tokio::Cancellation> for super::$protocol::Failure {
            fn from(cancellation: duplex_tokio::Cancellation) -> Self {
                Self::Error {
                    message: cancellation.to_string(),
                }
            }
        }

        #[cfg(feature = $feature)]
        impl From<UnknownName> for super::$protocol::Failure {
            fn from(unknown: UnknownName) -> Self {
                Self::Unknown { name: unknown.name }
            }
        }
    };
}

convert_failure!(errors worker_provider);
convert_failure!(kind ecosystem_provider if "ecosystem");
convert_failure!(kind package_manager_provider if "package-manager");
convert_failure!(kind registry_provider if "registry");
convert_failure!(kind vcs_provider if "vcs");
convert_failure!(kind host_provider if "host");
