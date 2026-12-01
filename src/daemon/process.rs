//! Daemon start and stop
//!
//! Background startup, readiness acknowledgement, and coordinated signal shutdown.

use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::OpenOptionsExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
    process::exit,
    sync::{Arc, atomic::AtomicBool, mpsc},
    thread,
    time::Duration,
};

use daemonize::{Daemonize, Outcome};
use nix::{
    sys::signal::{self, SigSet, Signal},
    unistd::Pid,
};

use crate::{
    db::DataBase, hardware::GpuManager, macros::green, runtime::Runtime, types::SchedulerKind,
};

use super::{control, executor::Executor, server::Server};

/// Child notification that initialization is complete.
const READY: &str = "READY";
/// Parent acknowledgement of daemon readiness.
const ACK: &str = "ACK";
/// Prefix for daemon initialization errors.
const ERROR: &str = "ERROR";

/// Start daemon
///
/// Creates daemonize instance, forks child process, initializes database and GPU manager,
/// starts scheduler thread and socket listener.
///
/// # Arguments
///
/// * `listener` - Socket bound before initialization, retained through shutdown.
/// * `runtime` - Startup mode, identity, and state paths.
/// * `gpu_indices` - GPU index list managed by CGM
/// * `interval` - Scheduling interval in seconds
/// * `scheduler` - Scheduler strategy
/// * `threshold` - GPU memory threshold (%)
///
/// # Returns
///
/// Success in the parent only after initialization and readiness acknowledgement.
pub(crate) fn start_daemon(
    listener: UnixListener,
    runtime: Runtime,
    gpu_indices: Vec<usize>,
    interval: u32,
    scheduler: SchedulerKind,
    threshold: u32,
) -> Result<(), String> {
    let open_log = |path: &Path| {
        File::options()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(nix::libc::O_NOFOLLOW)
            .open(path)
    };
    let stdout = open_log(&runtime.paths.stdout)
        .map_err(|error| format!("Failed to open daemon stdout: {error}"))?;
    let stderr = open_log(&runtime.paths.stderr)
        .map_err(|error| format!("Failed to open daemon stderr: {error}"))?;

    let (parent, mut child) = UnixStream::pair().map_err(|error| error.to_string())?;
    parent
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| error.to_string())?;

    let daemonize = Daemonize::new().umask(0o077).stdout(stdout).stderr(stderr);

    match daemonize.execute() {
        Outcome::Parent(result) => {
            drop(child);
            drop(listener);
            let status = result.map_err(|error| format!("Failed to daemonize: {error}"))?;
            if status.first_child_exit_code != 0 {
                return Err(format!(
                    "Daemonization failed: {}",
                    status.first_child_exit_code
                ));
            }

            wait_for_daemon(parent)
        }
        Outcome::Child(result) => {
            drop(parent);
            if let Err(error) = result {
                let _ = writeln!(child, "{ERROR} {error}");
                exit(1);
            }

            run_daemon(
                child,
                listener,
                runtime,
                gpu_indices,
                interval,
                scheduler,
                threshold,
            )
        }
    }
}

/// Wait for daemon initialization and acknowledge readiness.
///
/// # Arguments
///
/// * `parent` - Parent side of the startup handshake.
///
/// # Returns
///
/// Success after acknowledging readiness, or an initialization error.
fn wait_for_daemon(mut parent: UnixStream) -> Result<(), String> {
    let mut reader = BufReader::new(&parent);

    // Read the daemon PID from the child process.
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|error| format!("Daemon initialization failed: {error}"))?;
    let pid: i32 = line
        .trim()
        .parse()
        .map_err(|_| "Daemon exited before initialization".to_string())?;

    // Read the daemon READY message from the child process and write the ACK.
    if let Err((error, timed_out)) = read_ready(&mut reader) {
        if timed_out {
            let _ = signal::kill(Pid::from_raw(pid), Signal::SIGKILL);
        }
        return Err(format!("Daemon initialization failed: {error}"));
    }
    writeln!(parent, "{ACK}")
        .map_err(|error| format!("Daemon readiness acknowledgement failed: {error}"))?;

    Ok(())
}

