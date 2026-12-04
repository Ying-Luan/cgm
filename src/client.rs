//! Socket client module
//!
//! Communicate with daemon via Unix Domain Socket, submit jobs and query GPU status.

use std::{
    io::{Read, Write},
    time::Duration,
};

use nix::unistd::Uid;

use crate::{
    runtime::{Access, connection_uid, socket},
    types::{
        DaemonInfo, DeleteTarget, Envelope, GpuSelection, GpuStatus, JobInfo, JobPrintInfo,
        JobRequest, Request, RerunContext, Response,
    },
};

/// Send request to daemon and receive response
///
/// # Arguments
///
/// * `request` - Request struct
///
/// # Returns
///
/// * `Response` - Daemon response
/// * `String` - Error message
fn send_request(request: Request) -> Result<Response, String> {
    let envelope = Envelope::new(request);
    let json = serde_json::to_string(&envelope)
        .map_err(|error| format!("Failed to serialize request: {error}"))?;

    let mut stream =
        socket::connect().map_err(|error| format!("Failed to connect to daemon: {error}"))?;
    let owner = connection_uid(&stream).map_err(|error| error.to_string())?;
    let access = Access::new(&envelope.payload, owner, Uid::effective());
    access.authorize()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(
            if matches!(
                envelope.payload,
                Request::Stop { .. } | Request::Cancel { .. }
            ) {
                35
            } else {
                10
            },
        )))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .map_err(|error| error.to_string())?;
    stream
        .write_all(json.as_bytes())
        .map_err(|error| format!("Failed to send request: {error}"))?;
    stream.shutdown(std::net::Shutdown::Write).ok();

    let mut buffer = String::new();
    stream
        .read_to_string(&mut buffer)
        .map_err(|error| format!("Failed to receive response: {error}"))?;
    Envelope::<Response>::parse(&buffer)
}

