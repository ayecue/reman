use reman_worker::Worker;

pub struct TypescriptWorker;

impl TypescriptWorker {
    pub fn create() -> Worker {
        Worker::new()
            .ecosystem(reman_es_typescript::Typescript)
            .package_manager(reman_pm_npm::Npm)
            .package_manager(reman_pm_pnpm::Pnpm)
            .registry(reman_pm_npm::NpmRegistry::NPMJS)
    }
}
