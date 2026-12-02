//! Status monitor module
//!
//! Display supplied daemon/GPU status, job lists, and details.

use comfy_table::{Cell, Table, presets::NOTHING};
use time::{OffsetDateTime, UtcOffset, macros::format_description};

use crate::{
    macros::{green, yellow},
    types::{DaemonInfo, GpuInfo, GpuStatus, JobInfo, JobPrintInfo},
    utils::format_ids,
};

/// Format Unix timestamp to YYYY-MM-DD HH:MM:SS string
///
/// # Arguments
///
/// * `ts` - Unix timestamp in seconds
///
/// # Returns
///
/// Formatted time string, or "-" if timestamp is invalid
fn format_timestamp(ts: i64) -> String {
    let offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
    OffsetDateTime::from_unix_timestamp(ts)
        .ok()
        .map(|dt| dt.to_offset(offset))
        .and_then(|dt| {
            let fmt = format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
            dt.format(&fmt).ok()
        })
        .unwrap_or_else(|| "-".to_string())
}

/// Calculate duration string from start and end timestamps
///
/// # Arguments
///
/// * `start` - Start time as Unix timestamp in seconds
/// * `end` - End time as Unix timestamp in seconds, or None if still running
///
/// # Returns
///
/// Duration string like "1h 23m", "45m 10s", "30s", "running", or "-" if start time is invalid
fn calculate_duration(start: Option<i64>, end: Option<i64>) -> String {
    match (start, end) {
        (Some(s), Some(e)) => {
            let duration = if e > s { e - s } else { 0 };
            let secs = duration as u64;
            if secs < 60 {
                format!("{}s", secs)
            } else if secs < 3600 {
                format!("{}m {}s", secs / 60, secs % 60)
            } else {
                format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
            }
        }
        (Some(_), None) => "running".to_string(),
        _ => "-".to_string(),
    }
}

/// Truncate a command for compact table output.
///
/// # Arguments
///
/// * `command` - The command string to truncate.
/// * `max_length` - Maximum number of characters, including the ellipsis.
///
/// # Returns
///
/// The original command if it fits within the preview limit; otherwise, a
/// shortened command ending with `...`.
fn truncate_command(mut command: String, max_length: usize) -> String {
    if command.chars().count() <= max_length {
        return command;
    }

    let prefix_length = max_length - 3;
    let prefix_end = command
        .char_indices()
        .nth(prefix_length)
        // Safe: the length check guarantees this boundary exists.
        .expect("long command must contain the preview prefix")
        .0;
    command.truncate(prefix_end);
    // No reallocation: truncation preserves enough capacity for the suffix.
    command.push_str("...");
    command
}

