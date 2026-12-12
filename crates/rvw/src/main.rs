mod control;
mod daemon;
mod data;
mod log;

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand};

/// Review Master
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Stop the local daemon if it is running.
    Stop,
    /// Run the local daemon in the foreground.
    Serve {
        // The launching command owns the startup lock until this process is ready.
        #[arg(long, hide = true)]
        detached: bool,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Command::Stop) => daemon::stop().await,
        Some(Command::Serve { detached }) => daemon::serve(detached).await,
        None => {
            daemon::ensure_running().await?;
            Cli::command().print_help()?;
            Ok(())
        }
    }
}
