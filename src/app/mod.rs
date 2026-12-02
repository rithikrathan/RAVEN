//! Application bootstrap and background workers.
//!
//! Later tasks will add daemon startup, the outbox dispatcher, and tmux
//! reconciliation.

use tracing_subscriber::EnvFilter;

/// Initialize structured tracing, writing exclusively to stderr.
///
/// `RUST_LOG` controls the filter; when it is absent or invalid, `info` is
/// used. Stdout remains reserved for protocol output such as MCP JSON-RPC.
pub fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}
