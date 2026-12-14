use reman_worker::Worker;

pub struct DotnetWorker;

impl DotnetWorker {
    pub fn create() -> Worker {
        Worker::new()
            .ecosystem(reman_es_dotnet::Dotnet)
            .package_manager(reman_pm_dotnet::DotnetCli)
            .registry(reman_pm_dotnet::NuGetRegistry::NUGET_ORG)
    }
}
