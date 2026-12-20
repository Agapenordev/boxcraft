//! Read the metadata for a single cold VirtualBox machine without opening media.
use super::{Error, MAX_DESCRIPTOR, raw::basename};
use crate::storage::VirtualBoxMetadata;
use boxcraft_model::{Firmware, MachineId};
use craft_xml::{Canonical, Doctype, El, Limits, Options};
use std::io::Read;

// VirtualBox 7 writes the virtualbox.org namespace. Older settings files used innotek.de.
const NS: Canonical<'static> =
    Canonical::new(&[("vbox", "http://www.virtualbox.org/"), ("vbox", "http://www.innotek.de/VirtualBox-settings")]);
const INVALID: Error = Error::Appliance("Expected one standalone VirtualBox machine and one locally registered disk");

pub(crate) struct Machine {
    pub file: String,
    pub settings: VirtualBoxMetadata,
}

fn optional<'a>(node: &'a El, name: &'static str) -> Result<Option<&'a El>, Error> {
    let mut all = node.children(name);
    let first = all.next();
    if all.next().is_some() {
        return Err(INVALID);
    }
    Ok(first)
}

fn one<'a>(node: &'a El, name: &'static str) -> Result<&'a El, Error> {
    optional(node, name)?.ok_or(INVALID)
}

fn uuid(node: &El) -> Result<MachineId, Error> {
    node.attr("uuid").and_then(|id| id.parse().ok()).filter(|id: &MachineId| !id.is_nil()).ok_or(INVALID)
}

