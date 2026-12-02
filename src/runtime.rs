//! Daemon runtime context, state paths, peer authorization, and the abstract socket.

mod identity;
mod paths;
pub(crate) mod socket;

pub(crate) use identity::{Access, connection_uid};
pub(crate) use paths::RuntimePaths;

use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::PathBuf,
};

use nix::unistd::{Uid, User};

use crate::{
    constants::{APP_VERSION, PROTOCOL_VERSION, SCHEMA_VERSION},
    types::{DaemonInfo, DaemonMode, DaemonState, SchedulerKind},
};

use self::paths::secure_dir;

/// Settings selected at daemon startup.
pub(crate) struct DaemonSettings {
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
}

/// Startup-selected mode, owner identity, and paths for one daemon.
pub(crate) struct Runtime {
    /// Explicit mode, never inferred from account names.
    pub(crate) mode: DaemonMode,
    /// Effective owner UID.
    pub(crate) owner_uid: Uid,
    /// Resolved owner account name.
    pub(crate) owner_name: String,
    /// Executable path captured before daemonization.
    pub(crate) executable: PathBuf,
    /// Persistent state and log paths.
    pub(crate) paths: RuntimePaths,
    /// Settings selected at daemon startup.
    pub(crate) settings: DaemonSettings,
}

impl Runtime {
    /// Resolve the startup identity and paths for the selected mode.
    ///
    /// # Arguments
    ///
    /// * `mode` - Explicit operating mode selected by the start command.
    /// * `gpu_indices` - GPU IDs managed by the daemon.
    /// * `interval` - Scheduling interval in seconds.
    /// * `max_cpu_jobs` - Maximum concurrent zero-GPU jobs.
    /// * `scheduler` - Scheduler strategy.
    /// * `threshold` - GPU memory threshold (%).
    ///
    /// # Returns
    ///
    /// Owner metadata, executable path, and selected state paths without creating files.
    pub(crate) fn new(
        mode: DaemonMode,
        gpu_indices: Vec<usize>,
        interval: u32,
        max_cpu_jobs: usize,
        scheduler: SchedulerKind,
        threshold: u32,
    ) -> Result<Self, String> {
        let uid = Uid::effective();
        let owner = User::from_uid(uid)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "Current user not found".to_string())?;
        Ok(Self {
            mode,
            owner_uid: uid,
            owner_name: owner.name,
            executable: std::env::current_exe().map_err(|error| error.to_string())?,
            paths: RuntimePaths::select(mode == DaemonMode::User)?,
            settings: DaemonSettings {
                gpu_indices,
                interval,
                max_cpu_jobs,
                scheduler,
                threshold,
            },
        })
    }

    /// Create and secure state directories and existing state files.
    ///
    /// Sets the process umask to `0077`; existing database and daemon log files
    /// must be regular, singly linked files owned by the effective user.
    ///
    /// # Returns
    ///
    /// Success after securing directories and setting existing state files to `0600`.
    pub(crate) fn secure(&self) -> Result<(), String> {
        let paths = &self.paths;
        let mode = match self.mode {
            DaemonMode::User => 0o700,
            DaemonMode::System => 0o711,
        };
        secure_dir(&paths.root, mode)?;
        secure_dir(&paths.job_logs, mode)?;
        // SQLite and daemon output must remain private under a traversable system directory.
        unsafe {
            nix::libc::umask(0o077);
        }
        let sqlite = paths.sqlite_files();
        for path in sqlite
            .iter()
            .map(PathBuf::as_path)
            .chain([paths.stdout.as_path(), paths.stderr.as_path()])
        {
            match fs::symlink_metadata(path) {
                Ok(metadata)
                    if metadata.is_file()
                        && metadata.uid() == Uid::effective().as_raw()
                        && metadata.nlink() == 1 =>
                {
                    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
                        .map_err(|e| format!("Failed to secure {}: {}", path.display(), e))?;
                }
                Ok(_) => return Err(format!("Unsafe state file: {}", path.display())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Failed to inspect {}: {}", path.display(), e)),
            }
        }

        Ok(())
    }

    /// Snapshot basic metadata in the daemon process.
    ///
    /// # Arguments
    ///
    /// * `state` - Runtime state to report in the snapshot.
    ///
    /// # Returns
    ///
    /// Metadata with this process's PID and the startup-selected identity and paths.
    pub(crate) fn info(&self, state: DaemonState) -> DaemonInfo {
        DaemonInfo {
            state,
            mode: self.mode,
            owner_uid: self.owner_uid.as_raw(),
            owner_name: self.owner_name.clone(),
            pid: std::process::id(),
            version: APP_VERSION.into(),
            protocol_version: PROTOCOL_VERSION,
            schema_version: SCHEMA_VERSION,
            gpu_indices: self.settings.gpu_indices.clone(),
            interval: self.settings.interval,
            max_cpu_jobs: self.settings.max_cpu_jobs,
            scheduler: self.settings.scheduler,
            threshold: self.settings.threshold,
            executable: self.executable.clone(),
            root: self.paths.root.clone(),
            db: self.paths.db.clone(),
            stdout: self.paths.stdout.clone(),
            stderr: self.paths.stderr.clone(),
            job_logs: self.paths.job_logs.clone(),
        }
    }
}