/// Request authorized shutdown and wait for the executor's cleanup acknowledgement.
///
/// # Arguments
///
/// * `force` - Terminate running tasks and wait for cleanup before stopping.
///
/// # Returns
///
/// Success after cleanup and release of the daemon socket, or an error.
pub(crate) fn stop(force: bool) -> Result<(), String> {
    match send_request(Request::Stop { force })? {
        Response::Stop => {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                match socket::bind() {
                    Ok(_) => return Ok(()),
                    Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {}
                    Err(error) => return Err(format!("Failed to confirm daemon exit: {error}")),
                }
                if std::time::Instant::now() >= deadline {
                    return Err("Shutdown completed but daemon socket is still occupied".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".to_string()),
    }
}

/// Submit job to daemon
///
/// # Arguments
///
/// * `request` - Job request struct
/// * `hold` - Submit in a held state
///
/// # Returns
///
/// * `JobInfo` - Persisted details of the submitted job on success
/// * `String` - Error message on failure
pub(crate) fn submit_job(request: JobRequest, hold: bool) -> Result<JobInfo, String> {
    match send_request(Request::Submit { job: request, hold })? {
        Response::Submit { job } => Ok(job),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".to_string()),
    }
}

/// Rerun an existing job as a new job
///
/// # Arguments
///
/// * `id` - Source job ID
/// * `name` - Optional job name override
/// * `allowed_gpus` - Optional allowed GPU ID override
/// * `required_gpus` - Optional required GPU count override
/// * `context` - Current terminal values overriding the saved context
/// * `log_path` - Optional log path override
/// * `tty` - Optional pseudo-terminal override
/// * `dependencies` - Optional dependency override
/// * `hold` - Create in a held state
///
/// # Returns
///
/// * `JobInfo` - Persisted details of the new job on success
/// * `String` - Error message on failure
#[expect(clippy::too_many_arguments)]
pub(crate) fn rerun_job(
    id: usize,
    name: Option<String>,
    allowed_gpus: Option<GpuSelection>,
    required_gpus: Option<usize>,
    context: RerunContext,
    log_path: Option<String>,
    tty: Option<bool>,
    dependencies: Option<Vec<usize>>,
    hold: bool,
) -> Result<JobInfo, String> {
    match send_request(Request::Rerun {
        id,
        name,
        allowed_gpus,
        required_gpus,
        context,
        log_path,
        tty,
        dependencies,
        hold,
    })? {
        Response::Rerun { job } => Ok(job),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".to_string()),
    }
}

/// Hold jobs.
///
/// # Arguments
///
/// * `ids` - Job IDs to hold.
///
/// # Returns
///
/// * `()` - Success
/// * `String` - Error message
pub(crate) fn hold_jobs(ids: Vec<usize>) -> Result<(), String> {
    match send_request(Request::Hold { ids })? {
        Response::Hold => Ok(()),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".into()),
    }
}

/// Release held jobs.
///
/// # Arguments
///
/// * `ids` - Job IDs to release.
///
/// # Returns
///
/// * `()` - Success
/// * `String` - Error message
pub(crate) fn release_jobs(ids: Vec<usize>) -> Result<(), String> {
    match send_request(Request::Release { ids })? {
        Response::Release => Ok(()),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".into()),
    }
}

/// Cancel job
///
/// # Arguments
///
/// * `ids` - Job IDs
/// * `force` - Force termination of running job
///
/// # Returns
///
/// * `()` - Success
/// * `String` - Error message
pub(crate) fn cancel_job(ids: Vec<usize>, force: bool) -> Result<(), String> {
    match send_request(Request::Cancel { ids, force })? {
        Response::Cancel => Ok(()),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".to_string()),
    }
}

/// Delete job
///
/// # Arguments
///
/// * `target` - Delete target (single, by status, or all)
/// * `preview` - Resolve the target without deleting it
///
/// # Returns
///
/// * `Vec<usize>` - Resolved or deleted job IDs
/// * `String` - Error message
pub(crate) fn delete_job(target: DeleteTarget, preview: bool) -> Result<Vec<usize>, String> {
    match send_request(Request::Delete { target, preview })? {
        Response::Delete { ids } => Ok(ids),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".to_string()),
    }
}

/// Query GPU status
///
/// # Returns
///
/// * `Vec<GpuStatus>` - GPU status list
/// * `String` - Error message
pub(crate) fn query_gpu_status() -> Result<(Vec<GpuStatus>, DaemonInfo), String> {
    match send_request(Request::Status)? {
        Response::Status { gpus, daemon } => Ok((gpus, daemon)),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".to_string()),
    }
}

/// List all jobs
///
/// # Arguments
///
/// * `limit` - Limit number of jobs returned, None for all
/// * `name` - Optional name substring filter
///
/// # Returns
///
/// * `(Vec<JobPrintInfo>, usize)` - Job info list and total count
/// * `String` - Error message
pub(crate) fn list_jobs(
    limit: Option<usize>,
    name: Option<String>,
) -> Result<(Vec<JobPrintInfo>, usize), String> {
    match send_request(Request::List { limit, name })? {
        Response::List { jobs, total } => Ok((jobs, total)),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".to_string()),
    }
}

/// Query complete job details with the current user's permissions.
///
/// # Arguments
///
/// * `id` - Job ID to query.
///
/// # Returns
///
/// The saved job details, including environment variables and directory.
pub(crate) fn get_job_info(id: usize) -> Result<JobInfo, String> {
    match send_request(Request::Info { id })? {
        Response::Info { job } => Ok(job),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response".to_string()),
    }
}

/// Get job log path
///
/// # Arguments
///
/// * `id` - Job ID
///
/// # Returns
///
/// * `String` - Log file path
/// * `String` - Error message
pub(crate) fn get_log_path(id: usize) -> Result<String, String> {
    match send_request(Request::Log { id })? {
        Response::Log { log_path } => Ok(log_path),
        Response::Error { message } => Err(message),
        _ => Err("Unexpected response from daemon".to_string()),
    }
}
