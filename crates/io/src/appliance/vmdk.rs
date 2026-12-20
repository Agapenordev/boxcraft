//! Adapt a single self-contained sparse VMDK to raw guest sectors.
//! The upstream decoder receives a bounded block device, never a filename.
use super::raw::{MAX_DISK, basename};
use crate::Error;
use fs_core::BlockRead;
use img_vmdk::{SparseHeader, VmdkReader};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

const SECTOR: u64 = 512;
const BAD_VMDK: Error = Error::Appliance("Expected a standalone sparse VMDK with bounded geometry");

struct Region {
    file: Mutex<File>,
    offset: u64,
    size: u64,
    header: [u8; SECTOR as usize],
    footer: Option<(u64, [u8; SECTOR as usize])>,
}

impl BlockRead for Region {
    fn size_bytes(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> fs_core::Result<()> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|end| *end <= self.size)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Read outside the VMDK member"))?;
        let mut file = self.file.lock().map_err(|_| io::Error::other("VMDK input lock poisoned"))?;
        file.seek(SeekFrom::Start(self.offset + offset))?;
        file.read_exact(buf)?;
        // Keep the geometry validated in preflight stable even if a different
        // process changes the original file before the upstream reader opens.
        for (start, bytes) in std::iter::once((0, &self.header)).chain(self.footer.as_ref().map(|(at, b)| (*at, b))) {
            let left = start.max(offset);
            let right = end.min(start + SECTOR);
            if left < right {
                buf[(left - offset) as usize..(right - offset) as usize]
                    .copy_from_slice(&bytes[(left - start) as usize..(right - start) as usize]);
            }
        }
        Ok(())
    }
}

pub(crate) struct Decoder {
    reader: VmdkReader,
    position: u64,
}

fn checked_header(bytes: &[u8; SECTOR as usize], size: u64) -> Result<SparseHeader, Error> {
    let header = SparseHeader::parse(bytes).map_err(|_| BAD_VMDK)?;
    if header.capacity == 0
        || header.capacity > MAX_DISK / SECTOR
        || !(8..=4096).contains(&header.grain_size)
        || header.num_gtes_per_gt != 512
        || !(1..=128).contains(&header.descriptor_size)
        || header.descriptor_offset == 0
        || header.descriptor_offset.checked_add(header.descriptor_size).is_none_or(|end| end > size / SECTOR)
    {
        return Err(BAD_VMDK);
    }
    Ok(header)
}

impl Decoder {
    pub(crate) fn open(file: File, offset: u64, size: u64, capacity: Option<u64>) -> Result<Self, Error> {
        Self::open_region(file, offset, size, capacity, false)
    }

    pub(crate) fn open_standalone(file: File, size: u64) -> Result<Self, Error> {
        Self::open_region(file, 0, size, None, true)
    }

    fn open_region(
        mut file: File,
        offset: u64,
        size: u64,
        capacity: Option<u64>,
        allow_uncompressed: bool,
    ) -> Result<Self, Error> {
        if !(3 * SECTOR..=MAX_DISK).contains(&size)
            || !size.is_multiple_of(SECTOR)
            || offset.checked_add(size).is_none_or(|end| end > file.metadata().map_or(0, |md| md.len()))
        {
            return Err(BAD_VMDK);
        }
        let mut primary = [0; SECTOR as usize];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut primary)?;
        let header = checked_header(&primary, size)?;
        if !header.is_stream_optimized() && (!allow_uncompressed || header.gd_offset == u64::MAX) {
            return Err(BAD_VMDK);
        }
        let bytes = header.capacity * SECTOR;
        if capacity.is_some_and(|declared| declared != bytes) {
            return Err(Error::Appliance("VMDK capacity does not match the OVF descriptor"));
        }
        let footer = if header.gd_offset == u64::MAX {
            let at = size - 2 * SECTOR;
            let mut footer = [0; SECTOR as usize];
            file.seek(SeekFrom::Start(offset + at))?;
            file.read_exact(&mut footer)?;
            let parsed = checked_header(&footer, size)?;
            if !parsed.is_stream_optimized()
                || parsed.gd_offset == u64::MAX
                || parsed.capacity != header.capacity
                || parsed.grain_size != header.grain_size
            {
                return Err(BAD_VMDK);
            }
            Some((at, footer))
        } else {
            None
        };
        let reader = VmdkReader::open_on_device(Arc::new(Region {
            file: Mutex::new(file),
            offset,
            size,
            header: primary,
            footer,
        }))
        .map_err(io::Error::other)?;
        let desc = reader.descriptor();
        let [extent] = desc.extents.as_slice() else { return Err(BAD_VMDK) };
        let expected_type = if header.is_stream_optimized() { "streamOptimized" } else { "monolithicSparse" };
        if desc.create_type != expected_type || reader.virtual_size() != bytes {
            return Err(BAD_VMDK);
        }
        // The established reader already refuses backing parents and split
        // disks. Reject a nonlocal embedded extent name as well, even though
        // this block-device API cannot resolve names in the first place.
        basename(&extent.filename)?;
        Ok(Self { reader, position: 0 })
    }

    pub(crate) fn virtual_size(&self) -> u64 {
        self.reader.virtual_size()
    }
}

