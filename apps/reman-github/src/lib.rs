use reman_worker::Worker;

pub struct GitHubWorker;

impl GitHubWorker {
    pub fn create() -> Worker {
        Worker::new().host(reman_host_github::GitHub)
    }
}
