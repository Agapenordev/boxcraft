//! Bridged networking: a guest's adapter on a network the host already has. BoxCraft never creates a bridge, a
//! tap device or a virtual switch, never edits network configuration and never elevates itself. What it cannot
//! use is refused with the reason and what an administrator would do.
//!
//! - Linux, QEMU. `-netdev bridge` runs qemu-bridge-helper, which the distribution installs setuid root, to
//!   attach a new tap device to a bridge its ACL file `/etc/qemu/bridge.conf` lists in an `allow` line. A tap
//!   device the user already owns is opened directly with `-netdev tap`. Sources: QEMU's manual page for
//!   `-netdev bridge` and `-netdev tap`, and the kernel's sysfs ABI for network devices
//!   (`/sys/class/net/<name>/bridge`, `tun_flags`, `owner`, `group`).
//! - Windows, Hyper-V. The adapter joins an existing External virtual switch, found and connected through the
//!   Hyper-V WMI provider (Microsoft's pages on `Msvm_VirtualEthernetSwitch`,
//!   `Msvm_EthernetPortAllocationSettingData`, `Msvm_ExternalEthernetPort` and `AddResourceSettings`).
//! - macOS. Refused: see [`MAC`].
use serde::Serialize;

/// Why a Mac refuses Bridged, checked on macOS 27.4 with QEMU 11.2.
pub const MAC: &str = "Bridged networking is not available on a Mac. Apple's Virtualization framework bridges a guest only for an app Apple has granted the restricted com.apple.vm.networking entitlement, which BoxCraft does not have, and QEMU's vmnet-bridged network needs root. BoxCraft does not run as root. Choose NAT.";
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
const OTHER_HOST: &str = "Bridged networking is available for disk guests on Linux and on Windows with Hyper-V only.";
/// Said wherever Windows offers it, until it has been tried on a Windows host.
pub const HYPERV_UNVERIFIED: &str = "Bridged networking on Hyper-V has not yet been tried on a Windows computer.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UplinkKind {
    /// A Linux bridge, joined through qemu-bridge-helper.
    Bridge,
    /// A Linux tap device the user owns, opened by QEMU itself.
    Tap,
    /// A Hyper-V virtual switch.
    Switch,
}

impl UplinkKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bridge => "bridge",
            Self::Tap => "tap device",
            Self::Switch => "virtual switch",
        }
    }
}

/// Something on the host a Bridged guest could join.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Uplink {
    pub name: String,
    pub kind: UplinkKind,
    /// Why a start with this one is refused. None when it can be used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// What BoxCraft could not check, when it can be used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Hyper-V's WMI path for a switch. Not shown.
    #[serde(skip)]
    pub path: String,
}

/// What this host offers a Bridged disk guest. Read only: nothing on the host is changed.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Bridging {
    /// Whether this host can start a Bridged guest at all.
    pub supported: bool,
    pub uplinks: Vec<Uplink>,
    /// Why nothing here can be used, when nothing can.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// Whether a Bridged guest has been started on this kind of host.
    pub verified: bool,
}

impl Bridging {
    /// Nothing can be bridged here, for this reason.
    pub fn refused(reason: impl Into<String>) -> Self {
        Self { refused: Some(reason.into()), ..Default::default() }
    }

    /// The uplink `name` names, or why a start with it is refused.
    pub fn choose(&self, name: &str) -> Result<&Uplink, String> {
        if let (false, Some(reason)) = (self.supported, &self.refused) {
            return Err(reason.clone());
        }
        let usable: Vec<_> = self.uplinks.iter().filter(|u| u.refused.is_none()).map(|u| u.name.as_str()).collect();
        let offer = || match usable.as_slice() {
            [] => self.refused.clone().unwrap_or_else(|| "This computer has none that BoxCraft can use.".into()),
            names => format!("Choose one of: {}.", names.join(", ")),
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(format!("Choose what this Bridged guest joins in Settings → Network. {}", offer()));
        }
        let found = self.uplinks.iter().find(|u| u.name == name).ok_or_else(|| {
            format!("This computer has no bridge, tap device or External virtual switch named {name}. {}", offer())
        })?;
        match &found.refused {
            Some(reason) => Err(reason.clone()),
            None => Ok(found),
        }
    }
}

/// What this host offers a Bridged disk guest now.
#[cfg(target_os = "linux")]
pub fn bridging() -> Bridging {
    linux::host()
}

/// What this host offers a Bridged disk guest now.
#[cfg(target_os = "windows")]
pub fn bridging() -> Bridging {
    hyperv::host()
}

