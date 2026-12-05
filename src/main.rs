//! Program entry point
//!
//! Parse command line arguments

#![warn(missing_docs)]
#![warn(clippy::missing_docs_in_private_items)]

cfg_select! {
    target_os = "linux" => {
        mod cli;
        mod client;
        mod config;
        mod constants;
        mod daemon;
        mod db;
        mod hardware;
        mod macros;
        mod monitor;
        mod os;
        mod runtime;
        mod types;
        mod utils;

        use crate::cli::run;

        /// Parse command line and execute subcommands
        fn main() {
            run();
        }
    }
    _ => {
        compile_error!("CGM only supports Linux.");

        /// Reject unsupported platforms at compile time.
        fn main() {}
    }
}
