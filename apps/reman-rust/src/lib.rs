use reman_worker::Worker;

pub struct RustWorker;

impl RustWorker {
    pub fn create() -> Worker {
        Worker::new()
            .ecosystem(reman_es_rust::Rust)
            .package_manager(reman_pm_cargo::Cargo)
            .registry(reman_pm_cargo::CratesIndex::CRATES_IO)
    }
}
