use boxcraft_engine::{Architecture, Definition, Disk, Firmware, MachineId, Manager};
use std::fs;

#[test]
fn v1_records_migrate_only_on_successful_mutation() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("old.json");
    let old = r#"{"version":1,"library":{"machines":[{"id":"65bc9389-4bac-427e-a76d-d568e72a105e","config":{"name":"Legacy","guest":"Linux","cpus":1,"memory_mib":2048,"disk_gib":30,"network":"disconnected"}}]}}"#;
    fs::write(&path, old).unwrap();
    let mut manager = Manager::open(Some(path.clone())).unwrap();
    let machine = manager.machines()[0].clone();
    assert!(machine.disk.is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), old);
    manager.update(machine.id, machine.config.clone()).unwrap();
    assert!(fs::read_to_string(&path).unwrap().contains("\"version\": 2"));
    manager.reload().unwrap();
    assert_eq!(manager.machines(), &[machine]);
}

#[test]
fn disk_size_and_boot_profile_cannot_drift() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("lab.json");
    let mut manager = Manager::open(Some(path)).unwrap();
    let id = manager
        .create(Definition {
            name: "lab".into(),
            architecture: Architecture::X86_64,
            firmware: Firmware::Bios,
            ..Default::default()
        })
        .unwrap();
    let disk = Disk { id: MachineId::new_v4(), gib: 30, firmware: Firmware::Bios, architecture: Architecture::X86_64 };
    let mut m = manager.get(id).unwrap().clone();
    m.disk = Some(disk);
    assert!(m.validate_disk().is_ok());
    m.config.disk_gib = 31;
    assert!(m.validate_disk().is_err());
    m.config.disk_gib = 30;
    m.config.architecture = Architecture::X86;
    assert!(m.validate_disk().is_err());
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires qemu-img and qemu-io"]
fn disk_roundtrip_snapshot_and_exclusive_access() {
    use boxcraft_engine::SnapshotAction::*;
    use std::process::Command;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("machines,lab.json");
    let mut owner = Manager::open(Some(path.clone())).unwrap();
    let id = owner.create(Definition { name: "sample".into(), disk_gib: 1, ..Default::default() }).unwrap();
    let old = fs::read(&path).unwrap();
    let disk = owner.allocate_disk(id).unwrap();
    assert!(owner.allocate_disk(id).is_err());
    let mut peer = Manager::open(Some(path.clone())).unwrap();
    let lease = owner.lease(id).unwrap();
    assert!(peer.lease(id).is_err());
    assert!(peer.remove(id).is_err());
    assert!(peer.snapshot(id, "busy", Create).is_err());
    let image = lease.image.clone();
    drop(lease);
    let run = |operation: &str| {
        let result = Command::new("qemu-io").args(["-f", "qcow2", "-c", operation]).arg(&image).output().unwrap();
        assert!(result.status.success(), "{result:?}");
    };
    run("write -P 0x55 0 512");
    owner.snapshot(id, "Before", Create).unwrap();
    assert!(owner.snapshot(id, "Before", Create).is_err());
    assert_eq!(owner.snapshots(id).unwrap(), vec!["Before"]);
    run("write -P 0xaa 0 512");
    owner.snapshot(id, "Before", Restore).unwrap();
    run("read -P 0x55 0 512");
    owner.snapshot(id, "Before", Delete).unwrap();
    assert!(owner.snapshots(id).unwrap().is_empty());
    fs::write(path, old).unwrap(); // Crash window after directory publication.
    assert!(owner.lease(id).is_err());
    owner.reload().unwrap();
    assert!(owner.allocate_disk(id).is_err());
    assert_eq!(owner.recover_disk(id).unwrap(), disk);
    owner.remove(id).unwrap();
    run("read -P 0x55 0 512");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn allocation_rejects_redirected_machine_directories() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("library.json");
    let mut owner = Manager::open(Some(path.clone())).unwrap();
    let id = owner.create(Definition { name: "lab".into(), ..Default::default() }).unwrap();
    let before = fs::read(&path).unwrap();
    let destination = owner.disk_dir(id).unwrap();
    symlink(tmp.path(), destination.parent().unwrap()).unwrap();
    assert!(owner.allocate_disk(id).is_err());
    assert!(!tmp.path().join(id.to_string()).exists());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires qemu-img and qemu-system-x86_64 with TCG"]
fn detached_qemu_blocks_library_changes_and_snapshots() {
    use boxcraft_engine::SnapshotAction::{Create, Restore};
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, Command, Stdio};
    struct Guard(Child);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("library.json");
    let mut owner = Manager::open(Some(path)).unwrap();
    let id = owner.create(Definition { name: "lab".into(), disk_gib: 1, ..Default::default() }).unwrap();
    owner.allocate_disk(id).unwrap();
    owner.snapshot(id, "original", Create).unwrap();
    let lease = owner.lease(id).unwrap();
    let qemu = Command::new("qemu-system-x86_64")
        .current_dir(&lease.dir)
        .args([
            "-nodefaults",
            "-no-user-config",
            "-machine",
            "none",
            "-accel",
            "tcg",
            "-display",
            "none",
            "-S",
            "-qmp",
            "stdio",
            "-drive",
            "file=disk.qcow2,format=qcow2,if=none,file.locking=on,id=disk",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = Guard(qemu);
    // Hold the startup lease until QEMU owns the write lock, as in the real provider.
    // Probing the image during startup could prevent QEMU from opening it.
    let mut stdout = BufReader::new(child.0.stdout.take().unwrap());
    let mut response = String::new();
    stdout.read_line(&mut response).unwrap();
    assert!(response.contains("\"QMP\""));
    child.0.stdin.as_mut().unwrap().write_all(b"{\"execute\":\"qmp_capabilities\"}\n").unwrap();
    response.clear();
    stdout.read_line(&mut response).unwrap();
    assert!(response.contains("\"return\""));
    drop(lease);
    assert!(child.0.try_wait().unwrap().is_none());
    assert!(owner.lease(id).is_err());
    assert!(owner.snapshot(id, "original", Restore).is_err());
    assert!(owner.clone_machine(id, "Copy".into()).is_err());
    assert!(
        owner
            .update(
                id,
                Definition {
                    name: "edit".into(),
                    disk_gib: 1,
                    firmware: Firmware::Bios,
                    architecture: Architecture::X86_64,
                    ..Default::default()
                }
            )
            .is_err()
    );
    assert!(owner.remove(id).is_err());
    drop(child);
    owner.lease(id).unwrap();
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires qemu-img and qemu-io"]
fn clone_is_an_independent_copy_of_current_disk_sectors() {
    use boxcraft_engine::SnapshotAction::Create;
    use std::path::Path;
    use std::process::Command;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("library.json");
    let mut owner = Manager::open(Some(path.clone())).unwrap();
    let id = owner.create(Definition { name: "Source".into(), disk_gib: 1, ..Default::default() }).unwrap();
    assert!(owner.clone_machine(id, "Copy".into()).is_err());
    let disk = owner.allocate_disk(id).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(owner.clone_machine(id, "source".into()).is_err());
    let seen = owner.lease(id).unwrap();
    assert!(owner.clone_machine(id, "Copy".into()).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    let original = seen.image.clone();
    drop(seen);
    let run = |image: &Path, operation: &str| {
        let result = Command::new("qemu-io").args(["-f", "qcow2", "-c", operation]).arg(image).output().unwrap();
        assert!(result.status.success(), "{result:?}");
    };
    owner.snapshot(id, "Before", Create).unwrap();
    run(&original, "write -P 0x55 0 512");
    let clone = owner.clone_machine(id, "Copy".into()).unwrap();
    owner.reload().unwrap();
    assert_ne!(id, clone);
    let copied = owner.lease(clone).unwrap();
    assert_ne!(copied.disk.id, disk.id);
    assert!(copied.snapshots().unwrap().is_empty());
    assert_eq!(owner.snapshots(id).unwrap(), vec!["Before"]);
    run(&copied.image, "read -P 0x55 0 512");
    run(&copied.image, "write -P 0x77 0 512");
    run(&original, "read -P 0x55 0 512");
    run(&original, "write -P 0xaa 0 512");
    run(&copied.image, "read -P 0x77 0 512");
    assert_eq!(owner.get(clone).unwrap().config.name, "Copy");
    assert_eq!(owner.get(id).unwrap().config.name, "Source");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires qemu-img and a supported OVMF pair"]
fn efi_clone_has_a_separate_variable_store() {
    use boxcraft_engine::SnapshotAction::Create;
    let tmp = tempfile::tempdir().unwrap();
    let mut owner = Manager::open(Some(tmp.path().join("library.json"))).unwrap();
    let id = owner
        .create(Definition { name: "Source".into(), firmware: Firmware::Uefi, disk_gib: 1, ..Default::default() })
        .unwrap();
    owner.allocate_disk(id).unwrap();
    assert!(owner.snapshot(id, "EFI", Create).is_err());
    let source = owner.lease(id).unwrap().efi.unwrap().1;
    let mut bytes = fs::read(&source).unwrap();
    bytes[0] ^= 1;
    fs::write(&source, &bytes).unwrap();
    let clone = owner.clone_machine(id, "Copy".into()).unwrap();
    let copy = owner.lease(clone).unwrap().efi.unwrap().1;
    assert_ne!(source, copy);
    assert_eq!(fs::read(&copy).unwrap(), bytes);
    fs::write(&copy, []).unwrap();
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert!(owner.lease(clone).is_err());
    owner.lease(id).unwrap();
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn stale_request_and_conflicting_files_are_preserved_without_opening_an_image() {
    use std::os::unix::fs::DirBuilderExt;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("inventory.json");
    let mut owner = Manager::open(Some(path.clone())).unwrap();
    let id = owner.create(Definition { name: "Original".into(), ..Default::default() }).unwrap();
    let dir = owner.disk_dir(id).unwrap();
    let mut stale = Manager::open(Some(path.clone())).unwrap();
    owner.update(id, Definition { name: "Renamed".into(), ..Default::default() }).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(stale.allocate_disk(id).is_err());
    assert!(!dir.exists());

    fs::DirBuilder::new().mode(0o700).recursive(true).create(&dir).unwrap();
    let image = dir.join("disk.qcow2");
    fs::write(&image, b"existing file").unwrap();
    assert!(owner.allocate_disk(id).is_err());
    assert!(owner.recover_disk(id).is_err());
    assert_eq!(fs::read(&image).unwrap(), b"existing file");
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn recovery_rejects_an_external_or_backed_image_before_provider_inspection() {
    use std::os::unix::fs::DirBuilderExt;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("inventory.json");
    let mut owner = Manager::open(Some(path.clone())).unwrap();
    let id = owner.create(Definition { name: "Original".into(), ..Default::default() }).unwrap();
    let dir = owner.disk_dir(id).unwrap();
    fs::DirBuilder::new().mode(0o700).recursive(true).create(&dir).unwrap();
    let spec = format!(
        r#"{{"version":1,"machine":"{id}","disk":{{"id":"{}","gib":30,"architecture":"x86_64","firmware":"bios"}},"code":null}}"#,
        MachineId::new_v4()
    );
    fs::write(dir.join("spec.json"), spec).unwrap();
    for (offset, bit) in [(15, 128), (19, 12), (79, 4)] {
        let mut header = [0u8; 104];
        header[..8].copy_from_slice(b"QFI\xfb\x00\x00\x00\x03");
        header[offset] = bit;
        fs::write(dir.join("disk.qcow2"), header).unwrap();
        assert!(owner.recover_disk(id).unwrap_err().contains("standalone QCOW2"));
    }
    assert!(owner.get(id).unwrap().disk.is_none());
}
