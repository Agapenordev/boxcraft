//! One offline Ubuntu Server recipe. Labels and filenames are never proof of eligibility.
mod boot;
pub use boot::{BootModes, boot_modes};

use crate::catalog;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;
use zeroize::Zeroizing;

// Pin approval to the tested release, so refreshing the download catalog alone
// cannot enable unattended partitioning for a different installer.
const APPROVED_ISO: &str = "97f3d7ffb032c3eb3b23d2c8be9cc76e60c2c1f2c0146ba5ba9fe01cafae0fd8";
const MEDIA_ERROR: &str = "Guided install requires the exact Ubuntu Server 24.04.5 amd64 image from Download ISO. Choose manual install for other media.";

/// Owns the staged files. Drop after QEMU opens its read-only drives, or on abort.
/// There is intentionally no Debug or Serialize implementation.
pub struct Prepared {
    pub iso: PathBuf,
    pub kernel: PathBuf,
    pub initrd: PathBuf,
    pub seed: PathBuf,
    _media: TempDir,
    _answers: TempDir,
}

pub fn validate(user: &str, hostname: &str, password: &str) -> Result<(), String> {
    let lower_or_digit = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !(1..=32).contains(&user.len())
        || !user.as_bytes()[0].is_ascii_lowercase()
        || !user.bytes().all(|b| lower_or_digit(b) || matches!(b, b'-' | b'_'))
    {
        return Err("Use 1–32 lowercase letters, digits, hyphens or underscores. Start with a letter.".into());
    }
    // System user and group names on the approved Server image plus names
    // reserved by its installer (usr/lib/user-setup/reserved-usernames).
    const RESERVED: &str =
        "adm admin alias asterisk audio backup bin bind cdrom ceph crontab cupsys daemon dcc dhcp dhcpcd dialout dictd
dip disk dnsmasq dovecot fax fetchmail firebird floppy ftn ftp fuse fwupd-refresh games gdm gnats grsec-proc
grsec-sock-all grsec-sock-clt grsec-sock-srv grsec-tpe haclient hacluster haldaemon hplilp identd input irc
jwhois klog kmem kvm landscape libvirt-qemu list lp lpadmin lxd maas mail man messagebus mysql mythtv netdev
netplan news nobody nogroup opensrf operator plugdev polkitd pollinate powerdev proxy qmail qmaild qmaill
qmailp qmailq qmailr qmails radvd rdma render root saned sasl sbuild scanner sgx shadow slocate slurm src ssh
sshd ssl-cert sslwrap staff statd sudo sync sys syslog systemd-journal systemd-network systemd-resolve
systemd-timesync tac-plus tape tcpdump telnetd tftpd tss tty users utmp uucp uuidd vchkpw video voice vpopmail
www-data";
    if RESERVED.split_ascii_whitespace().any(|name| name == user) {
        return Err("Choose a username that is not reserved for a system account.".into());
    }
    if !(1..=63).contains(&hostname.len())
        || hostname.starts_with('-')
        || hostname.ends_with('-')
        || !hostname.bytes().all(|b| lower_or_digit(b) || b == b'-')
        || hostname == "localhost"
    {
        return Err("Use 1–63 lowercase letters or digits with optional internal hyphens. Avoid localhost.".into());
    }
    if !(8..=128).contains(&password.len())
        || password.trim().is_empty()
        || !password.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
    {
        return Err("Choose a password with 8–128 printable ASCII characters and at least one non-space.".into());
    }
    Ok(())
}

fn password_hash(password: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut child = Command::new("openssl")
        .args(["passwd", "-6", "-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Install OpenSSL to prepare the guest password.")?;
    let mut input = child.stdin.take().expect("piped");
    let sent = input.write_all(password.as_bytes()).and_then(|_| input.write_all(b"\n"));
    drop(input);
    let error = "Unable to prepare the guest password with OpenSSL.";
    let result = child.wait_with_output().map_err(|_| error)?;
    let mut encoded = Zeroizing::new(result.stdout);
    if sent.is_err()
        || !result.status.success()
        || encoded.pop() != Some(b'\n')
        || !encoded.starts_with(b"$6$")
        || !(90..=106).contains(&encoded.len())
        || !encoded.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'$' | b'.' | b'/'))
    {
        return Err(error.into());
    }
    Ok(encoded)
}

fn run_xorriso(dir: &Path, args: &[&str]) -> Result<(), String> {
    let status = Command::new("xorriso")
        .current_dir(dir)
        .arg("-no_rc")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "Install xorriso for guided setup.")?;
    if !status.success() {
        return Err("Cannot prepare installation media. Check temporary storage and xorriso.".into());
    }
    Ok(())
}

