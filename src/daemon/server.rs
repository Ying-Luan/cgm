//! Socket communication server
//!
//! Listen on Unix Domain Socket, receive and handle client requests.

use std::{
    fs::{self, File},
    io::Read,
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::Duration,
};

use nix::unistd::{Uid, User};

use crate::{
    daemon::control::{self, Event},
    db::DbPool,
    hardware::GpuPool,
    macros::{green, red},
    runtime::{Access, Runtime, connection_uid},
    types::{
        DaemonMode, DaemonState, DeleteTarget, Envelope, GpuSelection, Job, JobInfo, JobPrintInfo,
        JobRequest, JobStatus, Request, RerunContext, Response,
    },
};

/// Server handling client requests via Unix Domain Socket
///
/// Owns the listener and shared resources used to process requests.
pub(crate) struct Server {
    /// Database connection pool for job persistence
    queue: DbPool,
    /// GPU pool for resource allocation tracking
    gpu_pool: GpuPool,
    /// Startup-selected identity and paths for status metadata.
    runtime: Runtime,
    /// Pre-bound abstract socket served until shutdown completes.
    listener: UnixListener,
    /// Internal task control channel.
    sender: Sender<Event>,
    /// Whether the executor is stopping.
    stopping: Arc<AtomicBool>,
    /// Whether the executor has stopped.
    stopped: Arc<AtomicBool>,
}

impl Server {
    /// Create a new Server instance
    ///
    /// # Arguments
    ///
    /// * `queue` - Database connection pool for job CRUD operations
    /// * `gpu_pool` - GPU pool for tracking GPU allocation state
    /// * `runtime` - Startup-selected mode, identity, and paths.
    /// * `listener` - The unique abstract socket held until shutdown completes.
    /// * `sender` - Task executor channel used for cancellation and shutdown.
    /// * `stopping` - Whether the executor is stopping.
    /// * `stopped` - Whether the executor has stopped.
    ///
    /// # Returns
    ///
    /// A new Server instance ready to run and handle requests
    pub(super) fn new(
        queue: DbPool,
        gpu_pool: GpuPool,
        runtime: Runtime,
        listener: UnixListener,
        sender: Sender<Event>,
        stopping: Arc<AtomicBool>,
        stopped: Arc<AtomicBool>,
    ) -> Self {
        Self {
            queue,
            gpu_pool,
            runtime,
            listener,
            sender,
            stopping,
            stopped,
        }
    }

    /// Serve the pre-bound listener until the executor finishes shutdown.
    ///
    /// # Returns
    ///
    /// Success after shutdown, or a listener configuration error.
    pub(super) fn run(&self) -> Result<(), String> {
        self.listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        println!("{}", green!("Daemon listening on abstract socket"));
        while !self.stopped.load(Ordering::SeqCst) {
            match self.listener.accept() {
                Ok((stream, _)) => self.handle_connection(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => eprintln!("{}", red!("{}", error)),
            }
        }

        Ok(())
    }

    /// Process a single client connection
    ///
    /// Reads JSON request from client, dispatches to handler, writes response.
    ///
    /// # Arguments
    ///
    /// * `stream` - Unix stream connected to client
    fn handle_connection(&self, mut stream: UnixStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let caller = match connection_uid(&stream) {
            Ok(uid) => uid,
            Err(error) => {
                let _ = serde_json::to_writer(
                    &stream,
                    &Envelope::new(Response::Error {
                        message: format!("Failed to obtain caller credentials: {}", error),
                    }),
                );
                return;
            }
        };

        // Read client request
        let mut buffer = String::new();
        if let Err(error) = stream.read_to_string(&mut buffer) {
            eprintln!("{}", red!("Failed to read request: {error}"));
            return;
        }

        // Parse and handle request
        let response = match Envelope::<Request>::parse(&buffer) {
            Ok(req) => {
                println!("{}", green!("Received request: {:?}", req));
                Handle::execute(
                    req,
                    caller,
                    &self.queue,
                    &self.gpu_pool,
                    &self.runtime,
                    &self.sender,
                    &self.stopping,
                    &self.stopped,
                )
            }
            Err(message) => Response::Error { message },
        };

        // Write response back to client
        if let Err(error) = serde_json::to_writer(&stream, &Envelope::new(response)) {
            eprintln!("{}", red!("Failed to write response: {error}"));
        }
    }
}

/// Handles one authenticated connection's request.
struct Handle<'a> {
    /// Request authorization context.
    access: Access,
    /// Database connection pool for job persistence.
    queue: &'a DbPool,
    /// GPU pool for resource allocation tracking.
    gpu_pool: &'a GpuPool,
    /// Startup-selected identity and paths for status metadata.
    runtime: &'a Runtime,
    /// Internal task control channel.
    sender: &'a Sender<Event>,
    /// Whether the executor is stopping.
    stopping: &'a AtomicBool,
    /// Whether the executor has stopped.
    stopped: &'a AtomicBool,
}

