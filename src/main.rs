//! RAVEN command-line entry point.
//!
//! Subcommand parsing and dispatch arrive in S1-01; this binary currently only
//! initializes tracing.

mod adapters;
mod app;
mod cli;
mod config;
mod domain;
mod services;
mod storage;

fn main() -> anyhow::Result<()> {
    app::init_tracing();
    Ok(())
}
