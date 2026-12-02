//! Cancel job subcommand
//!
//! Send cancel request to daemon.

use crate::{cli::utils::require_daemon, client::cancel_job, macros::green, utils::format_ids};

use super::utils::{exit_with_error, validate_job_ids};

/// Cancel job
///
/// # Arguments
///
/// * `ids` - Job IDs
/// * `force` - Force cancel running job
pub(super) fn run(ids: Vec<usize>, force: bool) {
    validate_job_ids(&ids).unwrap_or_else(|error| exit_with_error(&error));

    require_daemon();

    match cancel_job(ids.clone(), force) {
        Ok(()) => println!("{}", green!("Cancelled jobs: {}", format_ids(&ids))),
        Err(error) => exit_with_error(&format!("Failed to cancel jobs: {error}")),
    }
}
