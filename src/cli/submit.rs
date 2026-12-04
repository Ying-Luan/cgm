//! Submit job subcommand
//!
//! Submit a job via daemon, display its saved details.

use crate::{
    client::submit_job,
    config::{load_effective, validate_effective},
    macros::green,
    monitor::show_job_info,
    os::open_log_with_less,
    types::{EffectiveSubmitConfig, GpuSelection, JobRequest},
};

use super::utils::{exit_with_error, require_daemon};

/// Submit job to daemon
///
/// # Arguments
///
/// * `allow_gpus` - Optional comma-separated GPU IDs this job may use
/// * `command` - Command to execute and arguments
/// * `depends_on` - Optional comma-separated prerequisite job IDs
/// * `detach` - Detach flag, returns immediately after submission
/// * `follow` - Follow flag, opens less to follow the job log
/// * `hold` - Submit in a held state
/// * `log` - Optional log file path
/// * `name` - Optional job name
/// * `print_id` - Print only the new job ID
/// * `require_gpus` - Optional number of GPUs to request
/// * `tty` - Whether to use a pseudo-terminal for output
#[expect(clippy::too_many_arguments)]
pub(super) fn run(
    allow_gpus: Option<GpuSelection>,
    command: Vec<String>,
    depends_on: Option<Vec<usize>>,
    detach: bool,
    follow: bool,
    hold: bool,
    log: Option<String>,
    name: Option<String>,
    print_id: bool,
    require_gpus: Option<usize>,
    tty: Option<bool>,
) {
    require_daemon();

    let config = merge_config(allow_gpus, detach, follow, require_gpus, tty)
        .unwrap_or_else(|error| exit_with_error(&error));
    let dependencies = depends_on.unwrap_or_default();

    if config
        .allow_gpus
        .value
        .len()
        .is_some_and(|allowed_count| config.required_gpus.value > allowed_count)
    {
        exit_with_error("require-gpus cannot exceed the number of allowed GPUs");
    }

    let request = JobRequest {
        name,
        command,
        allowed_gpus: config.allow_gpus.value,
        required_gpus: config.required_gpus.value,
        envs: std::env::vars().collect(),
        log_path: log,
        tty: config.tty.value,
        cwd: std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|error| {
                exit_with_error(&format!("Failed to read current directory: {error}"))
            }),
        dependencies,
    };

    match submit_job(request, hold) {
        Ok(job) => {
            if print_id {
                println!("{}", job.id);
                return;
            }
            println!("{}", green!("Job submitted successfully."));
            show_job_info(&job, false);
            if !config.detach.value
                && let Err(e) = open_log_with_less(&job.log_path, 200, true)
            {
                exit_with_error(&format!("Failed to open log viewer: {}", e));
            }
        }
        Err(e) => exit_with_error(&format!("Failed to submit job: {}", e)),
    }
}

/// Merge CLI parameters and persistent configuration into effective submit options.
///
/// # Arguments
///
/// * `allow_gpus` - Optional comma-separated GPU IDs from CLI
/// * `detach` - Detach flag from CLI
/// * `follow` - Follow flag from CLI
/// * `require_gpus` - Optional number of GPUs from CLI
/// * `tty` - Optional pseudo-terminal override
///
/// # Returns
///
/// The effective submit configuration or an error message.
fn merge_config(
    allow_gpus: Option<GpuSelection>,
    detach: bool,
    follow: bool,
    require_gpus: Option<usize>,
    tty: Option<bool>,
) -> Result<EffectiveSubmitConfig, String> {
    let mut config = load_effective()?;
    if let Some(allow_gpus) = allow_gpus {
        config.submit.allow_gpus.value = allow_gpus;
    }
    if detach {
        config.submit.detach.value = true;
    } else if follow {
        config.submit.detach.value = false;
    }
    if let Some(require_gpus) = require_gpus {
        config.submit.required_gpus.value = require_gpus;
    }
    if let Some(tty) = tty {
        config.submit.tty.value = tty;
    }
    validate_effective(&config)?;

    Ok(config.submit)
}
