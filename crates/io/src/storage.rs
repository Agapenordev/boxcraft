//! A new private directory is published before committing its inventory entry.
//! A retained spec.json permits recovery after a failed final inventory write.
use super::Error;
use boxcraft_model::{Disk, Library, Machine, MachineId};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotAction {
    Create,
    Restore,
    Delete,
}

#[derive(Debug)]
pub struct DiskLease {
    pub dir: PathBuf,
    pub image: PathBuf,
    pub efi: Option<(PathBuf, PathBuf)>,
    pub disk: Disk,
    _lock: crate::Locked,
    snapshots: Vec<String>,
}

impl DiskLease {
    pub fn snapshots(&self) -> Result<Vec<String>, Error> {
        if self.efi.is_some() {
            return Err(Error::Disk(
                "Snapshots currently require BIOS. EFI variables cannot be rolled back independently.".into(),
            ));
        }
        Ok(self.snapshots.clone())
    }

    pub fn snapshot(self, name: &str, action: SnapshotAction) -> Result<(), Error> {
        platform::snapshot(&self, name, action)
    }
}

fn validate_name(name: &str) -> Result<(), Error> {
    if name.len() > 64
        || !name.starts_with(|c: char| c.is_ascii_alphabetic())
        || name.ends_with(' ')
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b" ._-".contains(&c))
    {
        return Err(Error::Disk(
            "Use 1–64 ASCII letters, digits, dots, spaces, underscores or dashes. Start with a letter and end without a space.".into()
        ));
    }
    Ok(())
}

