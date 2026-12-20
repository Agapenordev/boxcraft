//! Fixed VHD per Microsoft's Virtual Hard Disk Image Format Specification.
//! Read only the original payload; do not interpret dynamic or parent metadata.
use super::{Error, raw::MAX_DISK};
use std::io::{Read, Seek, SeekFrom, Take};

const FOOTER: usize = 512;
const BAD: Error = Error::Appliance("Malformed or unsupported fixed VHD disk");

pub(crate) fn open<R: Read + Seek>(mut file: R, length: u64) -> Result<(u64, Take<R>), Error> {
    let end = length.checked_sub(FOOTER as u64).ok_or(BAD)?;
    let mut footer = [0; FOOTER];
    file.seek(SeekFrom::Start(end))?;
    file.read_exact(&mut footer)?;
    let word = |i| u32::from_be_bytes(footer[i..i + 4].try_into().unwrap());
    let wide = |i| u64::from_be_bytes(footer[i..i + 8].try_into().unwrap());
    if &footer[..8] != b"conectix" {
        return Err(BAD);
    }
    match word(60) {
        2 => (),
        3 => return Err(Error::Appliance("Dynamically allocated VHD import is not supported yet")),
        4 => return Err(Error::Appliance("Differencing VHD disks cannot be imported; flatten the disk first")),
        _ => return Err(BAD),
    }
    let capacity = wide(48);
    let sum = footer[..64].iter().chain(&footer[68..]).map(|&b| u32::from(b)).sum::<u32>();
    if word(8) & !3 != 0
        || word(8) & 2 == 0
        || word(12) != 0x0001_0000
        || wide(16) != u64::MAX
        || capacity != end
        || capacity == 0
        || capacity > MAX_DISK
        || !capacity.is_multiple_of(512)
        || word(64) != !sum
    {
        return Err(BAD);
    }
    file.seek(SeekFrom::Start(0))?;
    Ok((capacity, file.take(capacity)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn image(kind: u32, size: u64) -> Vec<u8> {
        let mut image = vec![93; 1024];
        let mut footer = [0; FOOTER];
        footer[..8].copy_from_slice(b"conectix");
        footer[8..12].copy_from_slice(&2_u32.to_be_bytes());
        footer[12..16].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
        footer[16..24].copy_from_slice(&u64::MAX.to_be_bytes());
        footer[40..48].copy_from_slice(&size.to_be_bytes());
        footer[48..56].copy_from_slice(&size.to_be_bytes());
        footer[60..64].copy_from_slice(&kind.to_be_bytes());
        let checksum = !footer.iter().map(|&b| u32::from(b)).sum::<u32>();
        footer[64..68].copy_from_slice(&checksum.to_be_bytes());
        image.extend(footer);
        image
    }

    fn parse(image: &[u8]) -> Result<(u64, Take<Cursor<&[u8]>>), Error> {
        open(Cursor::new(image), image.len() as u64)
    }

    #[test]
    fn streams_payload_without_footer() {
        let image = image(2, 1024);
        let (capacity, mut disk) = parse(&image).unwrap();
        let mut contents = Vec::new();
        disk.read_to_end(&mut contents).unwrap();
        assert_eq!(capacity, 1024);
        assert_eq!(contents, vec![93; 1024]);
    }

    #[test]
    fn refuses_dynamic_linked_truncated_and_corrupt_images() {
        assert!(parse(&image(3, 1024)).is_err());
        assert!(parse(&image(4, 1024)).is_err());
        assert!(parse(&image(2, 1536)).is_err());
        assert!(parse(&image(2, 1024)[..1535]).is_err());
        let mut broken = image(2, 1024);
        broken[1535] = 1;
        assert!(parse(&broken).is_err());
    }
}
