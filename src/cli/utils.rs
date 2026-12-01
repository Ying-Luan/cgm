//! Shared helpers for CLI subcommands.

use std::{collections::HashSet, process::exit};

use crate::{
    macros::{red, yellow},
    runtime::socket,
    types::JobStatus,
};

/// Maximum job name length in Unicode characters.
pub(super) const MAX_JOB_NAME_LENGTH: usize = 32;

/// Format job IDs for display.
///
/// # Arguments
///
/// * `ids` - Job IDs to display.
///
/// # Returns
///
/// The IDs separated by commas.
pub(super) fn format_ids(ids: &[usize]) -> String {
    ids.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Reject repeated job IDs before sending a request.
///
/// # Arguments
///
/// * `ids` - The job IDs to validate
///
/// # Returns
///
/// Whether the job IDs are valid or a validation error.
pub(super) fn validate_job_ids(ids: &[usize]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for &id in ids {
        if !seen.insert(id) {
            return Err(format!("Duplicate ID: {id}"));
        }
    }

    Ok(())
}

/// Parse terminal statuses.
///
/// # Arguments
///
/// * `value` - Comma-separated terminal statuses.
///
/// # Returns
///
/// The parsed statuses or a validation error.
pub(super) fn parse_delete_statuses(value: &str) -> Result<Vec<JobStatus>, String> {
    let mut statuses = Vec::new();
    for value in value.split(',') {
        let status = match value.trim() {
            "completed" => JobStatus::Completed,
            "failed" => JobStatus::Failed,
            "cancelled" => JobStatus::Cancelled,
            _ => return Err(format!("Invalid delete status: {value}")),
        };
        if statuses.contains(&status) {
            return Err(format!("Duplicate delete status: {}", value.trim()));
        }
        statuses.push(status);
    }
    Ok(statuses)
}

/// Normalize and validate a job name supplied on the command line.
///
/// # Arguments
///
/// * `value` - The job name to parse
///
/// # Returns
///
/// The normalized job name, or an error message.
pub(super) fn parse_job_name(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("Job name cannot be empty".into());
    }
    if value.chars().any(char::is_control) {
        return Err("Job name cannot contain control characters".into());
    }
    if value.chars().count() > MAX_JOB_NAME_LENGTH {
        return Err(format!(
            "Job name cannot exceed {MAX_JOB_NAME_LENGTH} characters"
        ));
    }
    Ok(value.to_string())
}

/// Normalize a nonempty name search string.
///
/// # Arguments
///
/// * `value` - The name filter to parse
///
/// # Returns
///
/// The normalized name filter, or an error message.
pub(super) fn parse_name_filter(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("Name filter cannot be empty".into());
    }
    Ok(value.to_string())
}

/// Print an error and terminate the process.
///
/// # Arguments
///
/// * `error` - Error message to print
pub(super) fn exit_with_error(error: &str) -> ! {
    eprintln!("{}", red!("{}", error));
    exit(1);
}

/// Terminate with a warning when the daemon is not running.
pub(super) fn require_daemon() {
    if !socket::occupied() {
        eprintln!("{}", yellow!("Daemon is not running."));
        exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::validate_job_ids;

    #[test]
    fn rejects_duplicate_job_ids() {
        assert!(validate_job_ids(&[3, 1, 2]).is_ok());
        assert!(validate_job_ids(&[3, 1, 3]).is_err());
    }
}
