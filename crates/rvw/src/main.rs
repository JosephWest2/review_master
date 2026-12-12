mod daemon;
mod data;

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand, error::ErrorKind};

/// Review Master
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the local daemon in the foreground.
    Serve {
        // The launching command owns the startup lock until this process is ready.
        #[arg(long, hide = true)]
        detached: bool,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    // Clap normally exits on help and version. Both should start the daemon too.
    let command = match Cli::try_parse() {
        Ok(cli) => cli.command,
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            daemon::ensure_running().await?;
            e.exit()
        }
        Err(e) => e.exit(),
    };
    match command {
        Some(Command::Serve { detached }) => daemon::serve(detached).await,
        None => {
            daemon::ensure_running().await?;
            Cli::command().print_help()?;
            Ok(())
        }
    }
}
