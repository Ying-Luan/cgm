//! Status subcommand
//!
//! Call monitor module to display GPU status.

use std::process::exit;

use crate::{client, hardware::get_gpu_info, monitor::show_status, runtime::socket};

use super::utils::exit_with_error;

/// View GPU status
///
/// # Arguments
///
/// * `quiet` - Exit 0 if active, 1 if inactive, 2 if uncertain
pub(super) fn run(quiet: bool) {
    if quiet {
        let code = match socket::bind() {
            Ok(_) => 1,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => 0,
            Err(_) => 2,
        };
        exit(code);
    }

    let (gpus_status, daemon) = match client::query_gpu_status() {
        Ok(result) => result,
        Err(_) if !socket::occupied() => exit_with_error("Daemon is not running"),
        Err(error) => exit_with_error(&error),
    };
    let gpu_infos = get_gpu_info();

    show_status(&daemon, &gpus_status, &gpu_infos);
}
