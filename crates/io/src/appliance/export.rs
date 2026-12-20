//! A descriptor-first single-disk OVF appliance in a POSIX ustar archive.
use crate::Error;
use boxcraft_model::{Architecture, Definition};
use std::io::{self, Read, Write};

pub(crate) const DESCRIPTOR_NAME: &str = "appliance.ovf";
pub(crate) const DISK_NAME: &str = "disk.vmdk";
const MAX_USTAR_MEMBER: u64 = 0o77_777_777_777;

pub(crate) fn descriptor(config: &Definition, arch: Architecture, capacity: u64, length: u64) -> Result<String, Error> {
    let kind = match arch {
        Architecture::X86 => "Other",
        Architecture::X86_64 => "Other_64",
        _ => return Err(Error::Appliance("OVA export supports x86 and x86-64 guests")),
    };
    if !config.name.chars().chain(config.guest.chars()).all(craft_xml::is_xml_char) {
        return Err(Error::Appliance("The machine or guest name contains a character XML cannot represent"));
    }
    let name = craft_xml::esc(&config.name);
    let guest = craft_xml::esc(&config.guest);
    let cpus = config.cpus;
    let memory = config.memory_mib;
    // OVF 1.x: CPU (3), memory (4), IDE (5), disk (17). A VirtualBox
    // guest-type hint distinguishes a 32-bit and 64-bit BIOS guest.
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Envelope xmlns="http://schemas.dmtf.org/ovf/envelope/1"
          xmlns:ovf="http://schemas.dmtf.org/ovf/envelope/1"
          xmlns:vssd="http://schemas.dmtf.org/wbem/wscim/1/cim-schema/2/CIM_VirtualSystemSettingData"
          xmlns:rasd="http://schemas.dmtf.org/wbem/wscim/1/cim-schema/2/CIM_ResourceAllocationSettingData"
          xmlns:vbox="http://www.virtualbox.org/ovf/machine">
  <References><File ovf:id="file1" ovf:href="{DISK_NAME}" ovf:size="{length}"/></References>
  <DiskSection>
    <Info>Virtual disks</Info>
    <Disk ovf:diskId="disk1" ovf:fileRef="file1" ovf:capacity="{capacity}" ovf:capacityAllocationUnits="byte"
          ovf:format="http://www.vmware.com/interfaces/specifications/vmdk.html#streamOptimized"/>
  </DiskSection>
  <VirtualSystem ovf:id="boxcraft-vm">
    <Info>Powered-off x86 machine for BIOS boot</Info>
    <Name>{name}</Name>
    <OperatingSystemSection ovf:id="1">
      <Info>Guest operating system</Info>
      <Description>{guest}</Description>
      <vbox:OSType ovf:required="false">{kind}</vbox:OSType>
    </OperatingSystemSection>
    <VirtualHardwareSection>
      <Info>Virtual hardware</Info>
      <System>
        <vssd:ElementName>Virtual Hardware Family</vssd:ElementName>
        <vssd:InstanceID>0</vssd:InstanceID>
        <vssd:VirtualSystemIdentifier>boxcraft-vm</vssd:VirtualSystemIdentifier>
        <vssd:VirtualSystemType>virtualbox-2.2</vssd:VirtualSystemType>
      </System>
      <Item>
        <rasd:AllocationUnits>count</rasd:AllocationUnits>
        <rasd:ElementName>Virtual CPUs</rasd:ElementName>
        <rasd:InstanceID>1</rasd:InstanceID>
        <rasd:ResourceType>3</rasd:ResourceType>
        <rasd:VirtualQuantity>{cpus}</rasd:VirtualQuantity>
      </Item>
      <Item>
        <rasd:AllocationUnits>byte * 2^20</rasd:AllocationUnits>
        <rasd:ElementName>Memory</rasd:ElementName>
        <rasd:InstanceID>2</rasd:InstanceID>
        <rasd:ResourceType>4</rasd:ResourceType>
        <rasd:VirtualQuantity>{memory}</rasd:VirtualQuantity>
      </Item>
      <Item>
        <rasd:Address>0</rasd:Address>
        <rasd:ElementName>IDE Controller</rasd:ElementName>
        <rasd:InstanceID>3</rasd:InstanceID>
        <rasd:ResourceSubType>PIIX4</rasd:ResourceSubType>
        <rasd:ResourceType>5</rasd:ResourceType>
      </Item>
      <Item>
        <rasd:AddressOnParent>0</rasd:AddressOnParent>
        <rasd:ElementName>Virtual Disk</rasd:ElementName>
        <rasd:HostResource>ovf:/disk/disk1</rasd:HostResource>
        <rasd:InstanceID>4</rasd:InstanceID>
        <rasd:Parent>3</rasd:Parent>
        <rasd:ResourceType>17</rasd:ResourceType>
      </Item>
    </VirtualHardwareSection>
  </VirtualSystem>
</Envelope>
"#
    ))
}

pub(crate) fn write_archive(mut output: impl Write, ovf: &[u8], image: impl Read, length: u64) -> Result<(), Error> {
    if length == 0 || length > MAX_USTAR_MEMBER {
        return Err(Error::Appliance("The compressed VMDK exceeds the OVA ustar member limit"));
    }
    member(&mut output, DESCRIPTOR_NAME, ovf, ovf.len() as u64)?;
    member(&mut output, DISK_NAME, image, length)?;
    output.write_all(&[0; 1024])?;
    Ok(())
}

// craft-tar currently reads archives. Write only the fixed regular-file names
// above, with no extensions or variable owner, path, or device data.
fn member(out: &mut impl Write, name: &str, content: impl Read, length: u64) -> Result<(), Error> {
    let mut header = [0; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(b"0000600\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(format!("{length:011o}\0").as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..265].copy_from_slice(b"ustar\x0000");
    let sum = header.iter().map(|&b| u32::from(b)).sum::<u32>();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    out.write_all(&header)?;
    if io::copy(&mut content.take(length), out)? != length {
        return Err(Error::Appliance("The staged OVA member was truncated"));
    }
    out.write_all(&[0; 512][..((512 - length % 512) % 512) as usize])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn archive_has_an_escaped_descriptor_and_exact_disk_range() {
        let config = Definition {
            name: "Lab < A & B >".into(),
            guest: "Linux & BSD".into(),
            cpus: 3,
            memory_mib: 3072,
            ..Definition::default()
        };
        let bytes = [17; 512];
        let ovf = descriptor(&config, Architecture::X86_64, 4096, bytes.len() as u64).unwrap();
        let mut archive = Vec::new();
        write_archive(&mut archive, ovf.as_bytes(), bytes.as_slice(), bytes.len() as u64).unwrap();
        let (desc, offset, len) = super::super::raw::ova(&mut Cursor::new(&archive)).unwrap();
        assert_eq!(desc.name, config.name);
        assert_eq!(desc.capacity, Some(4096));
        assert_eq!(desc.file, DISK_NAME);
        assert_eq!(&archive[offset as usize..][..len as usize], &bytes);
        assert!(ovf.contains("<vbox:OSType ovf:required=\"false\">Other_64</vbox:OSType>"));
        assert!(ovf.contains("<rasd:VirtualQuantity>3</rasd:VirtualQuantity>"));
        assert!(ovf.contains("<rasd:VirtualQuantity>3072</rasd:VirtualQuantity>"));
        assert!(write_archive(Vec::new(), ovf.as_bytes(), &[][..], MAX_USTAR_MEMBER + 1).is_err());
        assert!(write_archive(Vec::new(), ovf.as_bytes(), &bytes[..2], bytes.len() as u64).is_err());
    }
}