impl<'a> Handle<'a> {
    /// Construct a request handler, authorize, and execute the request.
    ///
    /// # Arguments
    ///
    /// * `req` - Request to handle.
    /// * `caller` - Authenticated caller UID.
    /// * `queue` - Database connection pool for job persistence.
    /// * `gpu_pool` - GPU pool for resource allocation tracking.
    /// * `runtime` - Startup-selected identity and paths for status metadata.
    /// * `sender` - Internal task control channel.
    /// * `stopping` - Whether the executor is stopping.
    /// * `stopped` - Whether the executor has stopped.
    ///
    /// # Returns
    ///
    /// The request response.
    #[expect(clippy::too_many_arguments)]
    fn execute(
        req: Request,
        caller: Uid,
        queue: &'a DbPool,
        gpu_pool: &'a GpuPool,
        runtime: &'a Runtime,
        sender: &'a Sender<Event>,
        stopping: &'a AtomicBool,
        stopped: &'a AtomicBool,
    ) -> Response {
        let handle = Self {
            access: Access::new(&req, runtime.owner_uid, caller),
            queue,
            gpu_pool,
            runtime,
            sender,
            stopping,
            stopped,
        };
        match handle.access.authorize() {
            Ok(()) => handle.dispatch(req),
            Err(message) => Response::Error { message },
        }
    }

    /// Route request to appropriate handler based on request type
    ///
    /// # Arguments
    ///
    /// * `req` - Parsed Request enum variant
    ///
    /// # Returns
    ///
    /// Response generated by the corresponding handler function
    fn dispatch(&self, req: Request) -> Response {
        if self.stopping.load(Ordering::SeqCst)
            && matches!(req, Request::Submit { .. } | Request::Rerun { .. })
        {
            return Response::Error {
                message: "Daemon is stopping; new jobs are not accepted".into(),
            };
        }
        match req {
            Request::Stop { force } => self.handle_stop(force),
            Request::Submit { job, hold } => self.handle_submit(job, hold),
            Request::Rerun {
                id,
                name,
                allowed_gpus,
                required_gpus,
                context,
                log_path,
                tty,
                dependencies,
                hold,
            } => self.handle_rerun(
                id,
                name,
                allowed_gpus,
                required_gpus,
                context,
                log_path,
                tty,
                dependencies,
                hold,
            ),
            Request::Hold { ids } => self.handle_hold(ids),
            Request::Release { ids } => self.handle_release(ids),
            Request::Cancel { ids, force } => self.handle_cancel(ids, force),
            Request::Delete { target, preview } => self.handle_delete(target, preview),
            Request::Status => self.handle_status(),
            Request::List { limit, name } => self.handle_list(limit, name),
            Request::Info { id } => self.handle_info(id),
            Request::Log { id } => self.handle_log(id),
        }
    }

