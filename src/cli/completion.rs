//! Completion subcommand.
//!
//! Generate and install shell completion scripts.

use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process,
};

use clap::{CommandFactory, ValueEnum};
use clap_complete::{generate, shells::Bash};
use nix::unistd::Uid;

use crate::{
    constants::{BASH_COMPLETION_DATA_DIR, BASH_COMPLETION_FILE_NAME, SYSTEM_BASH_COMPLETION_DIR},
    macros::green,
};

use super::{Cli, utils::exit_with_error};

/// Shell supported by completion generation.
#[derive(Clone, ValueEnum)]
pub(super) enum Shell {
    /// Bash shell.
    Bash,
}

/// Completion installation scope.
#[derive(Clone, ValueEnum)]
pub(super) enum InstallScope {
    /// Current user's completion directory.
    User,
    /// System-wide completion directory.
    System,
}

impl InstallScope {
    /// Resolve the Bash completion file for this scope.
    ///
    /// # Returns
    ///
    /// The installation path, or an error message.
    fn bash_path(self) -> Result<PathBuf, String> {
        match self {
            Self::User => {
                if let Some(dirs) = env::var_os("BASH_COMPLETION_USER_DIR") {
                    for dir in env::split_paths(&dirs) {
                        if !dir.as_os_str().is_empty() && dir.is_absolute() {
                            return Ok(dir.join("completions").join(BASH_COMPLETION_FILE_NAME));
                        }
                    }
                }
                if let Some(data_home) = env::var_os("XDG_DATA_HOME") {
                    let data_home = PathBuf::from(data_home);
                    if !data_home.as_os_str().is_empty() && data_home.is_absolute() {
                        return Ok(data_home
                            .join(BASH_COMPLETION_DATA_DIR)
                            .join(BASH_COMPLETION_FILE_NAME));
                    }
                }
                if let Some(home) = env::var_os("HOME") {
                    let home = PathBuf::from(home);
                    if !home.as_os_str().is_empty() && home.is_absolute() {
                        return Ok(home
                            .join(".local/share")
                            .join(BASH_COMPLETION_DATA_DIR)
                            .join(BASH_COMPLETION_FILE_NAME));
                    }
                }
                Err("Cannot determine an absolute Bash completion directory".to_string())
            }
            Self::System => {
                if !Uid::effective().is_root() {
                    return Err("System completion installation requires root".to_string());
                }
                Ok(Path::new(SYSTEM_BASH_COMPLETION_DIR).join(BASH_COMPLETION_FILE_NAME))
            }
        }
    }

    /// Install a Bash completion script.
    ///
    /// # Arguments
    ///
    /// * `script` - Generated Bash completion script.
    ///
    /// # Returns
    ///
    /// Success after installing the script, or an error message.
    fn install_bash(self, script: &[u8]) -> Result<(), String> {
        let path = self.bash_path()?;

        if !env::var_os("SHELL")
            .is_some_and(|shell| Path::new(&shell).file_name() == Some(OsStr::new("bash")))
        {
            return Err("Bash completion installation requires SHELL to be Bash".to_string());
        }

        let parent = path
            .parent()
            .ok_or_else(|| "Invalid completion path".to_string())?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create {}: {error}", parent.display()))?;
        let temporary = parent.join(format!(".cgm.bash.{}.tmp", process::id()));
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&temporary)
            .map_err(|error| format!("Failed to create {}: {error}", temporary.display()))?;
        let result = (|| -> io::Result<()> {
            file.write_all(script)?;
            file.sync_all()?;
            fs::rename(&temporary, &path)?;
            Ok(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(format!(
                "Failed to install completion to {}: {error}",
                path.display()
            ));
        }

        println!(
            "{}",
            green!("Installed Bash completion to {}", path.display())
        );
        println!("Start a new shell or manually source this file to enable completion.");

        Ok(())
    }
}

/// Generate or install a shell completion script.
///
/// # Arguments
///
/// * `shell` - Shell to generate completion for.
/// * `install` - Optional installation scope.
pub(super) fn run(shell: Shell, install: Option<InstallScope>) {
    let mut command = Cli::command();
    let mut script = Vec::new();
    match shell {
        Shell::Bash => generate(Bash, &mut command, "cgm", &mut script),
    }

    match install {
        Some(scope) => scope
            .install_bash(&script)
            .unwrap_or_else(|error| exit_with_error(&error)),
        None => io::stdout().write_all(&script).unwrap_or_else(|error| {
            exit_with_error(&format!("Failed to write completion: {error}"))
        }),
    }
}
