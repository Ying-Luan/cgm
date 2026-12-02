//! Daemon identity and reported runtime state.

use std::{fmt, path::PathBuf};

use serde::{Deserialize, Serialize};

use super::scheduler::SchedulerKind;

/// Explicit daemon operating mode, selected at startup.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) enum DaemonMode {
    /// Personal daemon.
    User,
    /// Machine-wide daemon.
    System,
}

impl fmt::Display for DaemonMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::User => "user",
            Self::System => "system",
        })
    }
}

/// Runtime state.
#[derive(Serialize, Deserialize)]
pub(crate) enum DaemonState {
    /// Serving requests.
    Running,
    /// Coordinated shutdown is in progress.
    Stopping,
}

impl fmt::Display for DaemonState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Running => "Running",
            Self::Stopping => "Stopping",
        })
    }
}

/// Basic metadata available to status callers regardless of their UID.
#[derive(Serialize, Deserialize)]
pub(crate) struct DaemonInfo {
    /// Current runtime state.
    pub(crate) state: DaemonState,
    /// Selected operating mode.
    pub(crate) mode: DaemonMode,
    /// Effective owner UID.
    pub(crate) owner_uid: u32,
    /// Resolved owner account name.
    pub(crate) owner_name: String,
    /// Daemon process ID.
    pub(crate) pid: u32,
    /// Daemon build version.
    pub(crate) version: String,
    /// Version of the socket protocol.
    pub(crate) protocol_version: u32,
    /// Database schema version.
    pub(crate) schema_version: u32,
    /// GPU IDs managed by the daemon.
    pub(crate) gpu_indices: Vec<usize>,
    /// Scheduling interval in seconds.
    pub(crate) interval: u32,
    /// Maximum concurrent jobs requesting zero GPUs.
    pub(crate) max_cpu_jobs: usize,
    /// Scheduler strategy.
    pub(crate) scheduler: SchedulerKind,
    /// GPU memory threshold (%).
    pub(crate) threshold: u32,
    /// Executable used to start the daemon.
    pub(crate) executable: PathBuf,
    /// Persistent data directory.
    pub(crate) root: PathBuf,
    /// SQLite database file.
    pub(crate) db: PathBuf,
    /// Daemon standard output file.
    pub(crate) stdout: PathBuf,
    /// Daemon standard error file.
    pub(crate) stderr: PathBuf,
    /// Default job log directory.
    pub(crate) job_logs: PathBuf,
}
