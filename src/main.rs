//! Program entry point
//!
//! Parse command line arguments

#![warn(missing_docs)]
#![warn(clippy::missing_docs_in_private_items)]

#[cfg(not(target_os = "linux"))]
compile_error!("CGM only supports Linux.");

mod cli;
mod client;
mod config;
mod constants;
mod daemon;
mod db;
mod hardware;
mod macros;
mod monitor;
mod os;
mod runtime;
mod types;
mod utils;

use crate::cli::run;

/// Parse command line and execute subcommands
#[cfg(target_os = "linux")]
fn main() {
    run();
}

/// Reject unsupported platforms at compile time.
#[cfg(not(target_os = "linux"))]
fn main() {}
