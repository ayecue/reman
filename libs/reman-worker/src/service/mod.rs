pub mod description;
#[cfg(any(feature = "ecosystem", feature = "package-manager"))]
mod discovery;
#[cfg(feature = "ecosystem")]
pub mod ecosystem;
#[cfg(feature = "host")]
pub mod host;
#[cfg(any(feature = "ecosystem", feature = "package-manager"))]
mod overlay_editor;
#[cfg(feature = "package-manager")]
pub mod package_manager;
#[cfg(feature = "registry")]
pub mod registry;
#[cfg(any(feature = "ecosystem", feature = "package-manager", feature = "vcs"))]
mod session;
#[cfg(any(
    feature = "ecosystem",
    feature = "package-manager",
    feature = "registry",
    feature = "vcs",
    feature = "host"
))]
mod set;
#[cfg(feature = "vcs")]
pub mod vcs;

#[cfg(any(
    feature = "ecosystem",
    feature = "package-manager",
    feature = "registry",
    feature = "vcs",
    feature = "host"
))]
const STREAM_ITEM_CAPACITY: usize = 16;
