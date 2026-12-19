//! Fetch the pinned upstream metadata archive. Never extract it onto disk.
use super::{EXCESS, MAX_BYTES, MAX_ENTRIES, MAX_FILE, Reference, extend, parse};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::Path,
    time::Duration,
};

const SNAPSHOT: &str = "osinfo-db-20260812";
const URL: &str = "https://gitlab.com/libosinfo/osinfo-db/-/releases/v20260812/downloads/osinfo-db-20260812.tar.xz";
const SHA256: &str = "f13ed6e1e480b5266d39cad7f0010febdf0265dfc45579de2fb34543bc6b35de";
const SIZE: u64 = 176_388;

pub fn fetch(cache_dir: &Path) -> Result<Vec<Reference>, String> {
    let path = cache_dir.join(format!("{SNAPSHOT}.tar.xz"));
    if path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == SIZE)
        && let Ok(file) = File::open(&path)
        && let Ok(bytes) = verify(file)
    {
        return read_archive(&bytes);
    }
    let config = ureq::Agent::config_builder().https_only(true).timeout_global(Some(Duration::from_secs(25))).build();
    let response = ureq::Agent::new_with_config(config).get(URL).call().map_err(|e| e.to_string())?;
    if response.status() != 200 {
        return Err("The server did not return a complete catalog.".into());
    }
    let bytes = verify(response.into_body().into_reader())?;
    let rows = read_archive(&bytes)?;
    // A read-only or otherwise unavailable cache should not hide a usable catalog.
    if fs::create_dir_all(cache_dir).is_ok()
        && let Ok(mut temp) = tempfile::NamedTempFile::new_in(cache_dir)
        && temp.write_all(&bytes).is_ok()
        && temp.as_file().sync_all().is_ok()
    {
        let _ = temp.persist(&path);
    }
    Ok(rows)
}

fn verify(source: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    crate::catalog::transfer(source, &mut bytes, SIZE, SHA256, "Downloading catalog", &mut |_, _, _| true)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

#[derive(Default)]
struct LimitedOutput(Vec<u8>);

impl Write for LimitedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_BYTES.saturating_sub(self.0.len()) {
            return Err(io::Error::other(EXCESS));
        }
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn read_archive(bytes: &[u8]) -> Result<Vec<Reference>, String> {
    let mut output = LimitedOutput::default();
    lzma_rs::xz_decompress(&mut Cursor::new(bytes), &mut output).map_err(|e| e.to_string())?;
    let tar = output.0;
    let listing = craft_tar::tar(&tar, MAX_ENTRIES)
        .filter(|x| x.complete && !x.truncated && x.stop_reason.is_none())
        .ok_or("Incomplete or oversized catalog archive.")?;
    let mut result = BTreeMap::new();
    for member in listing.members {
        let mut parts = member.name.split('/');
        if parts.next() != Some(SNAPSHOT) || parts.next() != Some("os") {
            continue;
        }
        let (Some(vendor), Some(file), None) = (parts.next(), parts.next(), parts.next()) else { continue };
        if vendor.is_empty()
            || matches!(vendor, "." | "..")
            || !file.ends_with(".xml")
            || member.kind != craft_tar::MemberKind::File
        {
            continue;
        }
        let start = usize::try_from(member.data_offset).map_err(|_| EXCESS)?;
        let len = usize::try_from(member.size).map_err(|_| EXCESS)?;
        if len > MAX_FILE {
            return Err(EXCESS.into());
        }
        let data = start.checked_add(len).and_then(|end| tar.get(start..end)).ok_or("Invalid catalog entry.")?;
        extend(&mut result, parse(data)?)?;
    }
    if result.is_empty() {
        return Err("The upstream catalog has no supported installer references.".into());
    }
    Ok(result.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unpinned_input_before_decompression() {
        assert!(verify(&b"not the upstream catalog"[..]).is_err());
        assert!(verify(Cursor::new(vec![0u8; SIZE as usize])).is_err());
    }

    #[test]
    fn bounds_expansion_and_rejects_malformed_xz() {
        let mut output = LimitedOutput(vec![0u8; MAX_BYTES]);
        assert!(output.write(b"x").is_err());
        assert!(read_archive(b"not an xz archive").is_err());
    }
}
