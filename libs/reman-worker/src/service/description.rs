use duplex_channel::{NextMessage, Responder};
use reman_protocol_provider::worker_provider::{Describe, DescribeResponse, Failure, WorkerRouter};

pub struct DescriptionService {
    pub response: DescribeResponse,
}

impl WorkerRouter for DescriptionService {
    fn handle_describe(
        &self,
        _message: Describe,
        responder: Responder<DescribeResponse, Failure>,
        _next: NextMessage<Describe>,
    ) {
        responder.respond(self.response.clone());
    }
}
