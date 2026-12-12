use duplex_core::{Channel, ChannelOptions};
use duplex_driver_stream::StreamDriver;
use tokio::task::LocalSet;

#[rustfmt::skip]
#[path = "../later/reman_worker_2_provider.rs"]
mod provider;

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("Tokio's runtime builds");

    LocalSet::new().block_on(&runtime, async {
        let transport = StreamDriver::from_stdio();
        let channel = Channel::<provider::Worker, _>::new(&transport, ChannelOptions::default());

        channel.close_event().await;
    });
}
