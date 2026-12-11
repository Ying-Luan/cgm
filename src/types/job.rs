//! Job-related types
//!
//! Defines job struct, status enum, request and print info structures.

use std::{collections::HashMap, path::Path};

use comfy_table::Color;
use nix::unistd::{Uid, User};
use serde::{Deserialize, Serialize};
use serde_with::{FromInto, serde_as};

use crate::constants::{JOB_LOG_FILE_PREFIX, JOB_LOG_FILE_SUFFIX};

use super::{
    gpu::GpuSelection,
    hkt::{Hkt, Identity, Optional},
};

/// Job struct (used for database storage and scheduling)
pub(crate) struct Job {
    /// Job ID
    pub(crate) id: usize,
    /// Optional job name.
    pub(crate) name: Option<String>,
    /// Job status
    pub(crate) status: JobStatus,
    /// Owning user UID.
    pub(crate) uid: Uid,
    /// Submitting user name.
    pub(crate) username: String,
    /// Command
    pub(crate) command: Vec<String>,
    /// GPU selection this job may use.
    pub(crate) allowed_gpus: GpuSelection,
    /// GPU IDs allocated to the job.
    pub(crate) allocated_gpus: Option<Vec<usize>>,
    /// Number of GPUs requested
    pub(crate) required_gpus: usize,
    /// Environment variables snapshot
    pub(crate) envs: HashMap<String, String>,
    /// Log file path
    pub(crate) log_path: String,
    /// Whether task output uses a pseudo-terminal.
    pub(crate) tty: bool,
    /// Working directory at submission time
    pub(crate) cwd: String,
    /// Number of unfinished prerequisite jobs
    pub(crate) remaining_dependencies: usize,
    /// Job start time (Unix timestamp), None if not started
    pub(crate) start_time: Option<i64>,
    /// Job end time (Unix timestamp), None if not ended
    pub(crate) end_time: Option<i64>,
}

impl Job {
    /// Create job from a creation context.
    ///
    /// Resolve custom relative logs against the saved working directory.
    ///
    /// # Arguments
    ///
    /// * `id` - Job ID
    /// * `command` - Command to execute.
    /// * `context` - Job creation context.
    /// * `log_dir` - Selected daemon's default task log directory.
    /// * `caller` - Submitting caller UID.
    ///
    /// # Returns
    ///
    /// A pending job with no GPU allocation and a resolved log path.
    pub(crate) fn from_context(
        id: usize,
        command: Vec<String>,
        context: SubmitContext,
        log_dir: &Path,
        caller: Uid,
    ) -> Result<Self, String> {
        let log_path = context
            .log_path
            .map(|path| {
                if Path::new(&path).is_absolute() {
                    path
                } else {
                    Path::new(&context.cwd)
                        .join(path)
                        .to_string_lossy()
                        .into_owned()
                }
            })
            .unwrap_or_else(|| {
                log_dir
                    .join(format!("{JOB_LOG_FILE_PREFIX}{id}{JOB_LOG_FILE_SUFFIX}"))
                    .to_string_lossy()
                    .into_owned()
            });
        let username = User::from_uid(caller)
            .map_err(|error| format!("Failed to query user UID {caller}: {error}"))?
            .ok_or_else(|| format!("User not found for UID {caller}"))?
            .name;
        Ok(Job {
            id,
            name: context.name,
            status: JobStatus::Pending,
            uid: caller,
            username,
            command,
            allowed_gpus: context.allowed_gpus,
            allocated_gpus: None,
            required_gpus: context.required_gpus,
            envs: context.envs,
            log_path,
            tty: context.tty,
            cwd: context.cwd,
            remaining_dependencies: 0,
            start_time: None,
            end_time: None,
        })
    }
}

/// Shared job creation options.
#[derive(Serialize, Deserialize, Debug)]
pub(crate) struct JobContext<F: Hkt> {
    /// Optional job name.
    pub(crate) name: Option<String>,
    /// GPU selection this job may use.
    pub(crate) allowed_gpus: F::Of<GpuSelection>,
    /// Number of GPUs requested
    pub(crate) required_gpus: F::Of<usize>,
    /// Environment variables snapshot
    pub(crate) envs: F::Of<HashMap<String, String>>,
    /// Log file path
    pub(crate) log_path: Option<String>,
    /// Whether task output uses a pseudo-terminal.
    pub(crate) tty: F::Of<bool>,
    /// Working directory at submission time
    pub(crate) cwd: F::Of<String>,
    /// Prerequisite job IDs
    pub(crate) dependencies: F::Of<Vec<usize>>,
}

/// Complete submission context.
pub(crate) type SubmitContext = JobContext<Identity>;
/// Overrides for a rerun.
pub(crate) type RerunContext = JobContext<Optional>;

