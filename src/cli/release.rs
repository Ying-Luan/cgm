//! Release jobs subcommand
//!
//! Release held jobs

use crate::{client::release_jobs, macros::green, utils::format_ids};

use super::utils::{exit_with_error, require_daemon, validate_job_ids};

/// Release held jobs.
///
/// # Arguments
///
/// * `ids` - Job IDs to release.
pub(super) fn run(ids: Vec<usize>) {
    validate_job_ids(&ids).unwrap_or_else(|error| exit_with_error(&error));

    require_daemon();

    match release_jobs(ids.clone()) {
        Ok(()) => println!("{}", green!("Released jobs: {}", format_ids(&ids))),
        Err(error) => exit_with_error(&error),
    }
}
