//! Hold jobs subcommand
//!
//! Hold jobs to prevent scheduling

use crate::{client::hold_jobs, macros::green, utils::format_ids};

use super::utils::{exit_with_error, require_daemon, validate_job_ids};

/// Hold jobs.
///
/// # Arguments
///
/// * `ids` - Job IDs to hold.
pub(super) fn run(ids: Vec<usize>) {
    validate_job_ids(&ids).unwrap_or_else(|error| exit_with_error(&error));

    require_daemon();

    match hold_jobs(ids.clone()) {
        Ok(()) => println!("{}", green!("Held jobs: {}", format_ids(&ids))),
        Err(error) => exit_with_error(&error),
    }
}