/// Job info struct for printing
#[derive(Serialize, Deserialize)]
pub(crate) struct JobPrintInfo {
    /// Job ID
    pub(crate) id: usize,
    /// Optional job name.
    pub(crate) name: Option<String>,
    /// Job status
    pub(crate) status: JobStatus,
    /// Submitting user
    pub(crate) username: String,
    /// Command
    pub(crate) command: Vec<String>,
    /// GPU selection this job may use.
    pub(crate) allowed_gpus: GpuSelection,
    /// GPU IDs allocated to the job.
    pub(crate) allocated_gpus: Option<Vec<usize>>,
    /// Number of GPUs requested
    pub(crate) required_gpus: usize,
    /// Number of unfinished prerequisite jobs
    pub(crate) remaining_dependencies: usize,
    /// Job start time (Unix timestamp), None if not started
    pub(crate) start_time: Option<i64>,
    /// Job end time (Unix timestamp), None if not ended
    pub(crate) end_time: Option<i64>,
    /// Prerequisite job IDs
    pub(crate) dependencies: Vec<usize>,
}

/// Complete job details.
#[serde_as]
#[derive(Serialize, Deserialize)]
pub(crate) struct JobInfo {
    /// Job ID.
    pub(crate) id: usize,
    /// Optional job name.
    pub(crate) name: Option<String>,
    /// Job status.
    pub(crate) status: JobStatus,
    /// Owning user UID.
    #[serde_as(as = "FromInto<u32>")]
    pub(crate) uid: Uid,
    /// Submitting user.
    pub(crate) username: String,
    /// Saved command arguments.
    pub(crate) command: Vec<String>,
    /// GPU selection this job may use.
    pub(crate) allowed_gpus: GpuSelection,
    /// Most recently allocated GPU IDs.
    pub(crate) allocated_gpus: Option<Vec<usize>>,
    /// Number of GPUs requested.
    pub(crate) required_gpus: usize,
    /// Saved environment variables.
    pub(crate) envs: HashMap<String, String>,
    /// Log file path.
    pub(crate) log_path: String,
    /// Whether task output uses a pseudo-terminal.
    pub(crate) tty: bool,
    /// Saved working directory.
    pub(crate) cwd: String,
    /// Number of unfinished prerequisites.
    pub(crate) remaining_dependencies: usize,
    /// Start time as Unix seconds, if started.
    pub(crate) start_time: Option<i64>,
    /// End time as Unix seconds, if ended.
    pub(crate) end_time: Option<i64>,
    /// Prerequisite job IDs.
    pub(crate) dependencies: Vec<usize>,
}

impl JobInfo {
    /// Combine a persisted job with its prerequisite IDs.
    ///
    /// # Arguments
    ///
    /// * `job` - Persisted job to consume.
    /// * `dependencies` - Prerequisite IDs in ascending order.
    ///
    /// # Returns
    ///
    /// Complete details for a single job.
    pub(crate) fn from_job(job: Job, dependencies: Vec<usize>) -> Self {
        Self {
            id: job.id,
            name: job.name,
            status: job.status,
            uid: job.uid,
            username: job.username,
            command: job.command,
            allowed_gpus: job.allowed_gpus,
            allocated_gpus: job.allocated_gpus,
            required_gpus: job.required_gpus,
            envs: job.envs,
            log_path: job.log_path,
            tty: job.tty,
            cwd: job.cwd,
            remaining_dependencies: job.remaining_dependencies,
            start_time: job.start_time,
            end_time: job.end_time,
            dependencies,
        }
    }
}

/// Job status enum
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub(crate) enum JobStatus {
    /// Unknown
    Unknown,
    /// Held and ineligible for scheduling.
    Held,
    /// Waiting for prerequisite jobs to complete
    Blocked,
    /// Waiting to be scheduled
    Pending,
    /// Running
    Running,
    /// Completed successfully
    Completed,
    /// Failed
    Failed,
    /// Cancelled
    Cancelled,
}

impl JobStatus {
    /// Convert to string
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Unknown => "unknown",
            JobStatus::Held => "held",
            JobStatus::Blocked => "blocked",
            JobStatus::Pending => "pending",
            JobStatus::Running => "running",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }

    /// Parse status from string
    pub(crate) fn from_str(s: &str) -> Self {
        match s {
            "held" => JobStatus::Held,
            "blocked" => JobStatus::Blocked,
            "pending" => JobStatus::Pending,
            "running" => JobStatus::Running,
            "completed" => JobStatus::Completed,
            "failed" => JobStatus::Failed,
            "cancelled" => JobStatus::Cancelled,
            _ => JobStatus::Unknown,
        }
    }

    /// Get terminal color for status
    pub(crate) fn color(&self) -> Color {
        match self {
            JobStatus::Held => Color::Yellow,
            JobStatus::Blocked => Color::Yellow,
            JobStatus::Pending => Color::Yellow,
            JobStatus::Running => Color::Green,
            JobStatus::Completed => Color::Green,
            JobStatus::Failed => Color::Red,
            JobStatus::Cancelled => Color::DarkGrey,
            JobStatus::Unknown => Color::DarkGrey,
        }
    }
}
