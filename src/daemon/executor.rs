//! Job execution and lifecycle coordination
//!
//! Serialize scheduling and control requests while job threads start and wait.

use std::{
    collections::HashMap,
    fs::File,
    io,
    os::unix::process::CommandExt,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use nix::{
    errno::Errno,
    pty::{Winsize, openpty},
    sys::signal::{self, Signal},
    unistd::{Pid, Uid, User},
};

use crate::{
    db::DbPool,
    hardware::GpuPool,
    types::{Job, JobStatus},
};

use super::{control::Event, scheduler::Scheduler};

/// Grace period between SIGTERM and SIGKILL for job process groups.
const GRACE: Duration = Duration::from_secs(5);

/// Execute single job
///
/// Opens the job's log file in append mode and redirects stdout/stderr to it,
/// starts subprocess with environment variables snapshot at submission time.
///
/// # Arguments
///
/// * `job` - Job to execute
/// * `gpus` - GPUs allocated to the job, passed via `CUDA_VISIBLE_DEVICES` environment variable
/// * `slave` - Optional pseudo-terminal output handle
///
/// # Returns
///
/// Subprocess handle and the opened log file.
fn execute_job(
    job: &Job,
    gpus: &[usize],
    slave: Option<File>,
) -> io::Result<(std::process::Child, File)> {
    let user = User::from_uid(job.uid)
        .map_err(io::Error::from)?
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("Job owner UID {} not found", job.uid),
            )
        })?;
    // only open log file
    let log_file = File::options()
        .create(true)
        .append(true)
        .open(&job.log_path)?;
    let stdout = match slave {
        Some(slave) => slave,
        None => log_file.try_clone()?,
    };
    let stderr = stdout.try_clone()?;

    let assigned_gpus = gpus
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");

    let mut cmd = Command::new("bash");
    cmd.arg("-c")
        .arg(job.command.join(" "))
        .current_dir(&job.cwd)
        .env_clear()
        .envs(
            job.envs
                .iter()
                .filter(|(key, _)| *key != "CUDA_VISIBLE_DEVICES"),
        )
        .env("CUDA_VISIBLE_DEVICES", assigned_gpus)
        .stdout(stdout)
        .stderr(stderr)
        .process_group(0);

    cmd.uid(user.uid.as_raw()).gid(user.gid.as_raw());

    // Shutdown signals are blocked in daemon threads, not in submitted jobs.
    // SAFETY: only signal-mask syscalls run between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            let mut empty = std::mem::zeroed::<nix::libc::sigset_t>();
            nix::libc::sigemptyset(&mut empty);
            if nix::libc::sigprocmask(nix::libc::SIG_SETMASK, &empty, std::ptr::null_mut()) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }

    Ok((cmd.spawn()?, log_file))
}

/// A running task and its blocking wait thread.
struct Task {
    /// Cancellation was requested before the terminal status update.
    cancelled: Arc<AtomicBool>,
    /// Whether this task consumes a CPU-only concurrency slot.
    cpu_only: bool,
    /// Child process group leader, cleared when the child is reaped.
    pid: Arc<Mutex<Option<u32>>>,
    /// Sole child reaper and finalizer.
    worker: Option<JoinHandle<()>>,
}

impl Task {
    /// Join the wait thread.
    ///
    /// # Returns
    ///
    /// Success after the worker finished, or an error if it panicked.
    fn join(&mut self) -> Result<(), String> {
        match self.worker.take() {
            Some(worker) => worker
                .join()
                .map_err(|_| "Task worker panicked".to_string()),
            None => Ok(()),
        }
    }
}