/// What this host offers a Bridged disk guest now.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn bridging() -> Bridging {
    Bridging::refused(if cfg!(target_os = "macos") { MAC } else { OTHER_HOST })
}

#[cfg(any(target_os = "linux", test))]
pub(crate) use rules::*;

/// What QEMU on Linux may use, from files the tests describe. Nothing here runs a program.
#[cfg(any(target_os = "linux", test))]
mod rules {
    use super::{Uplink, UplinkKind};
    use std::path::{Path, PathBuf};

    /// The account BoxCraft runs as, from `/proc/self/status`: effective user, effective group and supplementary groups.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub(crate) struct Ids {
        pub uid: u32,
        pub groups: Vec<u32>,
    }

    impl Ids {
        pub(crate) fn parse(status: &str) -> Option<Self> {
            let field = |name: &str| {
                status
                    .lines()
                    .find_map(|line| line.strip_prefix(name))
                    .map(|rest| rest.split_whitespace().filter_map(|n| n.parse::<u32>().ok()).collect::<Vec<_>>())
            };
            let uid = *field("Uid:")?.get(1)?;
            let mut groups = vec![*field("Gid:")?.get(1)?];
            groups.extend(field("Groups:").unwrap_or_default());
            Some(Self { uid, groups })
        }
    }

    /// How the ACL file treats one bridge.
    #[derive(Clone, Debug, PartialEq)]
    pub(crate) enum Acl {
        Allowed,
        /// No `allow` line names it, or `all`. `denied` when a `deny` line does.
        NotListed {
            denied: bool,
        },
        /// An `allow` and a `deny` line both name it. The helper decides.
        Both,
        /// A file could not be read, so the helper decides.
        Unreadable(String),
    }

    pub(crate) const ACL_FILE: &str = "/etc/qemu/bridge.conf";

    /// Read the ACL file's `allow NAME`, `deny NAME`, `allow all`, `deny all` and `include FILE` lines for `bridge`.
    /// `#` starts a comment line. Includes nest at most 8 deep.
    pub(crate) fn acl(file: &Path, bridge: &str, read: &dyn Fn(&Path) -> std::io::Result<String>) -> Acl {
        fn walk(
            file: &Path,
            bridge: &str,
            read: &dyn Fn(&Path) -> std::io::Result<String>,
            depth: u8,
            found: &mut (bool, bool),
        ) -> Result<(), String> {
            if depth > 8 {
                return Err(format!("{} includes files more than 8 deep", file.display()));
            }
            let text = match read(file) {
                Ok(text) => text,
                // A missing top file allows nothing. A missing include is the helper's to judge.
                Err(e) if depth == 0 && e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(format!("BoxCraft cannot read {} ({e})", file.display())),
            };
            for line in text.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
                let mut words = line.split_whitespace();
                let (Some(verb), Some(arg)) = (words.next(), words.next()) else { continue };
                let names = arg == bridge || arg == "all";
                match verb {
                    "allow" if names => found.0 = true,
                    "deny" if names => found.1 = true,
                    "include" => walk(Path::new(arg), bridge, read, depth + 1, found)?,
                    _ => {}
                }
            }
            Ok(())
        }
        let mut found = (false, false);
        match walk(file, bridge, read, 0, &mut found) {
            Err(reason) => Acl::Unreadable(reason),
            Ok(()) => match found {
                (true, false) => Acl::Allowed,
                (true, true) => Acl::Both,
                (false, denied) => Acl::NotListed { denied },
            },
        }
    }

    /// The helper as found: its path, and why this account cannot use it, if it cannot.
    #[derive(Clone, Debug, PartialEq)]
    pub(crate) struct Helper {
        pub path: PathBuf,
        pub refused: Option<String>,
    }

    /// Where distributions install qemu-bridge-helper, after the folders beside the QEMU BoxCraft runs.
    pub(crate) fn helper_candidates(qemu: Option<&Path>) -> Vec<PathBuf> {
        let mut found = Vec::new();
        if let Some(prefix) = qemu.and_then(Path::parent).and_then(Path::parent) {
            found.push(prefix.join("libexec/qemu-bridge-helper"));
            found.push(prefix.join("lib/qemu/qemu-bridge-helper"));
        }
        for system in ["/usr/lib/qemu/qemu-bridge-helper", "/usr/libexec/qemu-bridge-helper"] {
            let system = PathBuf::from(system);
            if !found.contains(&system) {
                found.push(system);
            }
        }
        found
    }

    /// File facts the checks need, so tests can describe a helper without making a setuid file.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) struct Mode {
        pub uid: u32,
        pub gid: u32,
        pub mode: u32,
    }

    /// Whether this account can run the helper as root: setuid root and executable by it.
    pub(crate) fn helper_refusal(
        path: &Path,
        file: Mode,
        ids: &Ids,
        group_name: &dyn Fn(u32) -> String,
    ) -> Option<String> {
        let shown = path.display();
        if file.uid != 0 || file.mode & 0o4000 == 0 {
            return Some(format!(
                "{shown} is not setuid root, so it cannot attach a guest to a bridge. An administrator can run: chmod u+s {shown}"
            ));
        }
        let runs = file.mode & 0o001 != 0
            || (file.mode & 0o010 != 0 && ids.groups.contains(&file.gid))
            || (file.mode & 0o100 != 0 && ids.uid == file.uid);
        (!runs).then(|| {
        format!(
            "This account cannot run {shown}: only members of the group {} can. An administrator can add this account to that group, then sign out and back in.",
            group_name(file.gid)
        )
    })
    }

    /// What one interface under `/sys/class/net/NAME` is, if it is something a guest could join.
    pub(crate) fn interface(
        dir: &Path,
        name: &str,
        ids: &Ids,
        acl: &dyn Fn(&str) -> Acl,
        helper: &Result<Helper, String>,
    ) -> Option<Uplink> {
        let read = |file: &str| std::fs::read_to_string(dir.join(file)).ok().map(|text| text.trim().to_owned());
        let uplink = |kind, refused, note| Some(Uplink { name: name.into(), kind, refused, note, path: String::new() });
        if dir.join("bridge").is_dir() {
            let helper = match helper {
                Err(reason) => return uplink(UplinkKind::Bridge, Some(reason.clone()), None),
                Ok(helper) => helper,
            };
            if let Some(reason) = &helper.refused {
                return uplink(UplinkKind::Bridge, Some(reason.clone()), None);
            }
            let decides = |why: &str| Some(format!("{why}, so qemu-bridge-helper decides when the guest starts."));
            return match acl(name) {
                Acl::Allowed => uplink(UplinkKind::Bridge, None, None),
                Acl::Both => uplink(
                    UplinkKind::Bridge,
                    None,
                    decides(&format!("{ACL_FILE} has both allow and deny lines for {name}")),
                ),
                Acl::Unreadable(why) => uplink(UplinkKind::Bridge, None, decides(&why)),
                Acl::NotListed { denied } => uplink(
                    UplinkKind::Bridge,
                    Some(format!(
                        "qemu-bridge-helper attaches guests only to bridges {ACL_FILE} allows, and it {} {name}. An administrator can add this line to it: allow {name}",
                        if denied { "denies" } else { "does not list" }
                    )),
                    None,
                ),
            };
        }
        // IFF_TAP. A tun device carries IP packets, not Ethernet frames, and is not offered.
        let flags = read("tun_flags")?;
        let flags = u32::from_str_radix(flags.trim_start_matches("0x"), 16).ok()?;
        if flags & 0x0002 == 0 {
            return None;
        }
        let id = |file: &str| read(file).and_then(|text| text.parse::<i64>().ok()).unwrap_or(-1);
        let (owner, group) = (id("owner"), id("group"));
        let mine = owner == i64::from(ids.uid);
        let ours = group >= 0 && ids.groups.iter().any(|g| i64::from(*g) == group);
        // The kernel lets a user open a persistent tap that names them as owner, or their group, and neither excludes them.
        let opens = (owner < 0 || mine) && (group < 0 || ours) && (owner >= 0 || group >= 0);
        let refused = (!opens).then(|| {
        format!(
            "This account may not open the tap device {name}. An administrator can recreate it for this account: ip tuntap del {name} mode tap, then ip tuntap add {name} mode tap user $USER"
        )
    });
        let note = (opens && !dir.join("master").exists()).then(|| {
            format!("{name} is not attached to a bridge, so the guest reaches only what the host routes to {name}.")
        });
        uplink(UplinkKind::Tap, refused, note)
    }

    /// The `-netdev` value for a Linux uplink: the bridge through the helper, or the user's own tap with no scripts.
    pub(crate) fn netdev(uplink: &Uplink, helper: Option<&Path>) -> Result<String, String> {
        let escape = |text: &str| text.replace(',', ",,");
        match (uplink.kind, helper) {
            (UplinkKind::Bridge, Some(helper)) => {
                let helper = helper.to_str().ok_or("Expected a Unicode path for qemu-bridge-helper")?;
                Ok(format!("bridge,id=nat0,br={},helper={}", escape(&uplink.name), escape(helper)))
            }
            (UplinkKind::Tap, _) => Ok(format!("tap,id=nat0,ifname={},script=,downscript=", escape(&uplink.name))),
            _ => Err("BoxCraft found no qemu-bridge-helper for this bridge.".into()),
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) mod linux {
    use super::{ACL_FILE, Bridging, Helper, Ids, Mode};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    const SYS_NET: &str = "/sys/class/net";

    fn group_name(gid: u32) -> String {
        std::fs::read_to_string("/etc/group")
            .ok()
            .and_then(|groups| {
                groups.lines().find_map(|line| {
                    let mut parts = line.split(':');
                    let name = parts.next()?;
                    (parts.nth(1)?.parse::<u32>().ok()? == gid).then(|| name.to_owned())
                })
            })
            .unwrap_or_else(|| gid.to_string())
    }

    pub(crate) fn helper(ids: &Ids) -> Result<Helper, String> {
        let qemu = crate::find_qemu().ok();
        let candidates = super::helper_candidates(qemu.as_deref());
        let Some((path, meta)) = candidates.iter().find_map(|p| Some((p.clone(), std::fs::metadata(p).ok()?))) else {
            let looked: Vec<_> = candidates.iter().map(|p| p.display().to_string()).collect();
            return Err(format!(
                "A bridge needs qemu-bridge-helper, which BoxCraft did not find (it looked for {}). Install the QEMU package of your distribution that provides it.",
                looked.join(", ")
            ));
        };
        let mode = Mode { uid: meta.uid(), gid: meta.gid(), mode: meta.mode() };
        let refused = super::helper_refusal(&path, mode, ids, &group_name);
        Ok(Helper { path, refused })
    }

    fn ids() -> Ids {
        std::fs::read_to_string("/proc/self/status").ok().and_then(|s| Ids::parse(&s)).unwrap_or_default()
    }

    pub(crate) fn host() -> Bridging {
        let ids = ids();
        let helper = helper(&ids);
        let acl = |name: &str| super::acl(Path::new(ACL_FILE), name, &|p| std::fs::read_to_string(p));
        let mut uplinks: Vec<_> = std::fs::read_dir(SYS_NET)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                super::interface(&entry.path(), &name, &ids, &acl, &helper)
            })
            .collect();
        uplinks.sort_by(|a, b| a.name.cmp(&b.name));
        let refused = uplinks.is_empty().then(|| {
            "This computer has no network bridge or tap device. An administrator can create a bridge with the network settings of your distribution, then allow it in /etc/qemu/bridge.conf. BoxCraft never creates one.".to_owned()
        });
        Bridging { supported: true, uplinks, refused, verified: false }
    }

    /// The `-netdev` value for the machine's saved bridge, or why it cannot start.
    pub(crate) fn start(name: &str) -> Result<String, String> {
        let found = host();
        let uplink = found.choose(name)?;
        let helper = helper(&ids()).ok().map(|h| h.path);
        super::netdev(uplink, helper.as_deref())
    }
}

