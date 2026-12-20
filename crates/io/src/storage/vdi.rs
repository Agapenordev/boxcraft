//! Export a verified, standalone managed disk through QEMU's VDI driver.
use super::{DiskLease, Error, platform};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const GIB: u64 = 1024 * 1024 * 1024;
const MAX_EXPORT_GIB: u32 = 128;

fn absent(path: &Path) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn export(lease: &DiskLease, destination: &Path) -> Result<PathBuf, Error> {
    if !destination.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("vdi")) {
        return Err(Error::Disk("Choose a destination ending in .vdi".into()));
    }
    if lease.disk.gib > MAX_EXPORT_GIB {
        return Err(Error::Disk(format!("VDI export supports disks up to {MAX_EXPORT_GIB} GiB")));
    }
    let file_name = destination.file_name().ok_or_else(|| Error::Disk("Choose a VDI filename".into()))?;
    let parent = destination.parent().filter(|part| !part.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let parent = parent.canonicalize()?;
    let managed_root = lease.dir.parent().expect("managed disk parent").canonicalize()?;
    if parent.starts_with(managed_root) {
        return Err(Error::Disk("Export outside the private managed-disk directory".into()));
    }
    let destination = parent.join(file_name);
    if !absent(&destination)? {
        return Err(Error::Disk("The requested VDI destination already exists".into()));
    }
    // A stale PID is not positive proof of a clean shutdown. The caller
    // also checks provider state while holding this disk's exclusive lease.
    if !absent(&lease.dir.join("qemu.pid"))? {
        return Err(Error::Disk("Confirm the VM has shut down normally before exporting its disk".into()));
    }
    platform::recheck(lease)?;
    let virtual_bytes = u64::from(lease.disk.gib) * GIB;
    // Conservatively reserve the full logical disk plus conversion overhead.
    platform::free_space(&parent, virtual_bytes + GIB)?;
    let stage = tempfile::Builder::new()
        .prefix(".boxcraft-vdi-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(&parent)?;
    let image = stage.path().join("disk.vdi");
    platform::run(
        Command::new("qemu-img").args(["convert", "-f", "qcow2", "-O", "vdi"]).arg(&lease.image).arg(&image),
    )?;
    let file = platform::private_file(&image)?;
    let data: serde_json::Value =
        serde_json::from_slice(&platform::command(&["info", "--output=json", "-f", "vdi"], &image)?)?;
    if data["format"] != "vdi"
        || data["virtual-size"].as_u64() != Some(virtual_bytes)
        || data.get("backing-filename").is_some()
    {
        return Err(Error::Disk("Invalid VDI format, capacity or backing storage".into()));
    }
    platform::run(
        Command::new("qemu-img").args(["compare", "-q", "-f", "qcow2", "-F", "vdi"]).arg(&lease.image).arg(&image),
    )?;
    platform::recheck(lease)?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    file.sync_all()?;
    renameat_with(CWD, &image, CWD, &destination, RenameFlags::NOREPLACE).map_err(io::Error::from)?;
    File::open(&parent)?.sync_all()?;
    Ok(destination)
}