pub(crate) fn read(input: impl Read) -> Result<Machine, Error> {
    let mut bytes = Vec::new();
    input.take((MAX_DESCRIPTOR + 1) as u64).read_to_end(&mut bytes)?;
    let mut options = Options::canonical(&NS).strict().with_limits(Limits {
        max_input: MAX_DESCRIPTOR,
        max_depth: 48,
        max_nodes: 40_000,
        max_elements: 20_000,
        max_attrs: 128,
        max_attrs_total: 40_000,
    });
    options.doctype = Doctype::Reject;
    let xml =
        options.parse(&bytes).map_err(|error| Error::Disk(format!("Invalid VirtualBox settings XML: {error}")))?;
    let minor: u8 = xml
        .attr("version")
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.strip_prefix("1."))
        .and_then(|s| s.parse().ok())
        .filter(|n| (14..=22).contains(n))
        .ok_or(INVALID)?;
    if !xml.is("vbox:VirtualBox") {
        return Err(INVALID);
    }
    let machine = one(&xml, "vbox:Machine")?;
    if ["stateFile", "currentSnapshot", "stateKeyId", "stateKeyStore"]
        .into_iter()
        .any(|key| machine.attr(key).is_some_and(|v| !v.is_empty()))
        || machine.find_all("vbox:Snapshot").next().is_some()
    {
        return Err(Error::Appliance("Shut down the VirtualBox VM and flatten snapshots before importing"));
    }
    let name = machine.attr("name").filter(|v| !v.trim().is_empty()).ok_or(INVALID)?;
    let hardware = one(machine, "vbox:Hardware")?;
    let platform = optional(machine, "vbox:Platform")?;
    if minor >= 20 && platform.is_none()
        || platform.is_some_and(|p| !p.attr("architecture").is_some_and(|a| a.eq_ignore_ascii_case("x86")))
    {
        return Err(Error::Appliance("Only x86-family VirtualBox machines can be imported"));
    }
    let cpus = optional(platform.unwrap_or(hardware), "vbox:CPU")?
        .and_then(|cpu| cpu.attr("count"))
        .unwrap_or("1")
        .parse::<u16>()
        .ok()
        .filter(|n| (1..=1024).contains(n))
        .ok_or(INVALID)?;
    let memory_mib = one(hardware, "vbox:Memory")?
        .attr("RAMSize")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| (4..=16_777_216).contains(n))
        .ok_or(INVALID)?;
    let firmware = match optional(hardware, "vbox:Firmware")?.and_then(|f| f.attr("type")) {
        None | Some("BIOS") => Firmware::Bios,
        Some("EFI" | "EFI64") => Firmware::Uefi,
        _ => return Err(Error::Appliance("Unsupported VirtualBox firmware type")),
    };
    let registry = one(one(machine, "vbox:MediaRegistry")?, "vbox:HardDisks")?;
    let disk = one(registry, "vbox:HardDisk")?;
    if disk.children("vbox:HardDisk").next().is_some()
        || disk.children("vbox:Property").next().is_some()
        || disk.attr("type").is_some_and(|kind| kind != "Normal")
        || disk.attr("autoReset").is_some_and(|value| value != "false")
    {
        return Err(Error::Appliance("Linked, encrypted or special VirtualBox media are not supported"));
    }
    let file = disk.attr("location").ok_or(INVALID)?;
    basename(file)
        .map_err(|_| Error::Appliance("VirtualBox disk location must be a nearby filename without paths or URLs"))?;
    let ext = file.rsplit_once('.').map(|(_, ext)| ext).unwrap_or_default();
    if !["VDI", "VHD", "VMDK"].iter().any(|kind| {
        ext.eq_ignore_ascii_case(kind) && disk.attr("format").is_some_and(|fmt| fmt.eq_ignore_ascii_case(kind))
    }) {
        return Err(Error::Appliance("Choose a VirtualBox machine with a nearby supported VDI, VHD or sparse VMDK"));
    }
    let storage = match (optional(machine, "vbox:StorageControllers")?, optional(hardware, "vbox:StorageControllers")?)
    {
        (Some(storage), None) | (None, Some(storage)) => storage,
        _ => return Err(INVALID),
    };
    let mut attached = None;
    for device in storage.children("vbox:StorageController").flat_map(|sc| sc.children("vbox:AttachedDevice")) {
        if device.children("vbox:HostDrive").next().is_some() {
            return Err(INVALID);
        }
        match device.attr("type") {
            Some("HardDisk") if attached.is_none() => attached = Some(uuid(one(device, "vbox:Image")?)?),
            Some("DVD" | "Floppy") if device.children("vbox:Image").next().is_none() => {}
            _ => return Err(INVALID),
        }
    }
    if attached != Some(uuid(disk)?) {
        return Err(INVALID);
    }
    Ok(Machine {
        file: file.to_owned(),
        settings: VirtualBoxMetadata { name: name.to_owned(), cpus, memory_mib, firmware },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../../scripts/fixtures/virtualbox-single-disk.vbox");

    #[test]
    fn reads_modern_and_legacy_known_settings() {
        let vm = read(SAMPLE.as_bytes()).unwrap();
        let m = vm.settings;
        assert_eq!(
            (m.name.as_str(), vm.file.as_str(), m.cpus, m.memory_mib, m.firmware),
            ("Legacy VM", "Old Disk.vdi", 3, 3072, Firmware::Uefi)
        );
        let legacy = SAMPLE
            .replace("1.20-linux", "1.14-linux")
            .replace(r#"<Platform architecture="x86"><CPU count="3"/><x86><CPU/></x86></Platform>"#, "")
            .replace("<Hardware>", "<Hardware><CPU/>")
            .replace(r#"<Firmware type="EFI"/>"#, "");
        let m = read(legacy.as_bytes()).unwrap().settings;
        assert_eq!((m.cpus, m.firmware), (1, Firmware::Bios));
        let current = SAMPLE.replace("http://www.innotek.de/VirtualBox-settings", "http://www.virtualbox.org/");
        assert_eq!(read(current.as_bytes()).unwrap().settings.name, "Legacy VM");
        assert!(read(SAMPLE.replace("innotek.de", "example.invalid").as_bytes()).is_err());
    }

    #[test]
    fn rejects_nonlocal_unmatched_and_non_cold_inputs() {
        for (before, after) in [
            ("Old Disk.vdi", "../disk.vdi"),
            ("Old Disk.vdi", "/tmp/disk.vdi"),
            ("Old Disk.vdi", "https://example.invalid/disk.vdi"),
            ("Old Disk.vdi", "C:\\disk.vdi"),
            ("architecture=\"x86\"", "architecture=\"ARM\""),
            ("<Machine", "<Machine stateFile=\"saved.sav\""),
            ("</Hardware>", "<Snapshot/></Hardware>"),
            ("format=\"VDI\"", "format=\"RAW\""),
            ("type=\"Normal\"/>", "type=\"Normal\"><HardDisk/></HardDisk>"),
            ("type=\"DVD\"/>", "type=\"DVD\"><HostDrive src=\"/dev/dvd\"/></AttachedDevice>"),
            ("<Image uuid=\"{e416031d", "<Image uuid=\"{f416031d"),
        ] {
            assert!(read(SAMPLE.replace(before, after).as_bytes()).is_err(), "{after}");
        }
    }
}
