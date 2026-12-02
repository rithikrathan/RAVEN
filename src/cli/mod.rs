//! Command-line interface definitions and dispatch.
//!
//! S1-01 will add `clap` subcommands for `init`, `daemon`, `register`, `mcp`,
//! `hook`, and `web`; this module currently only exposes the workspace
//! initializer used by `raven init`.

pub mod init;
