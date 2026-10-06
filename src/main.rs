//! Chess engine binary entry point.

mod cli;
#[cfg(feature = "instrumentation")]
mod instrumentation;

use std::process::ExitCode;

use clap::Parser;
use cli::Cli;

fn main() -> ExitCode {
    #[cfg(feature = "instrumentation")]
    instrumentation::init_tracing();
    #[cfg(not(feature = "instrumentation"))]
    env_logger::init();

    let result = Cli::parse().run();

    #[cfg(feature = "instrumentation")]
    instrumentation::print_timing_statistics();

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