/// Hyper-V switches, through the same WMI provider and fake as GPU partitioning.
#[cfg(any(target_os = "windows", test))]
pub(crate) mod hyperv {
    use super::{Bridging, Uplink, UplinkKind};
    use crate::gpu_partition::{Cim, Value, embedded, literal, pool_default, run, service};

    /// Hyper-V's own Default Switch, by its fixed ID. NAT already uses it.
    const DEFAULT_SWITCH: &str = "c08cb7b8-9b3c-408e-8e30-5e16a3aeb444";
    pub(crate) const NONE: &str = "Hyper-V has no External virtual switch. Creating one needs an administrator: in Hyper-V Manager open Virtual Switch Manager, create an External switch on the network adapter the guests should share, then choose it here. BoxCraft never creates or changes a switch.";

    /// Every virtual switch, External ones usable and the rest refused with the reason.
    pub(crate) fn switches(v2: &dyn Cim) -> Result<Vec<Uplink>, String> {
        let mut found = Vec::new();
        for switch in v2.query("SELECT * FROM Msvm_VirtualEthernetSwitch")? {
            let name = switch.text("ElementName").unwrap_or_default().to_owned();
            let id = switch.text("Name").unwrap_or_default().to_owned();
            let settings = v2.query(&format!(
                "SELECT * FROM Msvm_VirtualEthernetSwitchSettingData WHERE VirtualSystemIdentifier = {}",
                literal(&id)?
            ))?;
            let mut external = false;
            for setting in &settings {
                let ports = v2.query(&format!(
                    "ASSOCIATORS OF {{{}}} WHERE ResultClass = Msvm_EthernetPortAllocationSettingData",
                    setting.path
                ))?;
                // An External switch has a port whose host resource is a physical adapter.
                external |= ports.iter().any(|port| {
                    port.texts("HostResource")
                        .iter()
                        .any(|r| r.to_ascii_lowercase().contains("msvm_externalethernetport"))
                });
            }
            let refused = if id.eq_ignore_ascii_case(DEFAULT_SWITCH) {
                Some(format!(
                    "{name} is Hyper-V's Default Switch, which gives NAT, not the LAN. Choose NAT for it, or an External switch."
                ))
            } else if external {
                None
            } else {
                Some(format!(
                    "{name} is not an External switch, so a guest on it does not reach the LAN. Choose an External switch."
                ))
            };
            found.push(Uplink { name, kind: UplinkKind::Switch, refused, note: None, path: switch.path });
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }

    pub(crate) fn report(v2: Result<&dyn Cim, String>) -> Bridging {
        match v2.and_then(switches) {
            Err(reason) => Bridging { refused: Some(reason), ..Default::default() },
            Ok(uplinks) => {
                let none = uplinks.iter().all(|u| u.refused.is_some());
                Bridging { supported: true, refused: none.then(|| NONE.into()), uplinks, verified: false }
            }
        }
    }

    /// Give the VM Hyper-V just defined, still off, one adapter on `switch` with the machine's address: a
    /// synthetic adapter, or the emulated one when `legacy`. The VM is BoxCraft's own temporary one.
    pub(crate) fn connect(v2: &dyn Cim, vm: &str, switch: &str, mac: &str, legacy: bool) -> Result<(), String> {
        let id = literal(vm)?;
        let settings = v2
            .query(&format!(
                "SELECT * FROM Msvm_VirtualSystemSettingData WHERE VirtualSystemIdentifier = {id} AND VirtualSystemType = 'Microsoft:Hyper-V:System:Realized'"
            ))?
            .into_iter()
            .next()
            .ok_or("Hyper-V did not list the new VM")?;
        let manager = service(v2)?;
        let kind = if legacy { "Emulated" } else { "Synthetic" };
        let mut port = pool_default(v2, &format!("Microsoft:Hyper-V:{kind} Ethernet Port"))?;
        port.props.insert("StaticMacAddress".into(), Value::Bool(true));
        port.props.insert("Address".into(), Value::Text(mac.replace(':', "").to_ascii_uppercase()));
        port.props.insert("ElementName".into(), Value::Text("Network Adapter".into()));
        if !legacy {
            let adapter = format!("{{{}}}", boxcraft_model::MachineId::new_v4().hyphenated()).to_ascii_uppercase();
            port.props.insert("VirtualSystemIdentifiers".into(), Value::List(vec![Value::Text(adapter)]));
        }
        let failed = |error: String| format!("{error} The bridged network adapter was not added.");
        let added = |out: std::collections::BTreeMap<String, Value>| {
            match out.get("ResultingResourceSettings") {
                Some(Value::List(paths)) => paths.iter().find_map(|p| p.text().map(str::to_owned)),
                Some(Value::Text(path)) => Some(path.clone()),
                _ => None,
            }
            .ok_or_else(|| "Hyper-V did not return the new adapter.".to_owned())
        };
        let add = |what: &crate::gpu_partition::Object| {
            run(
                v2,
                &manager.path,
                "AddResourceSettings",
                &[
                    ("AffectedConfiguration", Value::Text(settings.path.clone())),
                    ("ResourceSettings", Value::List(vec![Value::Text(embedded(what))])),
                ],
            )
        };
        let adapter = add(&port).and_then(added).map_err(failed)?;
        let mut cable = pool_default(v2, "Microsoft:Hyper-V:Ethernet Connection").map_err(failed)?;
        cable.props.insert("Parent".into(), Value::Text(adapter));
        cable.props.insert("HostResource".into(), Value::List(vec![Value::Text(switch.to_owned())]));
        add(&cable).map(|_| ()).map_err(failed)
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn host() -> Bridging {
        let mut found = crate::gpu_partition::wmi::with_v2(|v2| Ok(report(v2)))
            .unwrap_or_else(|reason| Bridging { refused: Some(reason), ..Default::default() });
        for uplink in found.uplinks.iter_mut().filter(|u| u.refused.is_none()) {
            uplink.note = Some(super::HYPERV_UNVERIFIED.into());
        }
        found
    }

    /// The WMI path of the External switch the machine's saved name chooses, or why it cannot start.
    #[cfg(target_os = "windows")]
    pub(crate) fn start(name: &str) -> Result<String, String> {
        host().choose(name).map(|uplink| uplink.path.clone())
    }
}

#[cfg(test)]
mod tests;
