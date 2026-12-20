//! Export a verified, standalone managed disk through QEMU's image drivers.
use super::{DiskExport, DiskLease, Error, platform};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const GIB: u64 = 1024 * 1024 * 1024;
const MAX_EXPORT_GIB: u32 = 128;

#[derive(Clone, Copy)]
enum Format {
    Vdi,
    Vhd,
    Vmdk,
}

impl Format {
    fn from_destination(path: &Path) -> Result<Self, Error> {
        match path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("vdi") => Ok(Self::Vdi),
            Some("vhd") => Ok(Self::Vhd),
            Some("vmdk") => Ok(Self::Vmdk),
            _ => Err(Error::Disk("Choose a destination ending in .vdi, .vhd, or .vmdk".into())),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Vdi => "vdi",
            Self::Vhd => "vhd",
            Self::Vmdk => "vmdk",
        }
    }

    fn driver(self) -> &'static str {
        if matches!(self, Self::Vhd) { "vpc" } else { self.label() }
    }

    fn options(self) -> Option<&'static str> {
        match self {
            Self::Vdi => None,
            // Preserve the logical capacity instead of rounding to CHS geometry.
            Self::Vhd => Some("subformat=dynamic,force_size=on"),
            // Use an embedded descriptor and a single extent, never split files.
            Self::Vmdk => Some("subformat=monolithicSparse"),
        }
    }
}

fn absent(path: &Path) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn export(lease: &DiskLease, destination: &Path) -> Result<DiskExport, Error> {
    let format = Format::from_destination(destination)?;
    if lease.disk.gib > MAX_EXPORT_GIB {
        return Err(Error::Disk(format!("Disk export supports disks up to {MAX_EXPORT_GIB} GiB")));
    }
    let file_name = destination.file_name().ok_or_else(|| Error::Disk("Choose an export filename".into()))?;
    // QEMU writes the VMDK basename into an embedded text descriptor. Do
    // not let names add syntax, escapes, or extra lines to that descriptor.
    if matches!(format, Format::Vmdk)
        && !file_name
            .to_str()
            .is_some_and(|name| name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b" ._-".contains(&byte)))
    {
        return Err(Error::Disk("Use letters, digits, spaces, dots, dashes or underscores in a VMDK filename".into()));
    }
    let parent = destination.parent().filter(|part| !part.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let parent = parent.canonicalize()?;
    let managed_root = lease.dir.parent().expect("managed disk parent").canonicalize()?;
    if parent.starts_with(managed_root) {
        return Err(Error::Disk("Export outside the private managed-disk directory".into()));
    }
    let destination = parent.join(file_name);
    if !absent(&destination)? {
        return Err(Error::Disk("The requested disk export destination already exists".into()));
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
        .prefix(".boxcraft-export-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(&parent)?;
    // Keep the exact final basename in the staged container's descriptor.
    let image = stage.path().join(file_name);
    let driver = format.driver();
    let mut convert = Command::new("qemu-img");
    convert.args(["convert", "-f", "qcow2", "-O", driver]);
    if let Some(options) = format.options() {
        convert.args(["-o", options]);
    }
    platform::run(convert.arg(&lease.image).arg(&image))?;
    let file = platform::private_file(&image)?;
    let data: serde_json::Value =
        serde_json::from_slice(&platform::command(&["info", "--output=json", "-f", driver], &image)?)?;
    if data["format"] != driver
        || data["virtual-size"].as_u64() != Some(virtual_bytes)
        || data.get("backing-filename").is_some()
        || fs::read_dir(stage.path())?.count() != 1
    {
        return Err(Error::Disk("Invalid export format, capacity, or external extent".into()));
    }
    platform::run(
        Command::new("qemu-img").args(["compare", "-q", "-f", "qcow2", "-F", driver]).arg(&lease.image).arg(&image),
    )?;
    platform::recheck(lease)?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    file.sync_all()?;
    renameat_with(CWD, &image, CWD, &destination, RenameFlags::NOREPLACE).map_err(io::Error::from)?;
    File::open(&parent)?.sync_all()?;
    Ok(DiskExport { image: destination, format: format.label() })
}