/// Terminate process groups, escalating to SIGKILL after the grace period.
///
/// # Arguments
///
/// * `pids` - Process group leader IDs.
/// * `grace` - Time allowed after SIGTERM before group SIGKILL.
///
/// # Returns
///
/// Success after signalling, or an error on signal failure.
fn terminate(pids: &[u32], grace: Duration) -> Result<(), String> {
    let groups = pids
        .iter()
        .map(|pid| Pid::from_raw(-(*pid as i32)))
        .collect::<Vec<_>>();
    for &group in &groups {
        match signal::kill(group, Signal::SIGTERM) {
            Ok(()) | Err(Errno::ESRCH) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        let mut live = false;
        for &group in &groups {
            match signal::kill(group, None) {
                Ok(()) => live = true,
                Err(Errno::ESRCH) => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        if !live {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    for &group in &groups {
        match signal::kill(group, Signal::SIGKILL) {
            Ok(()) | Err(Errno::ESRCH) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

/// Keep pending GPU jobs and only as many CPU-only jobs as there are slots.
///
/// # Arguments
///
/// * `pending` - Pending jobs to filter in-place.
/// * `running` - Number of CPU-only jobs currently running.
/// * `max_cpu_jobs` - Maximum number of concurrent CPU-only jobs.
fn limit_cpu_jobs(pending: &mut Vec<Job>, running: usize, max_cpu_jobs: usize) {
    let mut slots = max_cpu_jobs.saturating_sub(running);
    pending.retain(|job| {
        if job.required_gpus != 0 {
            true
        } else if slots > 0 {
            slots -= 1;
            true
        } else {
            false
        }
    });
}

/// Allocate GPUs, start a job, and register its wait thread.
///
/// # Arguments
///
/// * `job` - Job to launch.
/// * `gpus` - GPUs allocated to the job.
/// * `db` - Database connection pool for updating job status.
/// * `gpu_pool` - GPU manager connection pool for updating GPU allocation and releasing after completion.
/// * `tasks` - Registered running tasks.
fn launch_job(
    job: Job,
    gpus: Vec<usize>,
    db: &DbPool,
    gpu_pool: &GpuPool,
    tasks: &mut HashMap<usize, Task>,
) {
    // Allocate GPUs and update database status to Running
    gpu_pool.lock().unwrap().allocate_batch(job.id, &gpus);
    let marked = db
        .lock()
        .unwrap()
        .update_status(job.id, JobStatus::Running, Some(&gpus));
    if let Err(error) = marked {
        eprintln!("Failed to mark job {} running: {error}", job.id);
        gpu_pool.lock().unwrap().release_batch(&gpus);
        return;
    }

    let id = job.id;
    let cpu_only = job.required_gpus == 0;
    let cancelled = Arc::new(AtomicBool::new(false));
    let pid = Arc::new(Mutex::new(None));
    let worker_pid = Arc::clone(&pid);
    let worker_cancelled = Arc::clone(&cancelled);
    let worker_gpus = gpus.clone();
    let worker_db = Arc::clone(db);
    let worker_gpu_pool = Arc::clone(gpu_pool);
    let worker = thread::Builder::new()
        .name(format!("cgm-job-{id}"))
        .spawn(move || {
            let pty = if job.tty {
                openpty(
                    Some(&Winsize {
                        ws_row: 24,
                        ws_col: 80,
                        ws_xpixel: 0,
                        ws_ypixel: 0,
                    }),
                    None,
                )
                .map(|pty| (Some(File::from(pty.master)), Some(File::from(pty.slave))))
                .map_err(io::Error::from)
            } else {
                Ok((None, None))
            };
            let success = match pty.and_then(|(master, slave)| {
                execute_job(&job, &worker_gpus, slave).map(|(child, log)| (child, log, master))
            }) {
                Ok((mut child, mut log, master)) => {
                    *worker_pid.lock().unwrap() = Some(child.id());
                    // Record subprocess PID for subsequent monitoring and management
                    worker_gpu_pool
                        .lock()
                        .unwrap()
                        .update_pid_batch(&worker_gpus, child.id());

                    let log_result = master.map_or(Ok(()), |mut master| {
                        match io::copy(&mut master, &mut log) {
                            Ok(_) => Ok(()),
                            // Linux PTYs report EIO when the slave closes.
                            Err(error) if error.raw_os_error() == Some(nix::libc::EIO) => Ok(()),
                            Err(error) => Err(error),
                        }
                    });
                    if let Err(error) = &log_result {
                        eprintln!("Failed to write job {id} PTY output: {error}");
                    }
                    let waited = child.wait();
                    log_result.is_ok() && waited.is_ok_and(|status| status.success())
                }
                Err(error) => {
                    eprintln!("Failed to start job {id}: {error}");
                    false
                }
            };
            let status = if worker_cancelled.load(Ordering::SeqCst) {
                JobStatus::Cancelled
            } else if success {
                JobStatus::Completed
            } else {
                JobStatus::Failed
            };

            *worker_pid.lock().unwrap() = None;
            if let Err(error) = worker_db.lock().unwrap().update_status(id, status, None) {
                eprintln!("Failed to persist job {id} status: {error}");
            }
            worker_gpu_pool.lock().unwrap().release_batch(&worker_gpus);
        });
    match worker {
        Ok(worker) => {
            tasks.insert(
                id,
                Task {
                    cancelled,
                    cpu_only,
                    pid,
                    worker: Some(worker),
                },
            );
        }
        Err(error) => {
            eprintln!("Failed to create job {id} worker thread: {error}");
            if let Err(error) = db
                .lock()
                .unwrap()
                .update_status(id, JobStatus::Failed, None)
            {
                eprintln!("Failed to persist job {id} startup failure: {error}");
            }
            gpu_pool.lock().unwrap().release_batch(&gpus);
        }
    }
}

/// Coordinates job scheduling, execution, and control.
pub(super) struct Executor {
    /// Shared database.
    db: DbPool,
    /// GPU manager.
    gpu_pool: GpuPool,
    /// Scheduler strategy.
    scheduler: Box<dyn Scheduler>,
    /// Sole receiver of control events.
    events: Receiver<Event>,
    /// Whether the executor is stopping.
    stopping: Arc<AtomicBool>,
    /// Whether the executor has stopped.
    stopped: Arc<AtomicBool>,
    /// Running tasks keyed by job ID.
    tasks: HashMap<usize, Task>,
    /// Scheduling interval.
    interval: Duration,
    /// Maximum number of concurrent zero-GPU jobs.
    max_cpu_jobs: usize,
}

impl Executor {
    /// Create an executor with no running tasks.
    ///
    /// # Arguments
    ///
    /// * `db` - Shared database.
    /// * `gpu_pool` - GPU manager.
    /// * `interval` - Seconds between scheduling cycles.
    /// * `max_cpu_jobs` - Maximum number of concurrent zero-GPU jobs.
    /// * `scheduler` - Scheduler algorithm.
    /// * `events` - Sole receiver of control events.
    /// * `stopping` - Whether the executor is stopping.
    /// * `stopped` - Whether the executor has stopped.
    ///
    /// # Returns
    ///
    /// A new executor.
    #[expect(clippy::too_many_arguments)]
    pub(super) fn new(
        db: DbPool,
        gpu_pool: GpuPool,
        interval: u32,
        max_cpu_jobs: usize,
        scheduler: Box<dyn Scheduler>,
        events: Receiver<Event>,
        stopping: Arc<AtomicBool>,
        stopped: Arc<AtomicBool>,
    ) -> Self {
        Self {
            db,
            gpu_pool,
            scheduler,
            events,
            stopping,
            stopped,
            tasks: HashMap::new(),
            interval: Duration::from_secs(u64::from(interval)),
            max_cpu_jobs,
        }
    }

    /// Process lifecycle events and schedule tasks until shutdown.
    pub(super) fn run(mut self) {
        let mut next_schedule = Instant::now();
        loop {
            self.prune_finished();

            let event = if self.stopping.load(Ordering::SeqCst) {
                match self.events.recv() {
                    Ok(event) => Some(event),
                    Err(_) => return,
                }
            } else {
                match self
                    .events
                    .recv_timeout(next_schedule.saturating_duration_since(Instant::now()))
                {
                    Ok(event) => Some(event),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            };
            if let Some(event) = event {
                match event {
                    Event::Cancel { ids, caller, reply } => {
                        let result = ids.into_iter().try_for_each(|id| {
                            self.cancel(id, caller)
                                .and_then(|()| {
                                    self.tasks
                                        .get_mut(&id)
                                        .ok_or_else(|| {
                                            "Running task has no process registration".to_string()
                                        })?
                                        .join()
                                })
                                .map_err(|error| format!("Job {id}: {error}"))?;
                            self.tasks.remove(&id);
                            Ok(())
                        });
                        let _ = reply.send(result);
                    }
                    Event::Stop { force, reply } => match self.stop(force) {
                        Ok(()) => {
                            self.stopped.store(true, Ordering::SeqCst);
                            let _ = reply.send(Ok(()));
                            return;
                        }
                        Err(error) => {
                            let _ = reply.send(Err(error));
                        }
                    },
                }
            }
            if !self.stopping.load(Ordering::SeqCst) && Instant::now() >= next_schedule {
                self.schedule();
                next_schedule = Instant::now() + self.interval;
            }
        }
    }

    /// Schedule pending jobs once.
    fn schedule(&mut self) {
        self.gpu_pool.lock().unwrap().refresh_state();
        let mut pending = self
            .db
            .lock()
            .unwrap()
            .get_jobs_by_status(JobStatus::Pending)
            .unwrap_or_default();
        let running_cpu = self.tasks.values().filter(|task| task.cpu_only).count();
        limit_cpu_jobs(&mut pending, running_cpu, self.max_cpu_jobs);
        let mut launch =
            |job, gpus| launch_job(job, gpus, &self.db, &self.gpu_pool, &mut self.tasks);
        self.scheduler
            .schedule(Arc::clone(&self.gpu_pool), &mut launch, pending);
    }

    /// Cancel a running task after rechecking its state, owner, and process.
    ///
    /// # Arguments
    ///
    /// * `id` - Task ID.
    /// * `caller` - Authenticated requester UID.
    ///
    /// # Returns
    ///
    /// Success after the process group was terminated, or an error.
    fn cancel(&self, id: usize, caller: Uid) -> Result<(), String> {
        let job = self
            .db
            .lock()
            .unwrap()
            .get_job_by_id(id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Job {id} not found"))?;
        if !caller.is_root() && caller != job.uid {
            return Err("Permission denied".to_string());
        }
        if job.status != JobStatus::Running {
            return Err("Job has ended, cannot cancel".to_string());
        }
        let task = self
            .tasks
            .get(&id)
            .ok_or_else(|| "Running task has no process registration".to_string())?;
        let registered = task.pid.lock().unwrap();
        let pid = (*registered)
            .ok_or_else(|| "Job is still starting; retry cancellation later".to_string())?;
        task.cancelled.store(true, Ordering::SeqCst);
        terminate(&[pid], GRACE)
    }

    /// Stop scheduling and optionally terminate all running tasks.
    ///
    /// # Arguments
    ///
    /// * `force` - Terminate running tasks instead of refusing shutdown.
    ///
    /// # Returns
    ///
    /// Success after all tasks finalized, or a refusal/error.
    fn stop(&mut self, force: bool) -> Result<(), String> {
        self.prune_finished();
        if !force {
            if !self.tasks.is_empty() {
                return Err("Running or finishing jobs exist; use --force".to_string());
            }
            self.stopping.store(true, Ordering::SeqCst);
        } else {
            let mut pids = Vec::new();
            let registered = self
                .tasks
                .values()
                .map(|task| task.pid.lock().unwrap())
                .collect::<Vec<_>>();
            for pid in &registered {
                let pid = (**pid)
                    .ok_or_else(|| "A job is still starting; retry stop later".to_string())?;
                pids.push(pid);
            }
            for task in self.tasks.values() {
                task.cancelled.store(true, Ordering::SeqCst);
            }
            self.stopping.store(true, Ordering::SeqCst);
            terminate(&pids, GRACE)?;
            drop(registered);
            for task in self.tasks.values_mut() {
                task.join()?;
            }
            self.tasks.clear();
        }

        Ok(())
    }

    /// Remove tasks whose wait thread has already finished.
    fn prune_finished(&mut self) {
        self.tasks.retain(|_, task| {
            !task
                .worker
                .as_ref()
                .is_some_and(|worker| worker.is_finished())
        });
    }
}