pub use platform::{allocate, copy_disk, directory, lease};

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
mod platform {
    use super::{DiskLease, Error, Library, Machine, MachineId, Path, PathBuf, SnapshotAction, validate_name};
    fn unsupported<T>() -> Result<T, Error> {
        Err(Error::Disk("Managed disks require a Linux x86-64 host".into()))
    }
    pub fn allocate(_: &Path, _: &Library, _: &Library, _: MachineId) -> Result<(), Error> {
        unsupported()
    }
    pub fn copy_disk(_: &Path, _: &Library, _: &Library, _: MachineId, _: &DiskLease) -> Result<(), Error> {
        unsupported()
    }
    pub fn directory(_: &Path, _: MachineId) -> Result<PathBuf, Error> {
        unsupported()
    }
    pub fn lease(_: &Path, _: &Machine) -> Result<DiskLease, Error> {
        unsupported()
    }
    pub(super) fn snapshot(_: &DiskLease, name: &str, _: SnapshotAction) -> Result<(), Error> {
        validate_name(name)?;
        unsupported()
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod platform {
    use super::{Disk, DiskLease, Error, Library, Machine, MachineId, Path, PathBuf, SnapshotAction, validate_name};
    use boxcraft_model::Firmware;
    use rustix::fs::{CWD, RenameFlags, renameat_with, statvfs};
    use serde::{Deserialize, Serialize};
    use std::fs::{self, DirBuilder, File};
    use std::io::{Read, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    use std::process::{Command, Stdio};

    const GIB: u64 = 1024 * 1024 * 1024;
    const MAX_SNAPSHOTS: usize = 128;
    const IMAGE: &str = "disk.qcow2";
    const SPEC: &str = "spec.json";
    const VARS: &str = "vars.fd";
    const PAIRS: [(&str, &str); 3] = [
        ("/usr/share/edk2/ovmf/OVMF_CODE.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd"),
        ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
        ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
    ];

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Spec {
        version: u32,
        machine: MachineId,
        disk: Disk,
        code: Option<String>,
    }

    pub fn directory(path: &Path, id: MachineId) -> Result<PathBuf, Error> {
        let mut root = std::path::absolute(path)?.into_os_string();
        root.push(".machines");
        let dir = PathBuf::from(root).join(id.to_string());
        for part in [dir.parent().expect("parent"), &dir] {
            match fs::symlink_metadata(part) {
                Ok(md) if md.is_dir() && md.mode() & 0o077 == 0 && md.uid() == rustix::process::geteuid().as_raw() => {}
                Ok(_) => {
                    return Err(Error::Disk(format!(
                        "Expected a private directory owned by you at {}",
                        part.display()
                    )));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(dir)
    }

    fn private_file(path: &Path) -> Result<File, Error> {
        let md = fs::symlink_metadata(path)?;
        if !md.is_file() || md.nlink() != 1 || md.uid() != rustix::process::geteuid().as_raw() {
            return Err(Error::Disk(format!("Expected a private regular file at {}", path.display())));
        }
        Ok(File::open(path)?)
    }

    fn command(args: &[&str], image: &Path) -> Result<Vec<u8>, Error> {
        run(Command::new("qemu-img").args(args).arg(image))
    }

    fn run(cmd: &mut Command) -> Result<Vec<u8>, Error> {
        let out = cmd.stdin(Stdio::null()).output().map_err(|e| Error::Disk(format!("Cannot start qemu-img ({e})")))?;
        if !out.status.success() {
            let detail = String::from_utf8_lossy(&out.stderr);
            return Err(Error::Disk(format!(
                "Disk busy or unavailable. {}",
                detail.trim().chars().take(400).collect::<String>()
            )));
        }
        Ok(out.stdout)
    }

    fn inspect(image: &Path, disk: &Disk) -> Result<Vec<String>, Error> {
        // Reject non-standalone images before asking a provider to parse or follow references.
        let mut header = [0; 104];
        private_file(image)?.read_exact(&mut header)?;
        let count = u32::from_be_bytes(header[60..64].try_into().expect("snapshot count"));
        if count as usize > MAX_SNAPSHOTS
            || &header[..8] != b"QFI\xfb\x00\x00\x00\x03"
            || header[8..20] != [0; 12]
            || header[72..80] != [0; 8]
        {
            return Err(Error::Disk(
                "Expected a clean standalone QCOW2 v3 image without backing or external data files".into(),
            ));
        }
        // Never pass -U. The provider must reject an active writer even if BoxCraft exited.
        let output = command(&["info", "--output=json", "-f", "qcow2"], image)?;
        let data: serde_json::Value = serde_json::from_slice(&output)?;
        if data["virtual-size"].as_u64() != Some(u64::from(disk.gib) * GIB)
            || data.get("backing-filename").is_some()
            || data["format-specific"]["data"]["corrupt"] == true
        {
            return Err(Error::Disk("Unexpected virtual disk size, backing file or corruption flag".into()));
        }
        let mut snapshots = Vec::new();
        for row in data["snapshots"].as_array().into_iter().flatten() {
            let name = row["name"].as_str().unwrap_or_default();
            validate_name(name)?;
            if row["vm-state-size"].as_u64() != Some(0)
                || snapshots.len() >= MAX_SNAPSHOTS
                || snapshots.iter().any(|s| s == name)
            {
                return Err(Error::Disk("Unexpected snapshot metadata".into()));
            }
            snapshots.push(name.to_owned());
        }
        if snapshots.len() != count as usize {
            return Err(Error::Disk("Unexpected snapshot count".into()));
        }
        Ok(snapshots)
    }

    fn free_space(root: &Path, required: u64) -> Result<(), Error> {
        let stat = statvfs(root).map_err(std::io::Error::from)?;
        if stat.f_bavail.saturating_mul(stat.f_frsize) < required {
            return Err(Error::Disk(format!(
                "Free at least {} MiB on the library filesystem before this operation",
                required.div_ceil(1024 * 1024)
            )));
        }
        Ok(())
    }

    pub fn allocate(path: &Path, previous: &Library, next: &Library, id: MachineId) -> Result<(), Error> {
        publish(path, previous, next, id, None)
    }

    pub fn copy_disk(
        path: &Path,
        previous: &Library,
        next: &Library,
        id: MachineId,
        source: &DiskLease,
    ) -> Result<(), Error> {
        publish(path, previous, next, id, Some(source))
    }

    fn make_image(parent: &Path, image: &Path, disk: &Disk, source: Option<&DiskLease>) -> Result<(), Error> {
        let mut cmd = Command::new("qemu-img");
        if let Some(source) = source {
            let size: serde_json::Value = serde_json::from_slice(&command(
                &["measure", "--output=json", "-f", "qcow2", "-O", "qcow2"],
                &source.image,
            )?)?;
            let required =
                size["required"].as_u64().ok_or_else(|| Error::Disk("Cannot measure the source disk".into()))?;
            free_space(parent, required.saturating_add(GIB))?;
            run(cmd.args(["convert", "-f", "qcow2", "-O", "qcow2"]).arg(&source.image).arg(image))?;
            // Check actual guest-visible sectors, not allocation or host metadata.
            run(Command::new("qemu-img")
                .args(["compare", "-q", "-f", "qcow2", "-F", "qcow2"])
                .arg(&source.image)
                .arg(image))?;
        } else {
            free_space(parent, GIB)?;
            run(cmd.args(["create", "-q", "-f", "qcow2"]).arg(image).arg(format!("{}G", disk.gib)))?;
        }
        let file = private_file(image)?;
        file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        file.sync_all()?;
        if !inspect(image, disk)?.is_empty() {
            return Err(Error::Disk("Unexpected snapshots on the new disk".into()));
        }
        Ok(())
    }

    fn publish(
        path: &Path,
        previous: &Library,
        next: &Library,
        id: MachineId,
        source: Option<&DiskLease>,
    ) -> Result<(), Error> {
        let disk = next
            .machines
            .iter()
            .find(|m| m.id == id)
            .and_then(|m| m.disk.clone())
            .ok_or_else(|| Error::Disk("Missing disk".into()))?;
        let dir = directory(path, id)?;
        let parent = dir.parent().expect("parent");
        let pair = if let Some(source) = source {
            source.efi.clone()
        } else if disk.firmware == Firmware::Uefi {
            let (code, vars) = PAIRS
                .into_iter()
                .find(|(code, vars)| Path::new(code).is_file() && Path::new(vars).is_file())
                .ok_or_else(|| {
                    Error::Disk(
                        "Install a matching raw OVMF_CODE and OVMF_VARS firmware pair for persistent UEFI".into(),
                    )
                })?;
            Some((PathBuf::from(code), PathBuf::from(vars)))
        } else {
            None
        };
        crate::save_prepared(path, previous, next, || {
            if dir.try_exists()? {
                return Err(Error::Disk(format!(
                    "Existing disk files at {}. Recover the pending allocation before retrying.",
                    dir.display()
                )));
            }
            if !parent.try_exists()? {
                DirBuilder::new().mode(0o700).create(parent)?;
            }
            let stage = tempfile::Builder::new()
                .prefix("allocating-")
                .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
                .tempdir_in(parent)?;
            let image = stage.path().join(IMAGE);
            make_image(parent, &image, &disk, source)?;
            if let Some((_, template)) = &pair {
                let mut vars =
                    File::options().create_new(true).write(true).mode(0o600).open(stage.path().join(VARS))?;
                std::io::copy(&mut File::open(template)?, &mut vars)?;
                vars.sync_all()?;
            }
            let spec =
                Spec { version: 1, machine: id, disk, code: pair.map(|(code, _)| code.to_string_lossy().into_owned()) };
            let mut file = File::options().create_new(true).write(true).mode(0o600).open(stage.path().join(SPEC))?;
            file.write_all(&serde_json::to_vec_pretty(&spec)?)?;
            file.sync_all()?;
            File::open(stage.path())?.sync_all()?;
            renameat_with(CWD, stage.path(), CWD, &dir, RenameFlags::NOREPLACE).map_err(std::io::Error::from)?;
            let _ = stage.keep();
            File::open(parent)?.sync_all()?;
            Ok(())
        })
    }

    pub fn lease(path: &Path, machine: &Machine) -> Result<DiskLease, Error> {
        let dir = directory(path, machine.id)?;
        let image = dir.join(IMAGE);
        let lock = private_file(&dir.join(SPEC))?;
        let lock = crate::Locked::try_new(lock).map_err(|e| {
            if e.kind() == std::io::ErrorKind::WouldBlock {
                Error::Disk("This disk is already in use".into())
            } else {
                Error::File(e)
            }
        })?;
        if lock.0.metadata()?.len() > 4096 {
            return Err(Error::Disk("Oversized disk metadata".into()));
        }
        let spec: Spec = serde_json::from_reader(&lock.0)?;
        if spec.version != 1
            || spec.machine != machine.id
            || machine.disk.as_ref().is_some_and(|disk| disk != &spec.disk)
        {
            return Err(Error::Disk("Disk identity does not match the library".into()));
        }
        let mut expected = machine.clone();
        expected.disk = Some(spec.disk.clone());
        expected.validate_disk()?;
        let efi = match (spec.disk.firmware, spec.code) {
            (Firmware::Bios, None) => None,
            (Firmware::Uefi, Some(code)) => {
                let vars = dir.join(VARS);
                let (_, template) =
                    PAIRS
                        .into_iter()
                        .find(|(known, _)| *known == code && Path::new(known).is_file())
                        .ok_or_else(|| Error::Disk("Missing original OVMF code and variables template".into()))?;
                if private_file(&vars)?.metadata()?.len() != fs::metadata(template)?.len() {
                    return Err(Error::Disk("Incorrect UEFI variable storage size".into()));
                }
                Some((code.into(), vars))
            }
            _ => return Err(Error::Disk("Disk and firmware mismatch".into())),
        };
        let snapshots = inspect(&image, &spec.disk)?;
        Ok(DiskLease { dir, image, disk: spec.disk, efi, _lock: lock, snapshots })
    }

    pub(super) fn snapshot(lease: &DiskLease, name: &str, action: SnapshotAction) -> Result<(), Error> {
        validate_name(name)?;
        let names = lease.snapshots()?;
        let exists = names.iter().any(|n| n == name);
        let flag = match action {
            SnapshotAction::Create if exists => {
                return Err(Error::Disk("A snapshot with this name already exists".into()));
            }
            SnapshotAction::Create => {
                if names.len() >= MAX_SNAPSHOTS {
                    return Err(Error::Disk("Snapshot limit reached".into()));
                }
                free_space(&lease.dir, GIB)?;
                "-c"
            }
            _ if !exists => return Err(Error::Disk("Snapshot not found".into())),
            SnapshotAction::Restore => "-a",
            SnapshotAction::Delete => "-d",
        };
        command(&["snapshot", "-f", "qcow2", flag, name], &lease.image)?;
        private_file(&lease.image)?.sync_all()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::validate_name;

    #[test]
    fn names_cannot_be_snapshot_numbers_or_option_flags() {
        for value in ["", " ", "1", "-a", "a/b", "lab\n", "hello ", "x:port", "á", "&", "..", &"a".repeat(65)] {
            assert!(validate_name(value).is_err(), "{value:?}");
        }
        assert!(validate_name("Before update 2.0-final_2").is_ok());
        assert!(validate_name(&"a".repeat(64)).is_ok());
    }
}
