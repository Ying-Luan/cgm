//! CLI module entry, defines command line interface and subcommands
//!
//! Supports start, stop, submit, status and other subcommands.

mod cancel;
mod completion;
mod config;
mod delete;
mod hold;
mod info;
mod list;
mod log;
mod release;
mod rerun;
mod start;
mod status;
mod stop;
mod submit;
mod utils;

use clap::{ArgGroup, Parser, Subcommand};

use crate::{
    types::{GpuSelection, JobStatus, SchedulerKind},
    utils::parse_comma_separated_ids,
};

/// CLI struct
#[derive(Parser)]
#[command(
    name = "cgm",
    version,
    about = "Convenient GPU Manager",
    arg_required_else_help = true
)]
struct Cli {
    /// Subcommand
    #[command(subcommand)]
    command: Commands,
}

/// CLI subcommand enum
#[derive(Subcommand)]
enum Commands {
    /// Start daemon
    #[command(arg_required_else_help = true)]
    #[command(group(ArgGroup::new("mode").required(true).args(["user", "system"])))]
    Start {
        /// Run as the current non-root user
        #[arg(
            long,
            default_value = "false",
            help = "Run as the current non-root user"
        )]
        user: bool,
        /// Run as the system daemon (root only)
        #[arg(
            long,
            default_value = "false",
            help = "Run as the system daemon (root only)"
        )]
        system: bool,
        /// Force start. Recreates database. Used when database is corrupted
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Force start. Recreates database. Used when database is corrupted"
        )]
        force: bool,
        /// GPU list to manage, comma-separated or all for all GPUs
        #[arg(
            short,
            long,
            help = "GPU list to manage, comma-separated (e.g. 0,1,2,3) or all for all GPUs; defaults to config or all"
        )]
        gpus: Option<GpuSelection>,
        /// Scheduling interval in seconds
        #[arg(
            short,
            long,
            help = "Scheduling interval in seconds; defaults to config or 10"
        )]
        interval: Option<u32>,
        /// Maximum concurrent jobs requesting zero GPUs
        #[arg(
            long,
            help = "Maximum concurrent jobs requesting zero GPUs; 0 disables them, defaults to config or 4"
        )]
        max_cpu_jobs: Option<usize>,
        /// Scheduler strategy. Options: greedy, fifo
        #[arg(
            short,
            long,
            help = "Scheduler strategy. Options: greedy, fifo; defaults to config or greedy"
        )]
        scheduler: Option<SchedulerKind>,
        /// GPU memory threshold (%), above this value considered externally occupied
        #[arg(
            short,
            long,
            help = "GPU memory threshold (%), above this value considered externally occupied; defaults to config or 10"
        )]
        threshold: Option<u32>,
    },
    /// Stop daemon
    Stop {
        /// Terminate running tasks and wait for cleanup before stopping
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Terminate running tasks and wait for cleanup before stopping"
        )]
        force: bool,
    },
    /// Submit job
    Submit {
        /// Comma-separated GPU IDs this job may use
        #[arg(
            short = 'G',
            long,
            value_name = "ID,ID,...",
            help = "Comma-separated GPU IDs this job may use"
        )]
        allow_gpus: Option<GpuSelection>,
        /// Comma-separated prerequisite job IDs
        #[arg(
            short = 'D',
            long,
            value_name = "ID,ID,...",
            value_parser = parse_comma_separated_ids,
            help = "Comma-separated prerequisite job IDs"
        )]
        depends_on: Option<std::vec::Vec<usize>>,
        /// Detach mode. Opens less to follow log after submission
        #[arg(
            short,
            long,
            default_value = "false",
            conflicts_with = "follow",
            help = "Detach mode. Opens less to follow log after submission"
        )]
        detach: bool,
        /// Follow mode. Opens less to follow the job log after submission
        #[arg(
            short,
            long,
            default_value = "false",
            conflicts_with = "detach",
            help = "Follow mode. Opens less to follow the job log after submission"
        )]
        follow: bool,
        /// Submit the job in a held state.
        #[arg(long, default_value = "false", help = "Submit the job in a held state")]
        hold: bool,
        /// Log file path
        #[arg(short, long, help = "Log file path")]
        log: Option<String>,
        /// Optional job name
        #[arg(
            long,
            value_parser = utils::parse_job_name,
            help = "Optional job name"
        )]
        name: Option<String>,
        /// Print only the new job ID
        #[arg(
            long = "id",
            default_value = "false",
            conflicts_with_all = ["detach", "follow"], 
            help = "Print only the new job ID and return immediately"
        )]
        print_id: bool,
        /// Number of GPUs to request
        #[arg(
            short = 'g',
            long,
            help = "Number of GPUs to request; 0 requests none, defaults to config or 1"
        )]
        require_gpus: Option<usize>,
        /// Use a pseudo-terminal for task output
        #[arg(
            short,
            long,
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "true",
            help = "Use a pseudo-terminal for task output"
        )]
        tty: Option<bool>,
        /// Command to execute
        #[arg(last = true, required = true, help = "Command to execute")]
        command: Vec<String>,
    },
    /// Rerun an existing job as a new job
    Rerun {
        /// Source job ID
        #[arg(required = true, help = "Source job ID")]
        id: usize,
        /// Comma-separated GPU IDs this job may use
        #[arg(
            short = 'G',
            long,
            value_name = "ID,ID,...",
            help = "Comma-separated GPU IDs this job may use"
        )]
        allow_gpus: Option<GpuSelection>,
        /// Use current values for selected fields
        #[arg(
            short,
            long,
            value_name = "FIELDS",
            help = "Use current values for selected fields: env (e), dir (d); comma-separated"
        )]
        current: Option<rerun::CurrentFields>,
        /// Comma-separated prerequisite job IDs
        #[arg(
            short = 'D',
            long,
            value_name = "ID,ID,...",
            value_parser = parse_comma_separated_ids,
            help = "Comma-separated prerequisite job IDs"
        )]
        depends_on: Option<std::vec::Vec<usize>>,
        /// Enable detach mode. Do not open the log viewer after submission
        #[arg(
            short,
            long,
            default_value = "false",
            conflicts_with = "follow",
            help = "Enable detach mode. Do not open the log viewer after submission"
        )]
        detach: bool,
        /// Open less to follow the new job log
        #[arg(
            short,
            long,
            default_value = "false",
            conflicts_with = "detach",
            help = "Open less to follow the new job log"
        )]
        follow: bool,
        /// Create the new job in a held state.
        #[arg(
            long,
            default_value = "false",
            help = "Create the new job in a held state"
        )]
        hold: bool,
        /// Set the new job's log path
        #[arg(short, long, help = "Set the new job's log path")]
        log: Option<String>,
        /// Override the job name
        #[arg(
            long,
            value_parser = utils::parse_job_name,
            help = "Override the job name"
        )]
        name: Option<String>,
        /// Print only the new job ID
        #[arg(
            long = "id",
            default_value = "false",
            conflicts_with_all = ["detach", "follow"],
            help = "Print only the new job ID and return immediately"
        )]
        print_id: bool,
        /// Override number of GPUs
        #[arg(short = 'g', long, help = "Override number of GPUs; 0 requests none")]
        require_gpus: Option<usize>,
        /// Override pseudo-terminal use
        #[arg(
            short,
            long,
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "true",
            help = "Override pseudo-terminal use; defaults to source job"
        )]
        tty: Option<bool>,
    },
    /// Hold jobs to prevent scheduling
    Hold {
        /// Job IDs.
        #[arg(value_name = "ID", required = true, help = "Job IDs to hold")]
        ids: Vec<usize>,
    },
    /// Release held jobs
    Release {
        /// Job IDs.
        #[arg(value_name = "ID", required = true, help = "Job IDs to release")]
        ids: Vec<usize>,
    },
    /// Cancel job
    Cancel {
        /// Job IDs
        #[arg(value_name = "ID", required = true, help = "Job IDs")]
        ids: Vec<usize>,
        /// Force cancel running job
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Force cancel running job"
        )]
        force: bool,
    },
    /// Delete job
    Delete {
        /// Job IDs to delete
        #[arg(
            value_name = "ID",
            help = "Job IDs to delete",
            conflicts_with_all = ["all", "status"],
            required_unless_present_any = ["all", "status"]
        )]
        ids: Option<Vec<usize>>,
        /// Delete all terminated jobs (completed/failed/cancelled)
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Delete all terminated jobs (completed/failed/cancelled)",
            conflicts_with_all = ["ids", "status"],
        )]
        all: bool,
        /// Delete by status, comma-separated. Values: completed, failed, cancelled
        #[arg(
            short,
            long,
            value_parser = utils::parse_delete_statuses,
            help = "Delete by status, comma-separated. Values: completed, failed, cancelled",
            conflicts_with_all = ["ids", "all"]
        )]
        status: Option<std::vec::Vec<JobStatus>>,
        /// Skip deletion confirmation
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Skip deletion confirmation"
        )]
        yes: bool,
    },
    /// View status
    Status {
        /// Exit 0 if active, 1 if inactive, 2 if uncertain
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Exit 0 if active, 1 if inactive, 2 if uncertain"
        )]
        quiet: bool,
    },
    /// View job list
    List {
        /// Show all jobs without limit
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Show all jobs without limit",
            conflicts_with = "limit"
        )]
        all: bool,
        /// Maximum command length in compact output
        #[arg(
            long,
            value_name = "N",
            help = "Maximum command length in compact output; must be greater than 3",
            conflicts_with = "long_format"
        )]
        command_length: Option<usize>,
        /// Show the latest N jobs
        #[arg(
            long,
            help = "Show the latest N jobs; defaults to config or 20",
            conflicts_with = "all"
        )]
        limit: Option<usize>,
        /// Show detailed field names and full commands
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Show detailed field names and full commands"
        )]
        long_format: bool,
        /// Filter by a case-sensitive name substring
        #[arg(
            long,
            value_parser = utils::parse_name_filter,
            help = "Filter by a case-sensitive name substring"
        )]
        name: Option<String>,
    },
    /// View complete job information
    Info {
        /// Job ID
        #[arg(required = true, help = "Job ID")]
        id: usize,
        /// Show all saved environment variables and their values.
        #[arg(
            short,
            long,
            default_value = "false",
            help = "Show all saved environment variables and their values"
        )]
        env: bool,
    },
    /// View job log
    Log {
        /// Job ID
        #[arg(required = true, help = "Job ID")]
        id: usize,
    },
    /// Manage persistent configuration
    Config {
        /// Target the system-wide configuration.
        #[arg(
            long,
            default_value = "false",
            global = true,
            help = "Target the system-wide configuration"
        )]
        system: bool,
        /// Configuration operation
        #[command(subcommand)]
        command: config::ConfigCommand,
    },
    /// Generate shell completion
    Completion {
        /// Shell to generate completion for
        #[arg(required = true, help = "Shell to generate completion for")]
        shell: completion::Shell,
        /// Install completion for a user or system
        #[arg(long, help = "Install completion for user or system")]
        install: Option<completion::InstallScope>,
    },
}

