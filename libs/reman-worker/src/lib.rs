mod editor;
mod service;

use std::process::ExitCode;
use std::sync::Arc;

use duplex_core::{Channel, ChannelOptions};
use duplex_driver_stream::StreamDriver;
use reman_es_core::Ecosystem;
use reman_pm_core::PackageManager;
use reman_worker_protocol::provider::{self, WorkerRouter as _};
use service::WorkerService;
use tokio::task::LocalSet;

#[derive(Default)]
pub struct Worker {
    ecosystems: Vec<Arc<dyn Ecosystem>>,
    package_managers: Vec<Arc<dyn PackageManager>>,
}

impl Worker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ecosystem(mut self, ecosystem: impl Ecosystem + 'static) -> Self {
        self.ecosystems.push(Arc::new(ecosystem));

        self
    }

    pub fn package_manager(mut self, manager: impl PackageManager + 'static) -> Self {
        self.package_managers.push(Arc::new(manager));

        self
    }

    /// Standard output is reserved for protocol messages. Panics exit with status 101.
    pub fn serve(self) -> ExitCode {
        let report = std::panic::take_hook();

        std::panic::set_hook(Box::new(move |panic| {
            report(panic);
            std::process::exit(101);
        }));

        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                eprintln!("error: starting the worker's runtime: {error}");

                return ExitCode::FAILURE;
            }
        };

        LocalSet::new().block_on(&runtime, async {
            let transport = StreamDriver::from_stdio();
            let channel =
                Channel::<provider::Worker, _>::new(&transport, ChannelOptions::default());

            WorkerService::new(self).attach(&channel);
            channel.close_event().await;
        });

        ExitCode::SUCCESS
    }
}
