use boxcraft_io::inspect;
use std::fs;

const DESCRIPTOR: &str = r#"<Envelope xmlns="http://schemas.dmtf.org/ovf/envelope/1" xmlns:x="http://schemas.dmtf.org/ovf/envelope/1">
  <DiskSection><Disk/></DiskSection>
  <NetworkSection><Network/></NetworkSection>
  <VirtualSystemCollection><VirtualSystem><Name>One &amp; Two</Name><Devices><Network/></Devices></VirtualSystem>
  <VirtualSystem x:id="three"/></VirtualSystemCollection>
</Envelope>"#;

#[test]
fn namespace_aware_appliance_preview() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.ovf");
    fs::write(&path, DESCRIPTOR).unwrap();
    let preview = inspect(&path).unwrap();
    assert_eq!(preview.systems, ["One & Two", "three"]);
    assert_eq!((preview.networks, preview.disks), (1, 1));
}

#[test]
fn reject_wrong_namespace_dtd_truncation_and_oversized_input() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.ovf");
    for data in [
        DESCRIPTOR.replace("schemas.dmtf.org", "other.example"),
        format!("<!DOCTYPE Envelope>{DESCRIPTOR}"),
        DESCRIPTOR.replace("</Envelope>", ""),
        " ".repeat(4 * 1024 * 1024 + 1) + DESCRIPTOR,
    ] {
        fs::write(&path, data).unwrap();
        assert!(inspect(&path).is_err());
    }
}

#[test]
fn ova_previews_only_the_first_regular_descriptor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.ova");
    let mut archive = vec![0u8; 2048];
    archive[..8].copy_from_slice(b"test.ovf");
    archive[124..136].copy_from_slice(format!("{:011o}\0", DESCRIPTOR.len()).as_bytes());
    archive[512..512 + DESCRIPTOR.len()].copy_from_slice(DESCRIPTOR.as_bytes());
    for kind in *b"02" {
        archive[156] = kind;
        archive[148..156].fill(b' ');
        let sum: u32 = archive[..512].iter().copied().map(u32::from).sum();
        archive[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        fs::write(&path, &archive).unwrap();
        if kind == b'0' {
            assert_eq!(inspect(&path).unwrap().systems.len(), 2);
        } else {
            assert!(inspect(&path).is_err());
        }
    }
    fs::write(&path, &archive[..255]).unwrap();
    assert!(inspect(&path).is_err());
}
