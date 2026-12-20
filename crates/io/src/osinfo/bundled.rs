//! Read the original upstream archive as a separate, packaged data resource.
use super::{EXCESS, MAX_BYTES, MAX_ENTRIES, MAX_FILE, Reference, extend, parse};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
};

const SNAPSHOT: &str = "osinfo-db-20260812";
const ARCHIVE: &str = "osinfo-db-20260812.tar.xz";
const SHA256: &str = "f13ed6e1e480b5266d39cad7f0010febdf0265dfc45579de2fb34543bc6b35de";
const SIZE: u64 = 176_388;

/// Read the catalog shipped with the build. No network or inventory access.
pub fn bundled() -> Result<Vec<Reference>, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = open_bundled(&executable).map_err(|e| format!("Could not open the bundled ISO catalog: {e}"))?;
    read_archive(&verify(file)?)
}

fn resource_dir(executable: &Path) -> Option<PathBuf> {
    let parent = executable.parent()?;
    let contents = parent.parent()?;
    (parent.ends_with("MacOS") && contents.ends_with("Contents")).then(|| contents.join("Resources").join("osinfo-db"))
}

fn open_bundled(executable: &Path) -> io::Result<File> {
    if let Some(dir) = resource_dir(executable) {
        return File::open(dir.join(ARCHIVE));
    }
    if let Some(parent) = executable.parent() {
        match File::open(parent.join("osinfo-db").join(ARCHIVE)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            result => return result,
        }
    }
    // Cargo builds from source can read the same pinned data directly from the checkout.
    File::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("osinfo-db").join(ARCHIVE))
}

fn verify(source: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    crate::catalog::transfer(source, &mut bytes, SIZE, SHA256, "Checking catalog", &mut |_, _, _| true)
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
    fn packaged_catalog_loads_without_an_inventory_or_cache() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("BoxCraft.app").join("Contents");
        let executable = app.join("MacOS").join("boxcraft");
        assert_eq!(open_bundled(&executable).unwrap_err().kind(), io::ErrorKind::NotFound);
        let resources = app.join("Resources").join("osinfo-db");
        std::fs::create_dir_all(&resources).unwrap();
        let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("osinfo-db").join(ARCHIVE);
        std::fs::copy(shipped, resources.join(ARCHIVE)).unwrap();
        let rows = read_archive(&verify(open_bundled(&executable).unwrap()).unwrap()).unwrap();
        assert!(rows.len() > 1_000);
        assert!(rows.iter().any(|row| row.name.contains("Fedora") && row.url.ends_with(".iso")));
    }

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