impl Read for Decoder {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = (buf.len() as u64).min(self.virtual_size() - self.position) as usize;
        if count != 0 {
            self.reader.read_at(self.position, &mut buf[..count]).map_err(io::Error::other)?;
            self.position += count as u64;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use img_vmdk::header::offsets;
    use std::io::Write;

    fn stream_fixture(extents: &str, parent: &str, oversized: bool) -> Vec<u8> {
        const GRAIN: usize = 64 * 1024;
        let compressed = {
            let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(&vec![0x5a; GRAIN]).unwrap();
            encoder.finish().unwrap()
        };
        let desc = format!(
            "# Disk DescriptorFile\nversion=1\nCID=12345678\n{parent}\ncreateType=\"streamOptimized\"\n{extents}\n"
        );
        let mut data = vec![0; 8 * SECTOR as usize];
        let h = &mut data[..SECTOR as usize];
        h[..4].copy_from_slice(b"KDMV");
        h[offsets::VERSION..][..4].copy_from_slice(&3_u32.to_le_bytes());
        h[offsets::FLAGS..][..4].copy_from_slice(&0x30001_u32.to_le_bytes());
        h[offsets::CAPACITY..][..8].copy_from_slice(&256_u64.to_le_bytes());
        h[offsets::GRAIN_SIZE..][..8].copy_from_slice(&(if oversized { 8192_u64 } else { 128 }).to_le_bytes());
        h[offsets::DESCRIPTOR_OFFSET..][..8].copy_from_slice(&1_u64.to_le_bytes());
        h[offsets::DESCRIPTOR_SIZE..][..8].copy_from_slice(&1_u64.to_le_bytes());
        h[offsets::NUM_GTES_PER_GT..][..4].copy_from_slice(&512_u32.to_le_bytes());
        h[offsets::GD_OFFSET..][..8].copy_from_slice(&2_u64.to_le_bytes());
        h[offsets::OVER_HEAD..][..8].copy_from_slice(&7_u64.to_le_bytes());
        h[73..77].copy_from_slice(b"\n \r\n");
        h[offsets::COMPRESS_ALGORITHM..][..2].copy_from_slice(&1_u16.to_le_bytes());
        data[512..][..desc.len()].copy_from_slice(desc.as_bytes());
        data[1024..][..4].copy_from_slice(&3_u32.to_le_bytes());
        data[1536..][..4].copy_from_slice(&7_u32.to_le_bytes());
        data[7 * 512 + 8..][..4].copy_from_slice(&(compressed.len() as u32).to_le_bytes());
        data[7 * 512 + 12..][..compressed.len()].copy_from_slice(&compressed);
        data
    }

    fn open(encoded: &[u8], size: usize, capacity: Option<u64>) -> Result<Decoder, Error> {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&[0x42; 512]).unwrap(); // Data before the VMDK, as in an OVA.
        file.write_all(encoded).unwrap();
        file.write_all(&[0x43; 512]).unwrap(); // The next archive member.
        Decoder::open(file, 512, size as u64, capacity)
    }

