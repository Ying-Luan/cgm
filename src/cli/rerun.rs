//! Rerun job subcommand
//!
//! Rerun a saved job, display the new job's details.

use std::str::FromStr;

use crate::{
    client::rerun_job,
    config::{load_effective, validate_effective},
    macros::green,
    monitor::show_job_info,
    os::open_log_with_less,
    types::{EffectiveRerunConfig, GpuSelection, RerunContext},
};

use super::utils::{exit_with_error, require_daemon};

/// Fields to replace with values from the current terminal.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CurrentFields {
    /// Whether to use the current working directory.
    dir: bool,
    /// Whether to use the current environment variables.
    env: bool,
}

impl FromStr for CurrentFields {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let mut fields = Self {
            dir: false,
            env: false,
        };
        for field in value.split(',') {
            let (selected, name) = match field {
                "dir" | "d" => (&mut fields.dir, "dir"),
                "env" | "e" => (&mut fields.env, "env"),
                _ => {
                    return Err(format!(
                        "Invalid current field '{field}'; expected env (e) or dir (d)"
                    ));
                }
            };
            if *selected {
                return Err(format!("Duplicate current field '{name}'"));
            }
            *selected = true;
        }
        Ok(fields)
    }
}

/// Rerun an existing job as a new job
///
/// # Arguments
///
/// * `id` - Source job ID
/// * `allow_gpus` - Optional comma-separated GPU IDs this job may use
/// * `current` - Fields to replace with values from the current terminal
/// * `depends_on` - Optional comma-separated prerequisite job IDs
/// * `detach` - Detach flag, returns immediately after submission
/// * `follow` - Follow flag, opens less to follow the new job log
/// * `hold` - Create in a held state
/// * `log` - Optional log path override
/// * `name` - Optional job name override
/// * `print_id` - Print only the new job ID
/// * `require_gpus` - Optional GPU count override
/// * `tty` - Optional pseudo-terminal override
#[expect(clippy::too_many_arguments)]
pub(super) fn run(
    id: usize,
    allow_gpus: Option<GpuSelection>,
    current: Option<CurrentFields>,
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

    let config = merge_config(detach, follow).unwrap_or_else(|error| exit_with_error(&error));

    let context = RerunContext {
        name,
        allowed_gpus: allow_gpus,
        required_gpus: require_gpus,
        envs: current
            .as_ref()
            .is_some_and(|fields| fields.env)
            .then(|| std::env::vars().collect()),
        log_path: log,
        tty,
        cwd: if current.as_ref().is_some_and(|fields| fields.dir) {
            Some(
                std::env::current_dir()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|error| {
                        exit_with_error(&format!("Failed to read current directory: {error}"))
                    }),
            )
        } else {
            None
        },
        dependencies: depends_on,
    };
    match rerun_job(id, context, hold) {
        Ok(job) => {
            if print_id {
                println!("{}", job.id);
                return;
            }
            println!("{}", green!("Job rerun submitted successfully."));
            show_job_info(&job, false);
            if !config.detach.value
                && let Err(e) = open_log_with_less(&job.log_path, 200, true)
            {
                exit_with_error(&format!("Failed to open log viewer: {}", e));
            }
        }
        Err(e) => exit_with_error(&format!("Failed to rerun job: {}", e)),
    }
}

/// Merge CLI parameters and persistent configuration into effective rerun configuration.
///
/// # Arguments
///
/// * `detach` - Detach flag from CLI
/// * `follow` - Follow flag from CLI
///
/// # Returns
///
/// The effective rerun configuration or an error message.
fn merge_config(detach: bool, follow: bool) -> Result<EffectiveRerunConfig, String> {
    let mut config = load_effective()?;
    if detach {
        config.rerun.detach.value = true;
    } else if follow {
        config.rerun.detach.value = false;
    };
    validate_effective(&config)?;

    Ok(config.rerun)
}
