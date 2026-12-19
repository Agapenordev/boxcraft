//! Browse installer references in a user-selected, unpacked osinfo-db.
use boxcraft_model::Architecture;
use craft_xml::{Doctype, Limits, Options};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

mod remote;
pub use remote::fetch;

const MAX_FILE: usize = 256 * 1024;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 12_000;
const EXCESS: &str = "The osinfo catalog exceeds the browse limit.";

#[derive(Debug, Serialize)]
pub struct Reference {
    pub name: String,
    pub arch: Architecture,
    pub url: String,
}

/// Read only the standard os/<vendor>/*.xml layout. This performs no network I/O
/// and does not interpret device metadata or installation scripts.
pub fn browse(directory: &Path) -> Result<Vec<Reference>, String> {
    let os = directory.join("os");
    if !os.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("Choose the extracted osinfo-db folder containing the os directory.".into());
    }
    let mut entries = 0;
    let mut bytes = 0;
    let mut result = BTreeMap::new();
    for vendor in fs::read_dir(os).map_err(|e| e.to_string())? {
        let vendor = vendor.map_err(|e| e.to_string())?;
        count(&mut entries)?;
        if !vendor.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        for source in fs::read_dir(vendor.path()).map_err(|e| e.to_string())? {
            let source = source.map_err(|e| e.to_string())?;
            count(&mut entries)?;
            if !source.file_type().map_err(|e| e.to_string())?.is_file()
                || !source.path().extension().is_some_and(|ext| ext == "xml")
            {
                continue;
            }
            let mut input = Vec::new();
            File::open(source.path())
                .and_then(|f| f.take((MAX_FILE + 1) as u64).read_to_end(&mut input))
                .map_err(|e| e.to_string())?;
            bytes += input.len();
            if input.len() > MAX_FILE || bytes > MAX_BYTES {
                return Err(EXCESS.into());
            }
            extend(&mut result, parse(&input)?)?;
        }
    }
    Ok(result.into_values().collect())
}

type References = BTreeMap<(String, &'static str, String), Reference>;

fn extend(result: &mut References, rows: Vec<Reference>) -> Result<(), String> {
    for media in rows {
        if result.len() >= MAX_ENTRIES {
            return Err(EXCESS.into());
        }
        result.entry((media.name.clone(), media.arch.label(), media.url.clone())).or_insert(media);
    }
    Ok(())
}

fn count(entries: &mut usize) -> Result<(), String> {
    *entries += 1;
    if *entries > MAX_ENTRIES { Err(EXCESS.into()) } else { Ok(()) }
}

fn parse(input: &[u8]) -> Result<Vec<Reference>, String> {
    let mut options = Options::default().strict().with_limits(Limits {
        max_input: MAX_FILE,
        max_depth: 24,
        max_nodes: 16_000,
        max_elements: 8_000,
        max_attrs: 32,
        max_attrs_total: 8_000,
    });
    options.doctype = Doctype::Reject;
    let database = options.parse(input).map_err(|e| e.to_string())?;
    let mut result = Vec::new();
    for os in database.children("os") {
        let Some(name) = os.child_text("name").filter(|s| !s.is_empty() && s.len() <= 256) else { continue };
        for media in os.children("media") {
            let arch = match media.attr("arch") {
                Some("x86_64" | "amd64") => Architecture::X86_64,
                Some("i386" | "i486" | "i586" | "i686") => Architecture::X86,
                Some("aarch64" | "arm64") => Architecture::Aarch64,
                _ => continue,
            };
            let Some(url) = media.child_text("url").filter(|s| is_https_link(s.trim())) else { continue };
            result.push(Reference { name: name.to_string(), arch, url: url.trim().to_owned() });
        }
    }
    Ok(result)
}

fn is_https_link(url: &str) -> bool {
    if url.len() > 2048
        || !url.is_ascii()
        || url.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace() || b == b'\\')
    {
        return false;
    }
    let Ok(uri) = url.parse::<ureq::http::Uri>() else { return false };
    uri.scheme_str() == Some("https") && uri.authority().is_some_and(|a| !a.as_str().contains('@'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_only_supported_https_media_without_resolving_links() {
        let dir = tempfile::tempdir().unwrap();
        let vendor = dir.path().join("os/example.org");
        fs::create_dir_all(&vendor).unwrap();
        fs::write(
            vendor.join("demo.xml"),
            br#"<libosinfo><os id="http://example.org/demo">
          <name>Example OS</name>
          <media arch="aarch64"><url>https://example.org/installer.iso</url></media>
          <media arch="x86_64"><url>http://example.org/installer.iso</url></media>
          <media arch="x86_64"><url>https://user@example.org/installer.iso</url></media>
          <media arch="x86_64"><url>file:///tmp/installer.iso</url></media>
          <media arch="s390x"><url>https://example.org/unsupported.iso</url></media>
          <tree arch="x86_64"><url>https://example.org/not-media</url></tree>
        </os></libosinfo>"#,
        )
        .unwrap();
        let refs = browse(dir.path()).unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].arch, Architecture::Aarch64);
        assert_eq!(refs[0].url, "https://example.org/installer.iso");
    }

    #[test]
    fn rejects_dtd_and_over_budget_xml() {
        assert!(
            parse(br#"<!DOCTYPE libosinfo [<!ENTITY a SYSTEM 'file:///tmp/secret'>]><libosinfo>&a;</libosinfo>"#)
                .is_err()
        );
        let dir = tempfile::tempdir().unwrap();
        let vendor = dir.path().join("os/example.org");
        fs::create_dir_all(&vendor).unwrap();
        fs::write(vendor.join("oversize.xml"), vec![b' '; MAX_FILE + 1]).unwrap();
        assert!(browse(dir.path()).unwrap_err().contains("browse limit"));
    }
}
