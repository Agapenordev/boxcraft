//! JSON on stdout, diagnostics on stderr.
mod rpc;

use boxcraft_engine::{
    Architecture, Definition, Firmware, Host, MachineId, Manager, Network, check_vm_creation, inspect, plan_install,
};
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
    /// Boot a disposable ISO with the host provider (no disks or network). Wait for exit.
    Live {
        id: MachineId,
        iso: PathBuf,
        #[arg(long)]
        usb: Option<String>,
        #[arg(long)]
        gpu: Option<String>,
    },
    /// List Linux USB and display devices and reasons for blocked assignments.
    Devices,
    /// List pinned images without contacting the network.
    Catalog,
    /// Download or verify catalog media without booting it.
    Download { id: String, directory: PathBuf },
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
    /// native, x86, x86_64 or aarch64
    #[arg(long)]
    architecture: Option<Architecture>,
    /// auto, bios or uefi
    #[arg(long)]
    firmware: Option<Firmware>,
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
            firmware: self.firmware.unwrap_or(current.firmware),
            architecture: self.architecture.unwrap_or(current.architecture),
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
        Command::Catalog => json!(boxcraft_engine::catalog::IMAGES),
        Command::Download { id, directory } => {
            json!({"iso":boxcraft_engine::catalog::download(&id,&directory,&mut |_,_,_|true).map_err(|e|e.to_string())?})
        }
        Command::Devices => json!(boxcraft_engine::devices()),
        Command::Live { id, iso, usb, gpu } => {
            let manager = open()?;
            let cfg = &manager.get(id)?.config;
            let status =
                boxcraft_engine::boot_with_devices(cfg, &iso, &boxcraft_engine::Passthrough { usb, gpu })?.wait()?;
            if !status.success() {
                return Err(format!("Console exited with {status}").into());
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