    /// Ask the executor to stop.
    ///
    /// # Arguments
    ///
    /// * `force` - Terminate running tasks and wait for cleanup before stopping.
    ///
    /// # Returns
    ///
    /// A stop acknowledgement only after task finalization, or a refusal/error.
    fn handle_stop(&self, force: bool) -> Response {
        match control::stop(self.sender, self.stopped, force) {
            Ok(()) => Response::Stop,
            Err(message) => Response::Error { message },
        }
    }

    /// Handle job submission request
    ///
    /// Assigns a new job ID and returns the persisted details.
    ///
    /// # Arguments
    ///
    /// * `req` - Job request containing command, GPU count, environment, etc.
    /// * `hold` - Submit in a held state
    ///
    /// # Returns
    ///
    /// Response containing the new job details, or an error message on failure.
    fn handle_submit(&self, req: JobRequest, hold: bool) -> Response {
        match self.create_job(req, hold) {
            Ok(job) => Response::Submit { job },
            Err(message) => Response::Error { message },
        }
    }

    /// Handle job rerun request
    ///
    /// Creates a new job from an existing job, preserving the source job.
    ///
    /// # Arguments
    ///
    /// * `id` - Source job ID
    /// * `name` - Optional job name override
    /// * `allowed_gpus` - Optional allowed GPU ID override
    /// * `required_gpus` - Optional GPU count override
    /// * `context` - Current terminal values overriding the saved context
    /// * `log_path` - Optional log path override
    /// * `tty` - Optional pseudo-terminal override
    /// * `dependencies` - Optional dependency override
    /// * `hold` - Create in a held state
    ///
    /// # Returns
    ///
    /// Response containing the new job details, or an error message.
    #[expect(clippy::too_many_arguments)]
    fn handle_rerun(
        &self,
        id: usize,
        name: Option<String>,
        allowed_gpus: Option<GpuSelection>,
        required_gpus: Option<usize>,
        context: RerunContext,
        log_path: Option<String>,
        tty: Option<bool>,
        dependencies: Option<Vec<usize>>,
        hold: bool,
    ) -> Response {
        let job = match self.get_job_with_permission(id) {
            Ok(job) => job,
            Err(message) => return Response::Error { message },
        };

        if job.uid != self.access.caller() {
            return Response::Error {
                message: format!("Permission denied: job {id} belongs to another user"),
            };
        }

        let request = JobRequest {
            name: name.or(job.name),
            command: job.command,
            allowed_gpus: allowed_gpus.unwrap_or(job.allowed_gpus),
            required_gpus: required_gpus.unwrap_or(job.required_gpus),
            envs: context.envs.unwrap_or(job.envs),
            log_path,
            tty: tty.unwrap_or(job.tty),
            cwd: context.cwd.unwrap_or(job.cwd),
            dependencies: dependencies.unwrap_or_default(),
        };

        match self.create_job(request, hold) {
            Ok(job) => Response::Rerun { job },
            Err(message) => Response::Error { message },
        }
    }

    /// Create and persist a new job
    ///
    /// # Arguments
    ///
    /// * `req` - Job request containing command, GPU count, environment, etc.
    /// * `hold` - Create the job in a held state
    ///
    /// # Returns
    ///
    /// Persisted job details, or an error message on failure.
    fn create_job(&self, req: JobRequest, hold: bool) -> Result<JobInfo, String> {
        let caller = self.access.caller();
        if matches!(self.runtime.mode, DaemonMode::User) && caller != self.runtime.owner_uid {
            return Err("Job user does not match daemon owner".to_string());
        }
        let q = self.queue.lock().unwrap();
        let dependencies = req.dependencies.clone();
        let mut job = Job::from_request(
            q.get_max_id().unwrap_or(0) + 1,
            req,
            &self.runtime.paths.job_logs,
            caller,
        )?;

        if job.required_gpus > 0
            && let Some(allowed_gpus) = job.allowed_gpus.ids()
            && (!self.gpu_pool.lock().unwrap().manages_gpu_ids(allowed_gpus)
                || job.required_gpus > allowed_gpus.len())
        {
            return Err("Invalid allowed GPU selection for required GPU count".to_string());
        }

        q.insert_job_with_dependencies(&dependencies, &mut job, hold)?;
        if let Err(message) = self.prepare_log_file(&job.log_path, job.uid) {
            q.delete_jobs(&[job.id]).ok();
            return Err(message);
        }

        drop(q);
        self.get_job_info(job.id).map_err(|error| {
            format!(
                "Job {} was created, but reading its saved details failed: {}",
                job.id, error
            )
        })
    }

