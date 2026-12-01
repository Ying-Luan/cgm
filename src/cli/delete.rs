//! Delete job subcommand
//!
//! Request deletion of terminated jobs.

use std::io::{self, IsTerminal, Write};

use crate::{
    client::delete_job,
    macros::green,
    types::{DeleteTarget, JobStatus},
};

use super::utils::{exit_with_error, require_daemon};

/// Delete job
///
/// # Arguments
///
/// * `ids` - Job IDs (optional)
/// * `all` - Delete all terminated jobs
/// * `status` - Terminal statuses to delete
/// * `yes` - Skip deletion confirmation
pub(super) fn run(ids: Option<Vec<usize>>, all: bool, status: Option<Vec<JobStatus>>, yes: bool) {
    if !yes && (!io::stdin().is_terminal() || !io::stderr().is_terminal()) {
        exit_with_error(
            "Deletion requires confirmation in non-interactive mode.\nOr use --yes to proceed.",
        );
    }

    require_daemon();

    // Determine delete target based on arguments
    let target = match (ids, all, status) {
        (Some(ids), false, None) => DeleteTarget::Ids(ids),
        (None, true, None) => DeleteTarget::AllTerminated,
        (None, false, Some(statuses)) => DeleteTarget::ByStatuses(statuses),
        _ => unreachable!(),
    };

    let target = if yes {
        target
    } else {
        let ids = delete_job(target, true).unwrap_or_else(|error| {
            exit_with_error(&format!("Failed to preview deletion: {error}"))
        });
        if ids.is_empty() {
            println!("No jobs to delete.");
            return;
        }
        eprintln!("Jobs to delete: {}", format_ids(&ids));
        loop {
            eprint!("Confirm deletion? [y/N]: ");
            io::stderr().flush().unwrap_or_else(|error| {
                exit_with_error(&format!("Failed to write prompt: {error}"))
            });
            match confirm() {
                Ok(Some(true)) => break DeleteTarget::Ids(ids),
                Ok(Some(false)) => {
                    eprintln!("Deletion cancelled.");
                    return;
                }
                Ok(None) => eprintln!("Please enter y or n."),
                Err(error) => exit_with_error(&format!("Failed to read confirmation: {error}")),
            }
        }
    };

    match delete_job(target, false) {
        Ok(ids) if ids.is_empty() => println!("No jobs deleted."),
        Ok(ids) => println!("{}", green!("Deleted jobs: {}", format_ids(&ids))),
        Err(error) => exit_with_error(&format!("Failed to delete job(s): {error}")),
    }
}

/// Format job IDs for display.
///
/// # Arguments
///
/// * `ids` - Job IDs to display.
///
/// # Returns
///
/// The IDs separated by commas.
fn format_ids(ids: &[usize]) -> String {
    ids.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Read and validate one confirmation answer.
///
/// # Returns
///
/// `Some(true)` for confirmation, `Some(false)` for cancellation,
/// `None` for invalid input.
fn confirm() -> io::Result<Option<bool>> {
    let mut input = String::new();
    if io::stdin().read_line(&mut input)? == 0 {
        return Ok(Some(false));
    }
    Ok(match input.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => Some(true),
        "" | "n" | "no" => Some(false),
        _ => None,
    })
}
