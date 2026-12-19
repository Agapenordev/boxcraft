//! Read only the El Torito boot record and first catalog sector. Unsupported layouts,
//! including extended catalogs, produce no suggestion. Never execute a boot entry.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const BLOCK: u64 = 2048;

#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, serde::Serialize)]
pub struct BootModes {
    pub bios: bool,
    pub uefi: bool,
}

/// Report x86 BIOS and EFI platform hints for optical media. EFI entries alone do
/// not identify a CPU architecture. Only a pinned image can enable autoinstall.
pub fn boot_modes(path: &Path) -> Option<BootModes> {
    if !path.is_file() {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut block = [0; BLOCK as usize];
    file.seek(SeekFrom::Start(17 * BLOCK)).ok()?;
    file.read_exact(&mut block).ok()?;
    if !block.starts_with(b"\0CD001\x01EL TORITO SPECIFICATION") || !block[30..39].iter().all(|&b| b == 0 || b == b' ')
    {
        return None;
    }
    let lba = u32::from_le_bytes(block[71..75].try_into().ok()?);
    if lba < 18 {
        return None;
    }
    file.seek(SeekFrom::Start(u64::from(lba) * BLOCK)).ok()?;
    file.read_exact(&mut block).ok()?;
    parse_catalog(&block, size)
}

fn parse_catalog(block: &[u8; BLOCK as usize], size: u64) -> Option<BootModes> {
    let mut entries = block.as_chunks::<32>().0.iter();
    let validation = entries.next()?;
    let checksum = validation.as_chunks::<2>().0.iter().fold(0u16, |n, b| n.wrapping_add(u16::from_le_bytes(*b)));
    if validation[0] != 1 || !validation.ends_with(&[0x55, 0xaa]) || checksum != 0 {
        return None;
    }
    let mut modes = BootModes::default();
    let mut record = |platform, entry: &[u8; 32]| {
        if entry[0] == 0 {
            return Some(());
        } // marked as non-bootable
        if entry[0] != 0x88 {
            return None;
        }
        let lba = u32::from_le_bytes(entry[8..12].try_into().ok()?);
        let sectors = u16::from_le_bytes([entry[6], entry[7]]).max(1);
        if lba < 18 || u64::from(lba) * BLOCK + u64::from(sectors) * 512 > size {
            return None;
        }
        match platform {
            0 => modes.bios = true,
            0xef => modes.uefi = true,
            _ => {}
        }
        Some(())
    };
    record(validation[1], entries.next()?)?;
    let mut section = entries.next()?;
    if section != &[0; 32] {
        loop {
            let count = u16::from_le_bytes([section[2], section[3]]);
            if !matches!(section[0], 0x90 | 0x91) || count == 0 {
                return None;
            }
            for _ in 0..count {
                record(section[1], entries.next()?)?;
            }
            if section[0] == 0x91 {
                break;
            }
            section = entries.next()?;
        }
    }
    (modes.bios || modes.uefi).then_some(modes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bootable() -> [u8; 2048] {
        let mut catalog = [0; 2048];
        catalog[0] = 1;
        catalog[28..32].copy_from_slice(&[0xaa, 0x55, 0x55, 0xaa]);
        catalog[32] = 0x88;
        catalog[38] = 4;
        catalog[40] = 20;
        catalog
    }

    #[test]
    fn bios_efi_and_mixed_hints() {
        let mut data = bootable();
        assert_eq!(parse_catalog(&data, 24 * BLOCK), Some(BootModes { bios: true, uefi: false }));
        data[64..68].copy_from_slice(&[0x91, 0xef, 1, 0]);
        data[96] = 0x88;
        data[104] = 21;
        assert_eq!(parse_catalog(&data, 24 * BLOCK), Some(BootModes { bios: true, uefi: true }));
        data[32] = 0;
        assert_eq!(parse_catalog(&data, 24 * BLOCK), Some(BootModes { bios: false, uefi: true }));
    }

    #[test]
    fn malformed_catalog_returns_no_hint() {
        for (byte, value) in [(0, 2), (12, 1), (30, 0), (32, 0), (40, 0), (40, 24), (38, 17), (64, 0x90)] {
            let mut data = bootable();
            data[byte] = value;
            assert_eq!(parse_catalog(&data, 24 * BLOCK), None);
        }
        let mut data = bootable();
        data[64..68].copy_from_slice(&[0x91, 0xef, 0xff, 0xff]);
        assert_eq!(parse_catalog(&data, 24 * BLOCK), None);
    }

    #[test]
    fn follows_only_an_in_bounds_catalog_pointer() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("test.iso");
        let mut image = vec![0; 24 * 2048];
        let record = 17 * 2048;
        image[record..record + 30].copy_from_slice(b"\0CD001\x01EL TORITO SPECIFICATION");
        image[record + 71] = 19;
        image[19 * 2048..20 * 2048].copy_from_slice(&bootable());
        std::fs::write(&path, &image).unwrap();
        assert_eq!(boot_modes(&path), Some(BootModes { bios: true, uefi: false }));
        image[record + 71..record + 75].fill(0xff);
        std::fs::write(&path, image).unwrap();
        assert_eq!(boot_modes(&path), None);
    }
}