    #[test]
    fn staged_reader_decodes_compressed_and_sparse_grains_in_a_bounded_region() {
        let encoded = stream_fixture("RW 256 SPARSE \"Test disk.vmdk\"", "parentCID=ffffffff", false);
        let mut reader = open(&encoded, encoded.len(), Some(128 * 1024)).unwrap();
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len(), 128 * 1024);
        assert!(bytes[..64 * 1024].iter().all(|&b| b == 0x5a));
        assert!(bytes[64 * 1024..].iter().all(|&b| b == 0));
        assert!(open(&encoded, encoded.len(), Some(64 * 1024)).is_err());
        let mut truncated = open(&encoded, encoded.len() - 512, None).unwrap();
        assert!(truncated.read_to_end(&mut Vec::new()).is_err());
    }

    #[test]
    fn follows_a_valid_footer_directory_but_rejects_inconsistent_geometry() {
        let mut encoded = stream_fixture("RW 256 SPARSE \"disk.vmdk\"", "parentCID=ffffffff", false);
        let footer = encoded[..512].to_vec();
        let footer_at = encoded.len();
        encoded.extend_from_slice(&footer);
        encoded.extend_from_slice(&[0; 512]);
        encoded[offsets::GD_OFFSET..][..8].copy_from_slice(&u64::MAX.to_le_bytes());
        let mut reader = open(&encoded, encoded.len(), None).unwrap();
        let mut data = [0; 512];
        reader.read_exact(&mut data).unwrap();
        assert_eq!(data, [0x5a; 512]);
        encoded[footer_at + offsets::CAPACITY..][..8].copy_from_slice(&128_u64.to_le_bytes());
        assert!(open(&encoded, encoded.len(), None).is_err());
    }

    #[test]
    fn standalone_reads_monolithic_sparse_but_ovf_requires_stream_layout() {
        let encoded = stream_fixture("RW 256 SPARSE \"disk.vmdk\"", "parentCID=ffffffff", false);
        let mut plain = Vec::from(&encoded[..7 * 512]);
        plain.extend([0x23; 64 * 1024]);
        plain[offsets::VERSION..][..4].copy_from_slice(&1_u32.to_le_bytes());
        plain[offsets::FLAGS..][..4].copy_from_slice(&1_u32.to_le_bytes());
        plain[offsets::COMPRESS_ALGORITHM..][..2].fill(0);
        let start = plain.windows(b"streamOptimized".len()).position(|w| w == b"streamOptimized").unwrap();
        plain[start..start + b"monolithicSparse".len()].copy_from_slice(b"monolithicSparse");
        let end = start + b"monolithicSparse".len();
        let line = b"\"\nRW 256 SPARSE \"disk.vmdk\"\n";
        plain[end..512 * 2].fill(0);
        plain[end..end + line.len()].copy_from_slice(line);
        assert!(open(&plain, plain.len(), None).is_err());
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&plain).unwrap();
        let mut loader = Decoder::open_standalone(file, plain.len() as u64).unwrap();
        let mut bytes = Vec::new();
        loader.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len(), 128 * 1024);
        assert!(bytes[..64 * 1024].iter().all(|&b| b == 0x23));
        assert!(bytes[64 * 1024..].iter().all(|&b| b == 0));
    }

    #[test]
    fn refuses_parents_split_extents_nonlocal_names_and_large_geometry() {
        for (extents, parent, oversized) in [
            ("RW 256 SPARSE \"disk.vmdk\"", "parentCID=aa7766ff", false),
            ("RW 128 SPARSE \"disk.vmdk\"\nRW 128 SPARSE \"extra.vmdk\"", "parentCID=ffffffff", false),
            ("RW 256 SPARSE \"../disk.vmdk\"", "parentCID=ffffffff", false),
            ("RW 256 SPARSE \"disk.vmdk\"", "parentCID=ffffffff", true),
        ] {
            let encoded = stream_fixture(extents, parent, oversized);
            assert!(open(&encoded, encoded.len(), None).is_err(), "{extents}");
        }
    }
}
