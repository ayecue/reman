use reman_worker::Worker;

pub struct GitWorker;

impl GitWorker {
    pub fn create() -> Worker {
        Worker::new().version_control(reman_vcs_git::Git)
    }
}
