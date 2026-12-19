//! JSON on stdout, diagnostics on stderr.
mod rpc;

use boxcraft_engine::{Definition, Host, MachineId, Manager, Network, check_vm_creation, inspect, plan_install};
use clap::{Args, Parser, Subcommand};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about = "Manage BoxCraft definitions and inspect the host")]
struct Cli {
    /// Inventory file. Defaults to the per-user BoxCraft data directory.
    #[arg(long, global = true)]
    library: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Report the native virtualization backend and its availability.
    Host,
    /// Create and immediately release an empty VM. No guest code is run.
    Check,
    /// Suggest editable hardware and guest settings from a local ISO.
    Plan { iso: PathBuf },
    /// Preview an OVF or the first descriptor of an OVA without extraction.
    Inspect { path: PathBuf },
    /// Boot a disposable ISO in QEMU with KVM (no disks or network). Wait for exit.
    Live { id: MachineId, iso: PathBuf },
    /// List machine definitions.
    List,
    /// Save a definition without allocating any disks.
    Create {
        name: String,
        /// Start with the hardware and OS suggested for this installer.
        #[arg(long)]
        iso: Option<PathBuf>,
        #[command(flatten)]
        options: Options,
    },
    /// Change only the supplied fields of a definition.
    Edit {
        id: MachineId,
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Forget a definition by UUID. Never deletes media.
    Remove { id: MachineId },
    /// Serve read-only, line-delimited JSON-RPC on stdin and stdout.
    Rpc,
}

#[derive(Args)]
struct Options {
    #[arg(long)]
    guest: Option<String>,
    #[arg(long)]
    cpus: Option<u16>,
    #[arg(long)]
    memory_mib: Option<u32>,
    #[arg(long)]
    disk_gib: Option<u32>,
    /// disconnected, nat, host-only or bridged
    #[arg(long)]
    network: Option<Network>,
}

impl Options {
    fn apply(self, current: Definition, name: Option<String>) -> Definition {
        Definition {
            name: name.unwrap_or(current.name),
            guest: self.guest.unwrap_or(current.guest),
            cpus: self.cpus.unwrap_or(current.cpus),
            memory_mib: self.memory_mib.unwrap_or(current.memory_mib),
            disk_gib: self.disk_gib.unwrap_or(current.disk_gib),
            network: self.network.unwrap_or(current.network),
        }
    }
}

fn run(cli: Cli) -> Result<Option<Value>, Box<dyn std::error::Error>> {
    let open = || Manager::open(cli.library);
    let value = match cli.command {
        Command::Host => json!(Host::probe()),
        Command::Check => {
            check_vm_creation()?;
            json!({"empty_vm_created_and_released": true})
        }
        Command::Plan { iso } => json!(plan_install(&iso)?),
        Command::Inspect { path } => json!(inspect(&path)?),
        Command::Live { id, iso } => {
            let status = open()?.boot_live(id, &iso)?.wait()?;
            if !status.success() {
                return Err(format!("QEMU exited with {status}").into());
            }
            json!({"live_session": "ended"})
        }
        Command::List => json!(open()?.machines()),
        Command::Create { name, iso, options } => {
            let mut manager = open()?;
            let defaults = iso.as_deref().map(plan_install).transpose()?.map(|plan| plan.config).unwrap_or_default();
            let id = manager.create(options.apply(defaults, Some(name)))?;
            json!(manager.get(id)?)
        }
        Command::Edit { id, name, options } => {
            let mut manager = open()?;
            let config = manager.get(id)?.config.clone();
            manager.update(id, options.apply(config, name))?;
            json!(manager.get(id)?)
        }
        Command::Remove { id } => {
            open()?.remove(id)?;
            json!({"removed": id})
        }
        Command::Rpc => {
            rpc::serve(open()?)?;
            return Ok(None);
        }
    };
    Ok(Some(value))
}

fn main() -> std::process::ExitCode {
    match run(Cli::parse()) {
        Ok(value) => {
            if let Some(value) = value {
                println!("{value}");
            }
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("boxcraft-cli: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
