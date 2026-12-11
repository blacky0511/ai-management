mod attachments;
mod autopilot;
mod blueprint;
mod channels;
mod cli;
mod core;
mod council;
mod diff_guardrail;
mod errors;
mod evolve;
mod guide;
mod isolation;
mod limits;
mod memory;
mod merge;
mod metrics;
mod model_feedback;
mod probe;
mod project_admin;
mod providers;
mod receipt;
mod recovery;
mod reinject;
mod review;
mod routines;
mod routing;
mod server;
mod weakening;
mod worker;

use clap::Parser;

fn main() {
    let cli = cli::Cli::parse();
    match cli::run(cli) {
        Ok(0) => {}
        Ok(exit_code) => std::process::exit(exit_code),
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
    }
}