    /// Prepare log file for a new job
    ///
    /// Creates log file and parent directories if needed, sets ownership to job user.
    ///
    /// # Arguments
    ///
    /// * `log_file` - Path to the log file to prepare
    /// * `uid` - Owner UID for the log file
    ///
    /// # Returns
    ///
    /// `Ok(())` if log file is prepared successfully, `Err` with error message on failure
    fn prepare_log_file(&self, log_file: &str, uid: Uid) -> Result<(), String> {
        let user = User::from_uid(uid)
            .map_err(|error| format!("Failed to query user UID {}: {}", uid, error))?
            .ok_or_else(|| format!("User not found for UID {}", uid))?;
        let log = Path::new(log_file);
        let parent = log
            .parent()
            .ok_or_else(|| format!("Invalid log path: {}", log_file))?;

        fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create log dir: {}", error))?;
        let file = File::options()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|error| format!("Failed to prepare log file: {}", error))?;
        nix::unistd::fchown(&file, Some(user.uid), Some(user.gid))
            .map_err(|error| error.to_string())?;

        Ok(())
    }

    /// Hold pending or blocked jobs.
    ///
    /// # Arguments
    ///
    /// * `ids` - Job IDs to hold.
    ///
    /// # Returns
    ///
    /// Success after holding the jobs, or an error.
    fn handle_hold(&self, ids: Vec<usize>) -> Response {
        if ids.is_empty() {
            return Response::Error {
                message: "Job IDs cannot be empty".into(),
            };
        }
        for id in ids {
            match self.get_job_with_permission(id) {
                Ok(job) => match job.status {
                    JobStatus::Pending | JobStatus::Blocked => {
                        if let Err(error) =
                            self.queue
                                .lock()
                                .unwrap()
                                .update_status(id, JobStatus::Held, None)
                        {
                            return Response::Error {
                                message: format!("Failed to hold job {id}: {error}"),
                            };
                        }
                    }
                    status => {
                        return Response::Error {
                            message: format!(
                                "Cannot hold job {id} in the {} state",
                                status.as_str()
                            ),
                        };
                    }
                },
                Err(message) => return Response::Error { message },
            };
        }

        Response::Hold
    }

    /// Release held jobs.
    ///
    /// # Arguments
    ///
    /// * `ids` - Job IDs to release.
    ///
    /// # Returns
    ///
    /// Success after releasing the jobs, or an error.
    fn handle_release(&self, ids: Vec<usize>) -> Response {
        if ids.is_empty() {
            return Response::Error {
                message: "Job IDs cannot be empty".into(),
            };
        }
        for id in ids {
            match self.get_job_with_permission(id) {
                Ok(job) => match job.status {
                    JobStatus::Held => {
                        if let Err(error) =
                            self.queue
                                .lock()
                                .unwrap()
                                .update_status(id, JobStatus::Pending, None)
                        {
                            return Response::Error {
                                message: format!("Failed to release job {id}: {error}"),
                            };
                        }
                    }
                    _ => {
                        return Response::Error {
                            message: format!("Job {id} is not held"),
                        };
                    }
                },
                Err(message) => return Response::Error { message },
            };
        }

        Response::Release
    }

    /// Handle job cancellation request
    ///
    /// Checks permission and job status. Blocked and pending jobs are directly cancelled.
    ///
    /// Running jobs require `--force` flag and will be forcibly terminated.
    ///
    /// # Arguments
    ///
    /// * `ids` - Job IDs to cancel
    /// * `force` - Whether to forcibly terminate running jobs
    ///
    /// # Returns
    ///
    /// Response indicating success or failure of cancellation request, or error message on failure.
    fn handle_cancel(&self, ids: Vec<usize>, force: bool) -> Response {
        if ids.is_empty() {
            return Response::Error {
                message: "Job IDs cannot be empty".to_string(),
            };
        }
        let mut running = Vec::new();
        for id in ids {
            match self.get_job_with_permission(id) {
                Ok(job) => match job.status {
                    JobStatus::Held | JobStatus::Blocked | JobStatus::Pending => {
                        if let Err(error) =
                            self.queue
                                .lock()
                                .unwrap()
                                .update_status(id, JobStatus::Cancelled, None)
                        {
                            return Response::Error {
                                message: format!("Failed to cancel job {id}: {error}"),
                            };
                        }
                    }
                    JobStatus::Running if force => running.push(id),
                    JobStatus::Running => {
                        return Response::Error {
                            message: format!("Job {id} is running, requires --force"),
                        };
                    }
                    _ => {
                        return Response::Error {
                            message: format!("Job {id} has ended, cannot cancel"),
                        };
                    }
                },
                Err(message) => return Response::Error { message },
            };
        }
        if running.is_empty() {
            return Response::Cancel;
        }
        match control::cancel(self.sender, running, self.access.caller()) {
            Ok(()) => Response::Cancel,
            Err(message) => Response::Error { message },
        }
    }

    /// Handle job deletion request
    ///
    /// Only completed, failed, or cancelled jobs can be deleted.
    /// Pending and running jobs cannot be deleted.
    ///
    /// # Arguments
    ///
    /// * `target` - Jobs to delete
    /// * `preview` - Resolve the target without deleting it
    ///
    /// # Returns
    ///
    /// Response containing resolved or deleted IDs, or error message on failure.
    fn handle_delete(&self, target: DeleteTarget, preview: bool) -> Response {
        let result = match target {
            DeleteTarget::Ids(ids) => self.delete_ids(ids),
            DeleteTarget::ByStatuses(statuses) => self.delete_by_statuses(statuses),
            DeleteTarget::AllTerminated => self.delete_all_terminated(),
        };

        let (ids, log_paths) = match result {
            Ok(result) => result,
            Err(e) => return Response::Error { message: e },
        };

        if preview {
            return Response::Delete { ids };
        }

        // delete database records
        match self.queue.lock().unwrap().delete_jobs(&ids) {
            Ok(count) if count == ids.len() => {}
            Ok(count) => {
                return Response::Error {
                    message: format!(
                        "Deleted {count} of {} requested job records; deletion result is uncertain",
                        ids.len()
                    ),
                };
            }
            Err(error) => {
                return Response::Error {
                    message: error.to_string(),
                };
            }
        }

        // delete log files
        let mut errors = Vec::new();
        for path in &log_paths {
            if let Err(error) = fs::remove_file(path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                errors.push(format!("Failed to remove log {path:?}: {error}"));
            }
        }
        if errors.is_empty() {
            Response::Delete { ids }
        } else {
            Response::Error {
                message: format!(
                    "{}\nJob records were already deleted: {}",
                    errors.join("\n"),
                    ids.iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            }
        }
    }

    /// Delete a group of jobs after checking every status.
    ///
    /// Only allows deletion of jobs that are completed, failed, or cancelled.
    ///
    /// # Arguments
    ///
    /// * `ids` - Job IDs to delete.
    ///
    /// # Returns
    ///
    /// Job IDs and log paths, or an error.
    fn delete_ids(&self, ids: Vec<usize>) -> Result<(Vec<usize>, Vec<String>), String> {
        if ids.is_empty() {
            return Err("Job IDs cannot be empty".into());
        }
        let q = self.queue.lock().unwrap();
        let mut paths = Vec::with_capacity(ids.len());
        for &id in &ids {
            let job = match q.get_job_by_id(id) {
                Ok(Some(job)) => {
                    if !matches!(
                        job.status,
                        JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
                    ) {
                        return Err(format!(
                            "Job {} is {}, cannot delete",
                            id,
                            job.status.as_str()
                        ));
                    }

                    job
                }
                Ok(None) => return Err(format!("Failed to find job {id}")),
                Err(error) => return Err(format!("Failed to query job {id}: {error}")),
            };
            paths.push(job.log_path);
        }

        Ok((ids, paths))
    }

    /// Delete jobs by their statuses
    ///
    /// Only allows deletion of jobs that are completed, failed, or cancelled.
    ///
    /// # Arguments
    ///
    /// * `statuses` - List of job statuses to delete
    ///
    /// # Returns
    ///
    /// `Ok((ids, log_paths))` if jobs can be deleted
    fn delete_by_statuses(
        &self,
        statuses: Vec<JobStatus>,
    ) -> Result<(Vec<usize>, Vec<String>), String> {
        let allowed = |s: &JobStatus| {
            matches!(
                s,
                JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
            )
        };
        if !statuses.iter().all(allowed) {
            return Err("Only completed, failed, cancelled statuses are allowed".to_string());
        }

        let q = self.queue.lock().unwrap();
        q.get_jobs_by_statuses(&statuses)
            .map(|jobs| {
                let ids: Vec<usize> = jobs.iter().map(|j| j.id).collect();
                let paths: Vec<String> = jobs.iter().map(|j| j.log_path.clone()).collect();
                (ids, paths)
            })
            .map_err(|e| format!("Failed to query jobs: {}", e))
    }

    /// Delete all jobs that are in terminated states (completed, failed, cancelled)
    ///
    /// # Returns
    ///
    /// `Ok((ids, log_paths))` if jobs can be deleted
    fn delete_all_terminated(&self) -> Result<(Vec<usize>, Vec<String>), String> {
        let q = self.queue.lock().unwrap();
        let statuses = vec![
            JobStatus::Completed,
            JobStatus::Failed,
            JobStatus::Cancelled,
        ];
        q.get_jobs_by_statuses(&statuses)
            .map(|jobs| {
                let ids: Vec<usize> = jobs.iter().map(|j| j.id).collect();
                let paths: Vec<String> = jobs.iter().map(|j| j.log_path.clone()).collect();
                (ids, paths)
            })
            .map_err(|e| format!("Failed to query jobs: {}", e))
    }

    /// Handle GPU status query request
    ///
    /// # Returns
    ///
    /// Response containing list of all GPUs with their current status
    fn handle_status(&self) -> Response {
        Response::Status {
            gpus: if self.access.can_read_private_status() {
                self.gpu_pool.lock().unwrap().get_all_status()
            } else {
                Vec::new()
            },
            daemon: self.runtime.info(if self.stopping.load(Ordering::SeqCst) {
                DaemonState::Stopping
            } else {
                DaemonState::Running
            }),
        }
    }

    /// Handle job list request
    ///
    /// # Arguments
    ///
    /// * `limit` - Limit number of jobs returned, None for all
    /// * `name` - Optional name substring filter
    ///
    /// # Returns
    ///
    /// Jobs filtered by owner UID. Root user sees all jobs.
    fn handle_list(&self, limit: Option<usize>, name: Option<String>) -> Response {
        let (dependencies, total, jobs) = {
            let q = self.queue.lock().unwrap();

            let total = match q.get_job_count() {
                Ok(total) => total as usize,
                Err(error) => {
                    return Response::Error {
                        message: format!("Failed to count jobs: {error}"),
                    };
                }
            };
            let caller = self.access.caller();
            let jobs = match q.get_jobs(
                (!caller.is_root()).then_some(caller),
                name.as_deref(),
                limit,
            ) {
                Ok(jobs) => jobs,
                Err(error) => {
                    return Response::Error {
                        message: format!("Failed to query jobs: {error}"),
                    };
                }
            };

            let job_ids = jobs.iter().map(|job| job.id).collect::<Vec<_>>();
            let dependencies = match q.get_dependencies_by_job_ids(&job_ids) {
                Ok(dependencies) => dependencies,
                Err(error) => {
                    return Response::Error {
                        message: format!("Failed to read job dependencies: {error}"),
                    };
                }
            };

            (dependencies, total, jobs)
        };

        let job_infos: Vec<JobPrintInfo> = jobs
            .into_iter()
            .map(|j| JobPrintInfo {
                id: j.id,
                name: j.name,
                status: j.status,
                username: j.username,
                command: j.command,
                allowed_gpus: j.allowed_gpus,
                allocated_gpus: j.allocated_gpus,
                required_gpus: j.required_gpus,
                remaining_dependencies: j.remaining_dependencies,
                start_time: j.start_time,
                end_time: j.end_time,
                dependencies: dependencies.get(&j.id).cloned().unwrap_or_default(),
            })
            .collect();

        Response::List {
            jobs: job_infos,
            total,
        }
    }

    /// Query complete job details after checking ownership.
    ///
    /// # Arguments
    ///
    /// * `id` - Job ID to query.
    ///
    /// # Returns
    ///
    /// Complete details, or an error for lookup, permission, or database failure.
    fn handle_info(&self, id: usize) -> Response {
        match self.get_job_info(id) {
            Ok(job) => Response::Info { job },
            Err(message) => Response::Error { message },
        }
    }

    /// Read saved job details and dependencies after checking ownership.
    ///
    /// # Arguments
    ///
    /// * `id` - Job ID to query.
    ///
    /// # Returns
    ///
    /// Saved job details with prerequisite IDs in ascending order.
    fn get_job_info(&self, id: usize) -> Result<JobInfo, String> {
        let job = self.get_job_with_permission(id)?;
        let mut dependencies = self
            .queue
            .lock()
            .unwrap()
            .get_dependencies_by_job_ids(&[id])
            .map_err(|error| format!("Database error: {error}"))?;
        Ok(JobInfo::from_job(
            job,
            dependencies.remove(&id).unwrap_or_default(),
        ))
    }

    /// Handle job log path request
    ///
    /// # Arguments
    ///
    /// * `id` - Job ID
    ///
    /// # Returns
    ///
    /// Log file path for specified job after permission check.
    fn handle_log(&self, id: usize) -> Response {
        match self.get_job_with_permission(id) {
            Ok(job) => Response::Log {
                log_path: job.log_path,
            },
            Err(message) => Response::Error { message },
        }
    }

    /// Fetch job and verify user permission
    ///
    /// # Arguments
    ///
    /// * `id` - Job ID to fetch
    ///
    /// # Returns
    ///
    /// Job if found and caller has permission (root or job owner).
    fn get_job_with_permission(&self, id: usize) -> Result<Job, String> {
        let caller = self.access.caller();
        match self.queue.lock().unwrap().get_job_by_id(id) {
            Ok(Some(job)) => {
                if !caller.is_root() && caller != job.uid {
                    Err(format!(
                        "Permission denied: job {} belongs to user '{}'",
                        id, job.username
                    ))
                } else {
                    Ok(job)
                }
            }
            Ok(None) => Err(format!("Job {} not found", id)),
            Err(e) => Err(format!("Database error: {}", e)),
        }
    }
}