/// Display status dashboard
///
/// # Arguments
///
/// * `daemon` - Daemon metadata and settings.
/// * `gpus_status` - GPU states reported by the daemon.
/// * `gpu_infos` - Locally queried GPU information.
pub(crate) fn show_status(daemon: &DaemonInfo, gpus_status: &[GpuStatus], gpu_infos: &[GpuInfo]) {
    // Display daemon status
    println!("--- CGM Status ---");

    println!("Daemon: {}", green!("{}", daemon.state));
    println!("Mode: {}", daemon.mode);
    println!(
        "Owner: {} (UID {})",
        daemon.owner_name.escape_debug(),
        daemon.owner_uid
    );
    println!("PID: {}", daemon.pid);
    println!("CGM Version: {}", daemon.version.escape_debug());
    println!("Protocol Version: {}", daemon.protocol_version);
    println!("Database Schema Version: {}", daemon.schema_version);
    println!(
        "Managed GPUs: {}",
        if daemon.gpu_indices.is_empty() {
            "-".to_string()
        } else {
            format_ids(&daemon.gpu_indices)
        }
    );
    println!("Interval: {}s", daemon.interval);
    println!("Max CPU Jobs: {}", daemon.max_cpu_jobs);
    println!("Scheduler: {}", daemon.scheduler);
    println!("GPU Memory Threshold: {}%", daemon.threshold);
    println!(
        "Executable: {}",
        daemon.executable.display().to_string().escape_debug()
    );
    println!(
        "Data Directory: {}",
        daemon.root.display().to_string().escape_debug()
    );
    println!(
        "Database: {}",
        daemon.db.display().to_string().escape_debug()
    );
    println!(
        "Daemon Output: {}",
        daemon.stdout.display().to_string().escape_debug()
    );
    println!(
        "Daemon Error: {}",
        daemon.stderr.display().to_string().escape_debug()
    );
    println!(
        "Job Log Directory: {}",
        daemon.job_logs.display().to_string().escape_debug()
    );

    // Display GPU info
    println!("\n--- GPU Info ---");
    if gpu_infos.is_empty() {
        println!("{}", yellow!("No NVIDIA GPUs found."));
    } else {
        let mut table = Table::new();
        table.load_preset(NOTHING).set_header(vec![
            "ID",
            "Name",
            "Memory (Used/Total)",
            "Temp",
            "GPU",
            "Mem",
            "State",
            "Job",
        ]);

        for gpu in gpu_infos {
            let daemon_info = gpus_status.iter().find(|d| d.id == gpu.id);
            let state = daemon_info
                .map(|d| format!("{:?}", d.state))
                .unwrap_or_else(|| "?".to_string());
            let job_id = daemon_info
                .and_then(|d| d.job_id)
                .map(|j| j.to_string())
                .unwrap_or_else(|| "-".to_string());

            table.add_row(vec![
                gpu.id.to_string(),
                gpu.name.clone(),
                format!(
                    "{:.1} / {:.1} GB",
                    gpu.memory_used as f64 / (1024.0 * 1024.0 * 1024.0),
                    gpu.memory_total as f64 / (1024.0 * 1024.0 * 1024.0)
                ),
                format!("{} °C", gpu.temp),
                format!("{}%", gpu.util_gpu),
                format!("{}%", gpu.util_memory),
                state,
                job_id,
            ]);
        }

        println!("{table}");
    }
}

/// Display all persisted job fields in database column order, then dependencies.
///
/// Environment variables show only their count by default. When expanded,
/// they are sorted by name and control characters are escaped.
///
/// # Arguments
///
/// * `job` - Complete job details to display.
/// * `show_env` - Expand all saved environment variables and their values.
pub(crate) fn show_job_info(job: &JobInfo, show_env: bool) {
    let ids = |values: &[usize]| {
        if values.is_empty() {
            "-".to_string()
        } else {
            values
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(",")
        }
    };
    println!("--- Job Info ---");
    println!("{:<24}{}", "ID:", job.id);
    println!("{:<24}{}", "Name:", job.name.as_deref().unwrap_or("-"));
    println!("{:<24}{}", "Status:", job.status.as_str());
    println!("{:<24}{} (UID {})", "Owner:", job.username, job.uid);
    println!("{:<24}{}", "Command:", job.command.join(" "));
    println!("{:<24}{}", "Allowed GPUs:", job.allowed_gpus);
    println!(
        "{:<24}{}",
        "Allocated GPUs:",
        job.allocated_gpus
            .as_deref()
            .map(ids)
            .unwrap_or_else(|| "-".to_string())
    );
    println!("{:<24}{}", "Required GPUs:", job.required_gpus);
    let count = job.envs.len();
    let unit = if count == 1 { "variable" } else { "variables" };
    if show_env || count == 0 {
        println!("{:<24}{count} {unit}", "Environment:");
    } else {
        println!(
            "{:<24}{count} {unit} (use cgm info {} --env to show)",
            "Environment:", job.id
        );
    }
    if show_env && count > 0 {
        let mut envs = job.envs.iter().collect::<Vec<_>>();
        envs.sort_by_key(|(left, _)| *left);
        for (key, value) in envs {
            println!("  {}={}", key.escape_debug(), value.escape_debug());
        }
    }
    println!("{:<24}{}", "Log Path:", job.log_path);
    println!("{:<24}{}", "TTY:", job.tty);
    println!("{:<24}{}", "Working Directory:", job.cwd);
    println!(
        "{:<24}{}",
        "Remaining Dependencies:", job.remaining_dependencies
    );
    println!(
        "{:<24}{}",
        "Start Time:",
        job.start_time
            .map(format_timestamp)
            .unwrap_or_else(|| "-".to_string())
    );
    println!(
        "{:<24}{}",
        "End Time:",
        job.end_time
            .map(format_timestamp)
            .unwrap_or_else(|| "-".to_string())
    );
    println!("{:<24}{}", "Dependencies:", ids(&job.dependencies));
}