fn private_dir(parent: &str) -> Result<TempDir, String> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("boxcraft-setup-");
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    builder.tempdir_in(parent).map_err(|err| format!("Cannot prepare private storage in {parent} ({err})"))
}

fn write_seed(dir: &Path, user: &str, hostname: &str, password: &str) -> Result<(), String> {
    let encoded = password_hash(password)?;
    let hash = std::str::from_utf8(&encoded).map_err(|_| "Invalid OpenSSL output.")?;
    // Subiquity sees no NIC during offline setup. Give the emulated e1000
    // DHCP on later NAT boots and skip wait-online when only loopback exists.
    let answers = Zeroizing::new(format!("#cloud-config
autoinstall:
  version: 1
  refresh-installer:
    update: false
  apt:
    fallback: offline-install
    geoip: false
  identity:
    hostname: '{hostname}'
    username: '{user}'
    password: '{hash}'
  storage:
    layout:
      name: direct
  shutdown: poweroff
  user-data:
    runcmd:
      - [rm, -f, /var/log/installer/autoinstall-user-data, /var/lib/cloud/instance/user-data.txt, /var/lib/cloud/instance/user-data.txt.i]
  late-commands:
    - |
      set -eu
      umask 077
      mkdir -p /target/etc/netplan
      cat > /target/etc/netplan/60-boxcraft.yaml <<'NETPLAN'
      network:
        version: 2
        ethernets:
          boxcraft:
            match:
              driver: e1000
            dhcp4: true
            optional: true
      NETPLAN
      unit=/target/etc/systemd/system/systemd-networkd-wait-online.service.d
      mkdir -p \"$unit\"
      cat > \"$unit/boxcraft.conf\" <<'UNIT'
      [Unit]
      ConditionPathExistsGlob=/sys/class/net/*/device
      UNIT
    - echo BOXCRAFT_INSTALLED >/dev/ttyS0
"));
    let user_data = dir.join("user-data");
    let meta_data = dir.join("meta-data");
    let failure = "Cannot write a private answer file in /dev/shm.";
    fs::write(&user_data, answers.as_bytes()).map_err(|_| failure)?;
    fs::write(&meta_data, format!("instance-id: boxcraft-{}\n", boxcraft_model::MachineId::new_v4()))
        .map_err(|_| failure)?;
    run_xorriso(
        dir,
        &["-as", "mkisofs", "-quiet", "-V", "cidata", "-J", "-r", "-o", "seed.iso", "user-data", "meta-data"],
    )?;
    fs::remove_file(user_data)
        .and_then(|_| fs::remove_file(meta_data))
        .map_err(|_| "Cannot remove temporary answer files.")?;
    Ok(())
}

pub fn prepare(
    iso: &Path,
    user: &str,
    hostname: &str,
    password: &str,
    progress: &mut dyn FnMut(&str) -> bool,
) -> Result<Prepared, String> {
    validate(user, hostname, password)?;
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("Guided install currently requires Linux x86-64.".into());
    }
    let image = catalog::IMAGES
        .iter()
        .find(|i| i.id == "ubuntu-server" && i.iso_sha256 == APPROVED_ISO)
        .ok_or("The current catalog has no supported guided installer.")?;
    if !iso.is_file() {
        return Err(MEDIA_ERROR.into());
    }
    let source = File::open(iso).map_err(|e| format!("Cannot open installer ({e})"))?;
    if !source.metadata().is_ok_and(|m| m.is_file() && m.len() == image.iso_size) {
        return Err(MEDIA_ERROR.into());
    }
    let media = private_dir("/var/tmp")?;
    let iso = media.path().join("source.iso");
    let target = File::create_new(&iso).map_err(|e| format!("Cannot stage installer ({e})"))?;
    let mut last = None;
    catalog::transfer(source, target, image.iso_size, image.iso_sha256, "Verifying", &mut |_, done, total| {
        let percent = done * 100 / total;
        if last == Some(percent) {
            return true;
        }
        last = Some(percent);
        progress(&format!("Verifying Ubuntu Server 24.04.5 · {percent}%"))
    })
    .map_err(|e| {
        if e.is::<std::io::Error>() {
            format!("Cannot stage installer in /var/tmp ({e})")
        } else if e.to_string() == "Cancelled" {
            "Cancelled".into()
        } else {
            MEDIA_ERROR.into()
        }
    })?;
    if !progress("Extracting installer kernel and initial RAM disk") {
        return Err("Cancelled".into());
    }
    run_xorriso(
        media.path(),
        &[
            "-osirrox",
            "on",
            "-indev",
            "source.iso",
            "-extract",
            "/casper/vmlinuz",
            "vmlinuz",
            "-extract",
            "/casper/initrd",
            "initrd",
        ],
    )?;
    let kernel = media.path().join("vmlinuz");
    let initrd = media.path().join("initrd");
    for artifact in [&kernel, &initrd] {
        if !artifact.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Err(MEDIA_ERROR.into());
        }
    }
    if !progress("Preparing private installation media") {
        return Err("Cancelled".into());
    }
    let answers = private_dir("/dev/shm")?;
    write_seed(answers.path(), user, hostname, password)?;
    if !progress("Installation media ready") {
        return Err("Cancelled".into());
    }
    Ok(Prepared { iso, kernel, initrd, seed: answers.path().join("seed.iso"), _media: media, _answers: answers })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_ambiguous_identity_and_unusable_passwords() {
        let password = "memory-only test!";
        for name in [
            "",
            "root",
            "sys",
            "www-data",
            "qmail",
            "dhcpcd",
            "tss",
            "kvm",
            "1name",
            "Ab",
            "a:b",
            "a\nfoo",
            "o'reilly",
            &"x".repeat(33),
        ] {
            assert!(validate(name, "guest", password).is_err());
        }
        for host in ["", "localhost", "guest.name", "a:b", "a\nfoo", "-guest", "guest-", "lab_1", &"a".repeat(64)] {
            assert!(validate("tester", host, password).is_err());
        }
        for bad in ["", "short", "        ", "line\nfeed", "non-ascii-λ", &"a".repeat(129)] {
            assert!(validate("tester", "guest", bad).is_err());
        }
        assert!(validate("user_a-7", "lab-5", password).is_ok());
    }

    #[test]
    fn changing_the_catalog_requires_a_reviewed_recipe() {
        let image = catalog::IMAGES.iter().find(|image| image.id == "ubuntu-server").unwrap();
        assert_eq!(image.iso_sha256, APPROVED_ISO);
        assert_eq!(image.arch, boxcraft_model::Architecture::X86_64);
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn misleading_name_and_cancellation_never_authorize_extraction() {
        let image = catalog::IMAGES.iter().find(|image| image.id == "ubuntu-server").unwrap();
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(image.filename);
        fs::write(&source, b"fake image").unwrap();
        let password = "memory-only test!";
        let result = prepare(&source, "tester", "lab", password, &mut |_| panic!("must not start"));
        assert!(matches!(result, Err(e) if e == MEDIA_ERROR));
        // A sparse fixture lets us reach the first cancellation point without reading any media.
        File::options().write(true).open(&source).unwrap().set_len(image.iso_size).unwrap();
        let result = prepare(&source, "tester", "lab", password, &mut |message| {
            assert!(message.contains("Verifying") && !message.contains(password));
            false
        });
        assert!(matches!(result, Err(e) if e == "Cancelled"));
        assert_eq!(source.metadata().unwrap().len(), image.iso_size);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires Ubuntu Server 24.04.5 amd64 media, OpenSSL, xorriso and 4 GiB temporary space"]
    fn verified_preparation_roundtrip() {
        use std::os::unix::fs::PermissionsExt;
        let path = PathBuf::from(std::env::var_os("BOXCRAFT_UBUNTU_ISO").expect("set BOXCRAFT_UBUNTU_ISO"));
        let password = "memory-only test!";
        let prepared = prepare(&path, "tester", "boxcraft-test", password, &mut |status| {
            assert!(!status.contains(password));
            true
        })
        .unwrap();
        let parent = prepared.iso.parent().unwrap().to_owned();
        let answers = prepared.seed.parent().unwrap().to_owned();
        for dir in [&parent, &answers] {
            assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert_ne!(path, prepared.iso);
        assert_eq!(boot_modes(&prepared.iso), Some(BootModes { bios: true, uefi: true }));
        assert_eq!(prepared.iso.metadata().unwrap().len(), path.metadata().unwrap().len());
        assert_eq!(fs::read_dir(&answers).unwrap().count(), 1);
        run_xorriso(&answers, &["-osirrox", "on", "-indev", "seed.iso", "-extract", "/user-data", "check"]).unwrap();
        let config = fs::read_to_string(answers.join("check")).unwrap();
        assert!(config.starts_with("#cloud-config\nautoinstall:\n"));
        assert!(config.contains("username: 'tester'") && config.contains("hostname: 'boxcraft-test'"));
        assert!(config.contains("password: '$6$") && !config.contains(password));
        assert!(config.contains("name: direct") && config.contains("fallback: offline-install"));
        assert!(config.contains("shutdown: poweroff") && config.contains("BOXCRAFT_INSTALLED"));
        assert!(
            config.contains("driver: e1000") && config.contains("dhcp4: true") && config.contains("optional: true")
        );
        assert!(config.contains("ConditionPathExistsGlob=/sys/class/net/*/device"));
        drop(prepared);
        assert!(!parent.exists() && !answers.exists() && path.is_file());
    }
}
