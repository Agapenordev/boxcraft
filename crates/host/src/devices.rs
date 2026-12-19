//! Explicit one-session assignments. Never bind a PCI device or change permissions.
use serde::Serialize;
#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct Device {
    pub id: String,
    pub label: String,
    pub gpu: bool,
    pub blocked: Option<String>,
}

#[derive(Default, Debug, Clone)]
pub struct Passthrough {
    pub usb: Option<String>,
    pub gpu: Option<String>,
}

impl Passthrough {
    pub fn is_empty(&self) -> bool {
        self.usb.is_none() && self.gpu.is_none()
    }
    pub(crate) fn validate(&self, inventory: &[Device]) -> Result<(), String> {
        for (id, gpu) in [(&self.usb, false), (&self.gpu, true)] {
            let Some(id) = id else { continue };
            let d = inventory
                .iter()
                .find(|d| d.gpu == gpu && d.id == *id)
                .ok_or("Device unavailable. Refresh the hardware list.")?;
            if let Some(reason) = &d.blocked {
                return Err(reason.clone());
            }
        }
        Ok(())
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn devices() -> Vec<Device> {
    Vec::new()
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn devices() -> Vec<Device> {
    use std::fs;
    use std::path::Path;
    fn value(path: &Path, key: &str) -> String {
        fs::read_to_string(path.join(key)).unwrap_or_default().trim().to_owned()
    }
    fn driver(path: &Path) -> Option<String> {
        Some(fs::read_link(path.join("driver")).ok()?.file_name()?.to_string_lossy().into_owned())
    }
    let mut list = Vec::new();
    let usb = Path::new("/sys/bus/usb/devices");
    for item in fs::read_dir(usb).into_iter().flatten().flatten() {
        let path = item.path();
        let Ok(bus) = value(&path, "busnum").parse::<u16>() else { continue };
        let Ok(addr) = value(&path, "devnum").parse::<u16>() else { continue };
        let vid = value(&path, "idVendor");
        let pid = value(&path, "idProduct");
        if ![&vid, &pid].iter().all(|id| id.len() == 4 && id.bytes().all(|c| c.is_ascii_hexdigit()))
            || value(&path, "bDeviceClass") == "09"
        {
            continue;
        }
        let interfaces: Vec<_> = fs::read_dir(&path)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(':'))
            .map(|e| value(&e.path(), "bInterfaceClass"))
            .collect();
        let expected = value(&path, "bNumInterfaces").parse::<usize>().ok();
        let blocked =
            if interfaces.is_empty() || Some(interfaces.len()) != expected || interfaces.iter().any(|c| c.len() != 2) {
                Some("Unable to verify USB interfaces".into())
            } else if interfaces.iter().any(|c| matches!(c.as_str(), "03" | "08" | "09")) {
                Some("Input, storage and hub interfaces are protected".into())
            } else if !Path::new(&format!("/dev/bus/usb/{bus:03}/{addr:03}")).exists() {
                Some("USB node unavailable".into())
            } else {
                None
            };
        list.push(Device {
            id: format!("{bus}:{addr}:{vid}:{pid}"),
            label: value(&path, "product"),
            gpu: false,
            blocked,
        });
    }
    for item in fs::read_dir("/sys/bus/pci/devices").into_iter().flatten().flatten() {
        let path = item.path();
        if !value(&path, "class").starts_with("0x03") {
            continue;
        }
        let group = fs::canonicalize(path.join("iommu_group")).ok();
        let alone = fs::read_dir(path.join("iommu_group/devices"))
            .is_ok_and(|mut entries| entries.next().is_some_and(|e| e.is_ok()) && entries.next().is_none());
        let blocked = if value(&path, "boot_vga") != "0" {
            Some("Primary or unverified display".into())
        } else if group.is_none() || !alone {
            Some("Requires a dedicated IOMMU group".into())
        } else if driver(&path).as_deref() != Some("vfio-pci") {
            Some("Requires a spare GPU already bound to vfio-pci".into())
        } else if !group.as_ref().and_then(|p| p.file_name()).is_some_and(|g| Path::new("/dev/vfio").join(g).exists()) {
            Some("Missing VFIO device".into())
        } else {
            None
        };
        list.push(Device {
            id: item.file_name().to_string_lossy().into_owned(),
            label: format!("GPU {} {}", value(&path, "vendor"), value(&path, "device")),
            gpu: true,
            blocked,
        });
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

#[test]
fn unknown_or_protected_devices_are_refused() {
    let usb = Passthrough { usb: Some("3:7:aaaa:0001".into()), gpu: None };
    assert!(usb.validate(&[]).is_err());
    let item = Device {
        id: usb.usb.clone().unwrap(),
        label: "keyboard".into(),
        gpu: false,
        blocked: Some("protected".into()),
    };
    assert!(usb.validate(&[item]).is_err());
}