/// Display supplied jobs without querying the daemon.
///
/// Empty lists display a message instead of a table.
///
/// # Arguments
///
/// * `jobs` - Jobs to display in the supplied order
/// * `total` - Total job count reported by the daemon
/// * `long_format` - Show detailed field names and full commands
/// * `command_length` - Maximum command length in compact output
pub(crate) fn show_list(
    jobs: &[JobPrintInfo],
    total: usize,
    long_format: bool,
    command_length: usize,
) {
    println!("--- Jobs ({}/{}) ---", jobs.len(), total);
    if jobs.is_empty() {
        println!("{}", yellow!("(no jobs)"));
        return;
    }

    let mut table = Table::new();
    let headers = if long_format {
        vec![
            "ID",
            "Name",
            "Status",
            "User",
            "Required GPUs",
            "Allowed GPUs",
            "Allocated GPUs",
            "Depends On",
            "Remaining",
            "Start",
            "Duration",
            "Command",
        ]
    } else {
        vec![
            "ID",
            "Name",
            "Status",
            "User",
            "Req GPU",
            "Allow GPU",
            "Alloc GPU",
            "Deps",
            "Remain",
            "Start",
            "Duration",
            "Cmd",
        ]
    };
    table.load_preset(NOTHING).set_header(headers);

    for job in jobs {
        let name = job.name.as_deref().unwrap_or("-");
        let allowed_gpus = job.allowed_gpus.to_string();
        let allocated_gpus = job
            .allocated_gpus
            .as_ref()
            .map(|gpus| {
                gpus.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_else(|| "-".to_string());
        let dependencies = if job.dependencies.is_empty() {
            "-".to_string()
        } else {
            job.dependencies
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        let remaining = if job.dependencies.is_empty() {
            "-".to_string()
        } else {
            format!("{}/{}", job.remaining_dependencies, job.dependencies.len())
        };
        let start_str = job
            .start_time
            .map(format_timestamp)
            .unwrap_or_else(|| "-".to_string());
        let duration_str = calculate_duration(job.start_time, job.end_time);
        let command = job.command.join(" ");
        let command = if long_format {
            command
        } else {
            truncate_command(command, command_length)
        };
        table.add_row(vec![
            Cell::new(job.id.to_string()),
            Cell::new(name),
            Cell::new(job.status.as_str()).fg(job.status.color()),
            Cell::new(&job.username),
            Cell::new(job.required_gpus.to_string()),
            Cell::new(allowed_gpus),
            Cell::new(allocated_gpus),
            Cell::new(dependencies),
            Cell::new(remaining),
            Cell::new(start_str),
            Cell::new(duration_str),
            Cell::new(command),
        ]);
    }

    println!("{table}");
}

#[cfg(test)]
mod tests {
    use super::truncate_command;

    #[test]
    fn keeps_short_commands_unchanged() {
        assert_eq!(
            truncate_command("python train.py".to_string(), 32),
            "python train.py"
        );
    }

    #[test]
    fn truncates_long_commands_with_an_ellipsis() {
        let command = "x".repeat(33);
        let truncated = truncate_command(command, 32);

        assert_eq!(truncated.chars().count(), 32);
        assert!(truncated.ends_with("..."));
    }
}