/// Parse command line and execute subcommands
pub(crate) fn run() {
    let cli = Cli::parse();

    match cli.command {
        Commands::Start {
            user,
            system: _,
            force,
            gpus,
            interval,
            max_cpu_jobs,
            scheduler,
            threshold,
        } => start::run(
            user,
            force,
            gpus,
            interval,
            max_cpu_jobs,
            scheduler,
            threshold,
        ),
        Commands::Stop { force } => stop::run(force),
        Commands::Submit {
            allow_gpus,
            command,
            depends_on,
            detach,
            follow,
            hold,
            log,
            name,
            print_id,
            require_gpus,
            tty,
        } => submit::run(
            allow_gpus,
            command,
            depends_on,
            detach,
            follow,
            hold,
            log,
            name,
            print_id,
            require_gpus,
            tty,
        ),
        Commands::Rerun {
            id,
            allow_gpus,
            current,
            depends_on,
            detach,
            follow,
            hold,
            log,
            name,
            print_id,
            require_gpus,
            tty,
        } => rerun::run(
            id,
            allow_gpus,
            current,
            depends_on,
            detach,
            follow,
            hold,
            log,
            name,
            print_id,
            require_gpus,
            tty,
        ),
        Commands::Hold { ids } => hold::run(ids),
        Commands::Release { ids } => release::run(ids),
        Commands::Cancel { ids, force } => cancel::run(ids, force),
        Commands::Delete {
            ids,
            all,
            status,
            yes,
        } => delete::run(ids, all, status, yes),
        Commands::Status { quiet } => status::run(quiet),
        Commands::List {
            all,
            command_length,
            limit,
            long_format,
            name,
        } => list::run(all, command_length, limit, long_format, name),
        Commands::Info { id, env } => info::run(id, env),
        Commands::Log { id } => log::run(id),
        Commands::Config { system, command } => config::run(system, command),
        Commands::Completion { shell, install } => completion::run(shell, install),
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::{
        Cli, Commands,
        completion::{InstallScope, Shell},
        utils::MAX_JOB_NAME_LENGTH,
    };

    #[test]
    fn tty_options_preserve_explicit_values() {
        for (args, expected) in [
            (vec!["cgm", "submit", "--", "true"], None),
            (vec!["cgm", "submit", "-t", "--", "true"], Some(true)),
            (
                vec!["cgm", "submit", "--tty=false", "--", "true"],
                Some(false),
            ),
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(cli.command, Commands::Submit { tty, .. } if tty == expected));
        }
        for (args, expected) in [
            (vec!["cgm", "rerun", "1"], None),
            (vec!["cgm", "rerun", "1", "--tty"], Some(true)),
            (vec!["cgm", "rerun", "1", "--tty=false"], Some(false)),
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(cli.command, Commands::Rerun { tty, .. } if tty == expected));
        }
        assert!(Cli::try_parse_from(["cgm", "rerun", "1", "--tty=invalid"]).is_err());
    }

    #[test]
    fn job_names_are_normalized_and_validated_by_cli() {
        let cli =
            Cli::try_parse_from(["cgm", "submit", "--name", "  训练  ", "--", "true"]).unwrap();
        assert!(matches!(cli.command, Commands::Submit { name: Some(name), .. } if name == "训练"));
        let cli = Cli::try_parse_from(["cgm", "rerun", "1", "--name", "  run  "]).unwrap();
        assert!(matches!(cli.command, Commands::Rerun { name: Some(name), .. } if name == "run"));
        let cli = Cli::try_parse_from(["cgm", "list", "--name", "  train  "]).unwrap();
        assert!(matches!(cli.command, Commands::List { name: Some(name), .. } if name == "train"));
        for name in [
            "   ".to_string(),
            "a\nb".to_string(),
            "中".repeat(MAX_JOB_NAME_LENGTH + 1),
        ] {
            assert!(Cli::try_parse_from(["cgm", "submit", "--name", &name, "--", "true"]).is_err());
        }
        assert!(
            Cli::try_parse_from([
                "cgm",
                "rerun",
                "1",
                "--name",
                &"中".repeat(MAX_JOB_NAME_LENGTH)
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["cgm", "list", "--name", "  "]).is_err());
    }

    #[test]
    fn start_requires_exactly_one_mode() {
        assert!(Cli::try_parse_from(["cgm", "start"]).is_err());
        assert!(Cli::try_parse_from(["cgm", "start", "--user", "--system"]).is_err());
        assert!(Cli::try_parse_from(["cgm", "start", "--user"]).is_ok());
        assert!(Cli::try_parse_from(["cgm", "start", "--system"]).is_ok());
    }

    #[test]
    fn submit_preserves_dependency_argument() {
        let cli = Cli::try_parse_from([
            "cgm",
            "submit",
            "--allow-gpus",
            "0,2",
            "--depends-on",
            "1,2,3",
            "--require-gpus",
            "2",
            "--",
            "true",
        ])
        .unwrap();
        let Commands::Submit {
            allow_gpus,
            depends_on,
            require_gpus,
            ..
        } = cli.command
        else {
            panic!("expected submit command");
        };

        assert_eq!(
            allow_gpus,
            Some(crate::types::GpuSelection::Allowed(vec![0, 2]))
        );
        assert_eq!(depends_on, Some(vec![1, 2, 3]));
        assert_eq!(require_gpus, Some(2));
    }

    #[test]
    fn rerun_parses_current_fields() {
        let cli = Cli::try_parse_from(["cgm", "rerun", "1"]).unwrap();
        assert!(matches!(cli.command, Commands::Rerun { current: None, .. }));

        let cli = Cli::try_parse_from(["cgm", "rerun", "1", "-c", "e,d"]).unwrap();
        let Commands::Rerun { current, .. } = cli.command else {
            panic!("expected rerun command");
        };
        assert_eq!(current, Some("env,dir".parse().unwrap()));
    }

    #[test]
    fn rerun_rejects_current_without_value() {
        assert!(Cli::try_parse_from(["cgm", "rerun", "1", "--current"]).is_err());
    }

    #[test]
    fn rerun_rejects_duplicate_current_fields() {
        assert!(Cli::try_parse_from(["cgm", "rerun", "1", "-c", "env,e"]).is_err());
    }

    #[test]
    fn submit_and_rerun_detach_and_follow_conflict() {
        assert!(
            Cli::try_parse_from(["cgm", "submit", "--detach", "--follow", "--", "true"]).is_err()
        );
        assert!(Cli::try_parse_from(["cgm", "rerun", "1", "--detach", "--follow"]).is_err());
    }

    #[test]
    fn submit_and_rerun_id_output_parses_and_conflicts_with_log_modes() {
        let cli = Cli::try_parse_from(["cgm", "submit", "--id", "--", "true"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Submit { print_id: true, .. }
        ));
        let cli = Cli::try_parse_from(["cgm", "rerun", "1", "--id"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Rerun {
                id: 1,
                print_id: true,
                ..
            }
        ));

        for flag in ["--detach", "--follow"] {
            assert!(Cli::try_parse_from(["cgm", "submit", "--id", flag, "--", "true"]).is_err());
            assert!(Cli::try_parse_from(["cgm", "rerun", "1", "--id", flag]).is_err());
        }
    }

    #[test]
    fn status_parses_quiet() {
        let cli = Cli::try_parse_from(["cgm", "status", "--quiet"]).unwrap();
        assert!(matches!(cli.command, Commands::Status { quiet: true }));
    }

    #[test]
    fn list_parses_long_format_and_limit() {
        let cli = Cli::try_parse_from(["cgm", "list", "-l", "--limit", "10"]).unwrap();
        let Commands::List {
            all,
            limit,
            long_format,
            ..
        } = cli.command
        else {
            panic!("expected list command");
        };

        assert!(!all);
        assert_eq!(limit, Some(10));
        assert!(long_format);
    }

    #[test]
    fn list_command_length_conflicts_with_long_format() {
        let cli = Cli::try_parse_from(["cgm", "list", "--command-length", "4"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::List {
                command_length: Some(4),
                ..
            }
        ));
        assert!(Cli::try_parse_from(["cgm", "list", "--command-length", "16", "-l"]).is_err());
    }

    #[test]
    fn info_parses_job_id() {
        let cli = Cli::try_parse_from(["cgm", "info", "42"]).unwrap();
        assert!(matches!(cli.command, Commands::Info { id: 42, env: false }));
        let cli = Cli::try_parse_from(["cgm", "info", "42", "-e"]).unwrap();
        assert!(matches!(cli.command, Commands::Info { id: 42, env: true }));
    }

    #[test]
    fn configurable_arguments_preserve_explicit_values() {
        let cli = Cli::try_parse_from([
            "cgm",
            "start",
            "--system",
            "--interval",
            "5",
            "--max-cpu-jobs",
            "0",
            "--scheduler",
            "fifo",
        ])
        .unwrap();
        let Commands::Start {
            user,
            system,
            force,
            gpus,
            interval,
            max_cpu_jobs,
            scheduler,
            threshold,
        } = cli.command
        else {
            panic!("expected start command");
        };
        assert_eq!(user, false);
        assert_eq!(system, true);
        assert_eq!(force, false);
        assert!(gpus.is_none());
        assert_eq!(interval, Some(5));
        assert_eq!(max_cpu_jobs, Some(0));
        assert_eq!(scheduler, Some(crate::types::SchedulerKind::Fifo));
        assert!(threshold.is_none());
    }

    #[test]
    fn config_system_flag_accepts_both_positions() {
        for argv in [
            ["cgm", "config", "--system", "show"],
            ["cgm", "config", "show", "--system"],
        ] {
            let cli = Cli::try_parse_from(argv).unwrap();
            let Commands::Config { system, .. } = cli.command else {
                panic!("expected config command");
            };
            assert!(system);
        }
    }

    #[test]
    fn parses_and_validates_job_id_lists() {
        assert!(Cli::try_parse_from(["cgm", "cancel"]).is_err());
        let cli = Cli::try_parse_from(["cgm", "delete", "--all"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Delete {
                ids: None,
                all: true,
                status: None,
                yes: false
            }
        ));
        let cli = Cli::try_parse_from(["cgm", "submit", "--", "true"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Submit {
                depends_on: None,
                ..
            }
        ));
        let cli = Cli::try_parse_from(["cgm", "cancel", "1", "2", "--force"]).unwrap();
        assert!(matches!(cli.command, Commands::Cancel { ids, force: true } if ids == [1, 2]));
        let cli = Cli::try_parse_from(["cgm", "delete", "7"]).unwrap();
        assert!(matches!(cli.command, Commands::Delete { ids: Some(ids), .. } if ids == [7]));
        let cli = Cli::try_parse_from(["cgm", "rerun", "1", "--depends-on", "2,3"]).unwrap();
        assert!(
            matches!(cli.command, Commands::Rerun { depends_on: Some(ids), .. } if ids == [2, 3])
        );
        for value in ["", "1,,2", "1,x", "1,1"] {
            assert!(Cli::try_parse_from(["cgm", "cancel", value]).is_err());
            assert!(Cli::try_parse_from(["cgm", "delete", value]).is_err());
            assert!(
                Cli::try_parse_from(["cgm", "submit", "--depends-on", value, "--", "true"])
                    .is_err()
            );
            assert!(Cli::try_parse_from(["cgm", "rerun", "1", "--depends-on", value]).is_err());
        }
        let cli = Cli::try_parse_from(["cgm", "hold", "1", "2"]).unwrap();
        assert!(matches!(cli.command, Commands::Hold { ids } if ids == [1, 2]));
        let cli = Cli::try_parse_from(["cgm", "release", "1", "2"]).unwrap();
        assert!(matches!(cli.command, Commands::Release { ids } if ids == [1, 2]));
        assert!(Cli::try_parse_from(["cgm", "delete", "1,2", "--all"]).is_err());
        assert!(Cli::try_parse_from(["cgm", "delete", "1,2", "--status", "failed"]).is_err());
    }

    #[test]
    fn parses_and_validates_delete_statuses() {
        let cli = Cli::try_parse_from(["cgm", "delete", "--status", "completed, failed"]).unwrap();
        assert!(
            matches!(cli.command, Commands::Delete { status: Some(statuses), .. } if statuses == [crate::types::JobStatus::Completed, crate::types::JobStatus::Failed])
        );
        for value in ["", "failed,,completed", "failed,invalid", "failed, failed"] {
            assert!(Cli::try_parse_from(["cgm", "delete", "--status", value]).is_err());
        }
        assert!(Cli::try_parse_from(["cgm", "delete", "--status", "failed", "--all"]).is_err());
    }

    #[test]
    fn parses_completion_arguments() {
        let cli = Cli::try_parse_from(["cgm", "completion", "bash"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Completion {
                shell: Shell::Bash,
                install: None
            }
        ));
        let cli = Cli::try_parse_from(["cgm", "completion", "bash", "--install", "user"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Completion {
                shell: Shell::Bash,
                install: Some(InstallScope::User),
            }
        ));
        let cli =
            Cli::try_parse_from(["cgm", "completion", "bash", "--install", "system"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Completion {
                shell: Shell::Bash,
                install: Some(InstallScope::System),
            }
        ));
        for args in [
            vec!["cgm", "completion"],
            vec!["cgm", "completion", "zsh"],
            vec!["cgm", "completion", "bash", "--install"],
            vec!["cgm", "completion", "bash", "--install", "invalid"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
    }
}
