//! Stop daemon subcommand
//!
//! Request an authorized daemon shutdown.

use crate::{client, macros::green};

use super::utils::{exit_with_error, require_daemon};

/// Stop daemon
///
/// # Arguments
///
/// * `force` - Terminate running tasks and wait for cleanup before stopping.
pub(super) fn run(force: bool) {
    require_daemon();

    match client::stop(force) {
        Ok(()) => println!("{}", green!("Daemon stopped.")),
        Err(error) => exit_with_error(&format!("Failed to stop daemon: {}", error)),
    }
}