/// Initialize and run the daemon child process.
///
/// # Arguments
///
/// * `child` - Child side of the startup handshake.
/// * `listener` - Socket held until shutdown.
/// * `runtime` - Startup information.
/// * `gpu_indices` - GPU IDs managed by CGM.
/// * `interval` - Scheduling interval in seconds.
/// * `scheduler` - Scheduler strategy.
/// * `threshold` - GPU memory threshold (%).
fn run_daemon(
    mut child: UnixStream,
    listener: UnixListener,
    runtime: Runtime,
    gpu_indices: Vec<usize>,
    interval: u32,
    scheduler: SchedulerKind,
    threshold: u32,
) -> ! {
    if writeln!(child, "{}", std::process::id()).is_err() {
        exit(1);
    }

    // Initialize database and GPU manager.
    let initialized = std::panic::catch_unwind(|| {
        let db = DataBase::open(&runtime.paths.db).map_err(|error| error.to_string())?;
        db.lock()
            .unwrap()
            .recover_running()
            .map_err(|error| format!("Failed to recover running jobs: {error}"))?;
        let gpu_pool = GpuManager::new(gpu_indices, threshold);

        Ok::<_, String>((db, gpu_pool))
    });
    let (db, gpu_pool) = match initialized {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => {
            let _ = writeln!(child, "{ERROR} {error}");
            exit(1);
        }
        Err(_) => {
            let _ = writeln!(child, "{ERROR} initialization panicked");
            exit(1);
        }
    };

    // Block shutdown signals in the daemon process to ensure graceful cleanup.
    let mut signals = SigSet::empty();
    signals.add(Signal::SIGTERM);
    signals.add(Signal::SIGINT);
    if let Err(error) = signals.thread_block() {
        let _ = writeln!(child, "{ERROR} Failed to block shutdown signals: {error}");
        exit(1);
    }

    let (sender, events) = mpsc::channel();
    let stopping = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(AtomicBool::new(false));

    let server = Server::new(
        Arc::clone(&db),
        Arc::clone(&gpu_pool),
        runtime,
        listener,
        sender.clone(),
        Arc::clone(&stopping),
        Arc::clone(&stopped),
    );

    // Start the executor thread.
    let (begin, ready_to_run) = mpsc::channel();
    let executor = Executor::new(
        db,
        gpu_pool,
        interval,
        scheduler.into(),
        events,
        Arc::clone(&stopping),
        Arc::clone(&stopped),
    );
    let executor = match thread::Builder::new()
        .name("cgm-executor".into())
        .spawn(move || {
            if ready_to_run.recv().is_ok() {
                executor.run();
            }
        }) {
        Ok(executor) => executor,
        Err(error) => {
            let _ = writeln!(child, "{ERROR} Failed to start executor: {error}");
            exit(1);
        }
    };

    // Notify the parent that initialization is complete and wait for the ACK.
    if writeln!(child, "{READY}").is_err() {
        exit(1);
    }
    let _ = child.set_read_timeout(Some(Duration::from_secs(30)));
    let mut acknowledgement = String::new();
    if BufReader::new(&child)
        .read_line(&mut acknowledgement)
        .is_err()
        || acknowledgement.trim() != ACK
    {
        exit(1);
    }
    drop(child);

    // Start the executor thread.
    if begin.send(()).is_err() {
        exit(1);
    }

    // Listen for signals and initiate graceful shutdown.
    let signal_sender = sender.clone();
    let signal_stopped = Arc::clone(&stopped);
    thread::spawn(move || {
        while signals.wait().is_ok() {
            match control::stop(&signal_sender, &signal_stopped, true) {
                Ok(()) => break,
                Err(error) => eprintln!("Signal shutdown failed: {error}"),
            }
        }
    });

    println!(
        "{}",
        green!(
            "Daemon started successfully with PID: {} and scheduler: {:?}",
            std::process::id(),
            scheduler
        )
    );

    if let Err(error) = server.run() {
        eprintln!("Daemon server failed: {error}");
        if let Err(error) = control::stop(&sender, &stopped, true) {
            eprintln!("Daemon cleanup failed: {error}");
        }
    }
    if executor.join().is_err() {
        eprintln!("Task executor panicked");
        exit(1);
    }
    exit(0);
}

/// Read the child's initialization result without treating EOF as readiness.
///
/// # Arguments
///
/// * `reader` - Parent side of the startup handshake.
///
/// # Returns
///
/// Success on READY, otherwise the failure reason and whether reading failed.
fn read_ready(reader: &mut impl BufRead) -> Result<(), (String, bool)> {
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) => Err(("child exited before READY".into(), false)),
        Ok(_) if line.trim() == READY => Ok(()),
        Ok(_) => Err((line.trim().to_string(), false)),
        Err(error) => Err((error.to_string(), true)),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::read_ready;

    #[test]
    fn readiness_requires_explicit_success() {
        assert!(read_ready(&mut Cursor::new("READY\n")).is_ok());
        assert!(read_ready(&mut Cursor::new("ERROR database\n")).is_err());
        assert!(read_ready(&mut Cursor::new("")).is_err());
    }
}
