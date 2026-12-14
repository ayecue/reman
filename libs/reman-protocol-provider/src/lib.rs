#[cfg(feature = "ecosystem")]
#[rustfmt::skip]
#[path = "generated/reman_ecosystem_provider.rs"]
pub mod ecosystem_provider;

#[cfg(feature = "package-manager")]
#[rustfmt::skip]
#[path = "generated/reman_package_manager_provider.rs"]
pub mod package_manager_provider;

#[cfg(feature = "registry")]
#[rustfmt::skip]
#[path = "generated/reman_registry_provider.rs"]
pub mod registry_provider;

#[cfg(feature = "vcs")]
#[rustfmt::skip]
#[path = "generated/reman_vcs_provider.rs"]
pub mod vcs_provider;

#[cfg(feature = "host")]
#[rustfmt::skip]
#[path = "generated/reman_host_provider.rs"]
pub mod host_provider;

#[rustfmt::skip]
#[path = "generated/reman_worker_provider.rs"]
pub mod worker_provider;

mod failure;

pub use failure::UnknownName;
