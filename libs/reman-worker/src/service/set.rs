use std::sync::Arc;

#[cfg(feature = "ecosystem")]
use reman_es_core::Ecosystem;
#[cfg(feature = "host")]
use reman_host_core::Host;
#[cfg(feature = "package-manager")]
use reman_pm_core::PackageManager;
#[cfg(feature = "registry")]
use reman_pm_core::Registry;
use reman_protocol_provider::UnknownName;
#[cfg(feature = "vcs")]
use reman_vcs_core::VersionControl;

pub struct ServiceSet<T: ?Sized> {
    services: Vec<Arc<T>>,
}

pub trait NamedService {
    fn name(&self) -> &str;
}

impl<T: ?Sized + NamedService> ServiceSet<T> {
    pub fn new(services: Vec<Arc<T>>) -> Self {
        ServiceSet { services }
    }

    pub fn find(&self, name: &str) -> Result<&Arc<T>, UnknownName> {
        self.services
            .iter()
            .find(|service| service.name() == name)
            .ok_or_else(|| UnknownName {
                name: name.to_owned(),
            })
    }
}

#[cfg(feature = "ecosystem")]
impl NamedService for dyn Ecosystem {
    fn name(&self) -> &str {
        Ecosystem::name(self)
    }
}

#[cfg(feature = "package-manager")]
impl NamedService for dyn PackageManager {
    fn name(&self) -> &str {
        PackageManager::name(self)
    }
}

#[cfg(feature = "registry")]
impl NamedService for dyn Registry {
    fn name(&self) -> &str {
        Registry::name(self)
    }
}

#[cfg(feature = "vcs")]
impl NamedService for dyn VersionControl {
    fn name(&self) -> &str {
        VersionControl::name(self)
    }
}

#[cfg(feature = "host")]
impl NamedService for dyn Host {
    fn name(&self) -> &str {
        Host::name(self)
    }
}
