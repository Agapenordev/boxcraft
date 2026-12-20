//! Standalone SSH subsystem; authentication and networking belong to OpenSSH.
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about = "Serve one authenticated BoxCraft request over stdio")]
struct Args {
    /// Inventory file, defaulting to the server account's library.
    #[arg(long)]
    library: Option<PathBuf>,
    /// Allow supported disk start and power operations. Defaults to read-only.
    #[arg(long)]
    allow_power: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    boxcraft_provider::serve(args.library, args.allow_power)
}
