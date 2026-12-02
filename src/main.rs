//! RAVEN command-line entry point.

mod adapters;
mod app;
mod cli;
mod config;
mod domain;
mod services;
mod storage;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    app::init_tracing();
    cli::run().await
}
