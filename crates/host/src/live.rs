//! A disposable external console. Only CPU and RAM come from the definition.
use std::path::Path;
use std::process::{Child, ExitStatus};

use boxcraft_model::Definition;

pub struct LiveSession(Child);

impl LiveSession {
    pub fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        self.0.try_wait()
    }

    pub fn wait(mut self) -> std::io::Result<ExitStatus> {
        self.0.wait()
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn boot_live(config: &Definition, iso: &Path) -> Result<LiveSession, String> {
    use super::{Host, Status};
    config.validate().map_err(|err| err.to_string())?;
    match Host::probe().status {
        Status::Available { max_vcpus, .. } if usize::from(config.cpus) <= max_vcpus => {}
        Status::Available { max_vcpus, .. } => return Err(format!("KVM allows up to {max_vcpus} vCPUs")),
        Status::Unavailable { reason } => return Err(reason),
        _ => return Err("KVM is unavailable".into()),
    }
    let iso = iso.canonicalize().map_err(|err| format!("Cannot locate ISO ({err})"))?;
    if !iso.is_file() || !iso.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("iso")) {
        return Err("Choose a regular .iso file".into());
    }
    let path = iso.to_str().ok_or("The ISO path must be UTF-8")?;
    command(config, path)
        .spawn()
        .map(LiveSession)
        .map_err(|err| format!("Cannot launch qemu-system-x86_64. Check your QEMU installation ({err})."))
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn command(config: &Definition, path: &str) -> std::process::Command {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("qemu-system-x86_64");
    // QEMU parses commas in -drive even when the OS passes one argument.
    // Explicit raw + an absolute local path prevent format and URI probing.
    let media = format!("media=cdrom,readonly=on,format=raw,file={}", path.replace(',', ",,"));
    cmd.args([
        "-no-user-config",
        "-nodefaults",
        "-name",
        "BoxCraft Live",
        "-machine",
        "q35",
        "-accel",
        "kvm",
        "-cpu",
        "host",
        "-display",
        "gtk",
        "-device",
        "VGA",
        "-nic",
        "none",
        "-boot",
        "order=d",
        "-drive",
        &media,
    ])
    .arg("-smp")
    .arg(config.cpus.to_string())
    .arg("-m")
    .arg(format!("{}M", config.memory_mib))
    .stdin(Stdio::null())
    .stdout(Stdio::null());
    cmd
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn boot_live(_config: &Definition, _iso: &Path) -> Result<LiveSession, String> {
    Err("Live ISO boot currently requires Linux x86-64 and KVM".into())
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[test]
fn media_cannot_add_drive_options() {
    let cmd = command(&Definition::default(), "/tmp/live,readonly=off.iso");
    let args: Vec<_> = cmd.get_args().collect();
    let drive = args.windows(2).find(|pair| pair[0] == "-drive").unwrap();
    assert_eq!(drive[1], "media=cdrom,readonly=on,format=raw,file=/tmp/live,,readonly=off.iso");
}
