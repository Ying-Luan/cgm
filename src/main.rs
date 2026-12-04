//! Program entry point
//!
//! Parse command line arguments

#![warn(missing_docs)]
#![warn(clippy::missing_docs_in_private_items)]

#[cfg(not(target_os = "linux"))]
compile_error!("CGM only supports Linux.");

#[cfg(target_os = "linux")]
mod cli;
#[cfg(target_os = "linux")]
mod client;
#[cfg(target_os = "linux")]
mod config;
#[cfg(target_os = "linux")]
mod constants;
#[cfg(target_os = "linux")]
mod daemon;
#[cfg(target_os = "linux")]
mod db;
#[cfg(target_os = "linux")]
mod hardware;
#[cfg(target_os = "linux")]
mod macros;
#[cfg(target_os = "linux")]
mod monitor;
#[cfg(target_os = "linux")]
mod os;
#[cfg(target_os = "linux")]
mod runtime;
#[cfg(target_os = "linux")]
mod types;
#[cfg(target_os = "linux")]
mod utils;

#[cfg(target_os = "linux")]
use crate::cli::run;

/// Parse command line and execute subcommands
#[cfg(target_os = "linux")]
fn main() {
    run();
}

/// Reject unsupported platforms at compile time.
#[cfg(not(target_os = "linux"))]
fn main() {}
