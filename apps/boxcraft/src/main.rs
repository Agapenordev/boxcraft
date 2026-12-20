#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use boxcraft_engine::Manager;
use boxcraft_ui_egui::Desktop;
use clap::Parser;
use craft_behavior::placement::Defaults;
use craft_ui::shell::app::{AppSpec, run};
use std::path::PathBuf;

// eframe sets the running macOS Dock icon from AppSpec, independently of the bundle icon.
#[cfg(target_os = "macos")]
const APP_ICON: &[u8] = include_bytes!("../../../assets/boxcraft-icon-macos.png");
#[cfg(not(target_os = "macos"))]
const APP_ICON: &[u8] = include_bytes!("../../../assets/boxcraft-icon.png");

#[derive(Parser)]
#[command(version, about = "BoxCraft virtual machine manager")]
struct Args {
    /// Open an alternate machine library.
    #[arg(long)]
    library: Option<PathBuf>,
    /// Start guided setup from this local ISO. Never starts a VM automatically.
    #[arg(long)]
    iso: Option<PathBuf>,
    /// Preview an OVF or OVA descriptor without importing it.
    #[arg(long, conflicts_with = "iso")]
    inspect: Option<PathBuf>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let manager = Manager::open(args.library)?;
    let spec =
        AppSpec::new("ai.storyteller.boxcraft", "BoxCraft", Defaults::new([1000., 700.], [790., 520.])).icon(APP_ICON);
    run(spec, move |ctx| {
        let mut desktop = Desktop::new(ctx, manager, args.iso);
        if let Some(path) = args.inspect {
            desktop.preview_appliance(path);
        }
        desktop
    })?;
    Ok(())
}
