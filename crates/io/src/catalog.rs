//! Curated, versioned sources. Only a catalog ID can initiate a transfer.
use boxcraft_model::Architecture;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[path = "images.rs"]
mod images;
pub use images::IMAGES;

/// Vendor-managed media from the GNOME Boxes recommendations that BoxCraft cannot pin.
pub const VENDOR_INSTALLERS: &[(&str, &str, &str)] = &[
    (
        "Red Hat Enterprise Linux",
        "Red Hat account and vendor download",
        "https://developers.redhat.com/products/rhel/download",
    ),
    (
        "Endless OS",
        "Vendor download with detached signature",
        "https://support.endlessos.org/en/installation/direct-download",
    ),
];

/// Rolling images go to publisher downloads rather than the pinned ISO downloader.
pub const NIGHTLY_INSTALLERS: &[(&str, &str, &str)] = &[
    ("GNOME OS Nightly", "Rolling nightly · Arm64 and x86-64", "https://os.gnome.org/"),
    ("KDE Linux Nightly", "Rolling nightly · x86-64 only", "https://files.kde.org/kde-linux/"),
];

#[derive(Serialize, Debug)]
pub struct Image {
    pub id: &'static str,
    pub name: &'static str,
    pub arch: Architecture,
    pub url: &'static str,
    pub download_size: u64,
    pub sha256: &'static str,
    pub filename: &'static str,
    pub iso_size: u64,
    pub iso_sha256: &'static str,
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Progress<'a> = dyn FnMut(&'static str, u64, u64) -> bool + 'a;

pub(crate) fn transfer(
    mut source: impl Read,
    mut target: impl Write,
    size: u64,
    digest: &str,
    phase: &'static str,
    progress: &mut Progress<'_>,
) -> Result<()> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    let mut n = 0;
    loop {
        if !progress(phase, n, size) {
            return Err("Cancelled".into());
        }
        let count = source.read(&mut buf)?;
        if count == 0 {
            break;
        }
        n += count as u64;
        if n > size {
            return Err("Image exceeds catalog size".into());
        }
        hash.update(&buf[..count]);
        target.write_all(&buf[..count])?;
    }
    if n != size || format!("{:x}", hash.finalize()) != digest {
        return Err("Size or SHA-256 mismatch. Check the catalog version or choose a different directory.".into());
    }
    target.flush()?;
    Ok(())
}

pub fn download(id: &str, dir: &Path, progress: &mut Progress<'_>) -> Result<PathBuf> {
    let image = IMAGES.iter().find(|i| i.id == id).ok_or("Unknown catalog ID")?;
    let path = dir.join(image.filename);
    std::fs::create_dir_all(dir)?;
    if path.try_exists()? {
        if !path.symlink_metadata()?.is_file() {
            return Err("Destination must be a regular file".into());
        }
        transfer(
            std::fs::File::open(&path)?,
            std::io::sink(),
            image.iso_size,
            image.iso_sha256,
            "Checking existing image",
            progress,
        )?;
        return Ok(path);
    }
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(4 * 3600)))
        .build();
    let response = ureq::Agent::new_with_config(config).get(image.url).call()?;
    if response.status() != 200 {
        return Err("The server did not return a complete image".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    transfer(response.into_body().into_reader(), &mut tmp, image.download_size, image.sha256, "Downloading", progress)?;
    if image.url.ends_with(".zip") {
        let mut zip = craft_zip::SeekableArchive::open(
            tmp.reopen()?,
            craft_zip::SeekableLimits { max_entries: 8, max_metadata_bytes: 65536, max_total_bytes: image.iso_size },
        )?;
        let entry = zip.open_entry(image.filename, image.iso_size)?.ok_or("Missing installation ISO")?;
        let mut iso = tempfile::NamedTempFile::new_in(dir)?;
        transfer(entry, &mut iso, image.iso_size, image.iso_sha256, "Extracting verified ISO", progress)?;
        tmp = iso;
    }
    if !progress("Saving", image.iso_size, image.iso_size) {
        return Err("Cancelled".into());
    }
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_stream_rejects_wrong_content_truncation_excess_and_cancellation() {
        let digest = format!("{:x}", Sha256::digest(b"abc"));
        for bytes in [&b"ab"[..], b"abcd", b"xyz", b"abc"] {
            assert_eq!(transfer(bytes, Vec::new(), 3, &digest, "test", &mut |_, _, _| true).is_ok(), bytes == b"abc");
        }
        assert!(transfer(&b"abc"[..], Vec::new(), 3, &digest, "test", &mut |_, _, _| false).is_err());
    }
    #[test]
    fn no_clobber_or_unlisted_sources() {
        let dir = tempfile::tempdir().unwrap();
        let mut ids = std::collections::HashSet::new();
        for i in IMAGES {
            assert!(ids.insert(i.id) && i.url.starts_with("https://"));
            assert_eq!(i.sha256.len(), 64);
            assert_eq!(Path::new(i.filename).components().count(), 1);
            let path = dir.path().join(i.filename);
            std::fs::write(&path, b"existing").unwrap();
            assert!(download(i.id, dir.path(), &mut |_, _, _| true).is_err());
            assert_eq!(std::fs::read(path).unwrap(), b"existing");
        }
        assert!(download("https://example.org", dir.path(), &mut |_, _, _| true).is_err());
    }
}
