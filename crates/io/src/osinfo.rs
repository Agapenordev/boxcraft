//! Browse installer references from the bundled or a user-selected osinfo-db.
use boxcraft_model::Architecture;
use craft_xml::{Doctype, Limits, Options};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

mod bundled;
pub use bundled::bundled;

const MAX_FILE: usize = 256 * 1024;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 12_000;
const EXCESS: &str = "The osinfo catalog exceeds the browse limit.";

#[derive(Debug, Serialize)]
pub struct Reference {
    pub name: String,
    pub arch: Architecture,
    pub url: String,
    #[serde(skip)]
    distro: String,
    #[serde(skip)]
    flavor: String,
    #[serde(skip)]
    release_date: String,
}

impl Reference {
    /// Distribution key from upstream metadata, for matching a catalog row to its OS family.
    pub fn distro(&self) -> &str {
        &self.distro
    }
}

/// Put the newest release of each distro, flavor, and architecture ahead of older media.
pub fn sort_for_browse(references: &mut [Reference]) {
    let mut latest = BTreeMap::new();
    for r in references.iter().filter(|r| !r.release_date.is_empty()) {
        latest
            .entry((r.distro.clone(), r.flavor.clone(), r.arch.label()))
            .and_modify(|date: &mut String| {
                if r.release_date > *date {
                    date.clone_from(&r.release_date);
                }
            })
            .or_insert_with(|| r.release_date.clone());
    }
    let is_latest =
        |r: &Reference| latest.get(&(r.distro.clone(), r.flavor.clone(), r.arch.label())) == Some(&r.release_date);
    references.sort_by_cached_key(|a| {
        (std::cmp::Reverse(is_latest(a)), std::cmp::Reverse(a.release_date.clone()), a.name.clone(), a.url.clone())
    });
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
        let distro = os.child_text("distro").unwrap_or_else(|| name.clone());
        let version = os.child_text("version").unwrap_or_default();
        let release_date = os
            .child_text("release-date")
            .filter(|s| {
                s.len() == 10
                    && s.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })
            })
            .unwrap_or_default();
        for media in os.children("media") {
            let arch = match media.attr("arch") {
                Some("x86_64" | "amd64") => Architecture::X86_64,
                Some("i386" | "i486" | "i586" | "i686") => Architecture::X86,
                Some("aarch64" | "arm64") => Architecture::Aarch64,
                _ => continue,
            };
            let Some(url) = media.child_text("url").filter(|s| is_https_link(s.trim())) else { continue };
            let flavor = media.children("variant").find_map(|v| v.attr("id")).unwrap_or_default();
            let label = os
                .children("variant")
                .find(|v| v.attr("id") == Some(flavor))
                .and_then(|v| v.child_text("name"))
                .filter(|v| !v.is_empty() && v.len() <= 120);
            let name = installer_title(&name, &distro, &version, flavor, label.as_deref());
            result.push(Reference {
                name,
                arch,
                url: url.trim().to_owned(),
                distro: distro.to_string(),
                flavor: flavor.to_owned(),
                release_date: release_date.to_string(),
            });
        }
    }
    Ok(result)
}

/// Match osinfo's spelling variants, such as “Alpinelinux” and “Alpine Linux”,
/// without treating a longer version number as the same prefix.
fn after_name_prefix<'a>(name: &str, label: &'a str) -> Option<&'a str> {
    let mut chars = label.char_indices().filter(|(_, c)| c.is_alphanumeric());
    let mut end = 0;
    for wanted in name.chars().filter(|c| c.is_alphanumeric()) {
        let (i, got) = chars.next()?;
        if !got.eq_ignore_ascii_case(&wanted) {
            return None;
        }
        end = i + got.len_utf8();
    }
    let remaining = &label[end..];
    (end > 0 && !remaining.starts_with(char::is_alphanumeric)).then_some(remaining)
}

fn installer_title(name: &str, distro: &str, version: &str, flavor: &str, label: Option<&str>) -> String {
    let mut title = match label.map(str::trim).filter(|label| !label.is_empty()) {
        None => name.to_owned(),
        Some(label) if name.contains(label) => name.to_owned(),
        Some(label) if let Some(detail) = after_name_prefix(name, label) => {
            if detail.trim().is_empty() {
                name.to_owned()
            } else {
                format!("{name} {}", detail.trim_start())
            }
        }
        // Some editions already have a complete title, e.g. “Fedora Server 44”.
        Some(label)
            if after_name_prefix(distro, label).is_some()
                && !version.is_empty()
                && label
                    .split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '-'))
                    .any(|word| word == version) =>
        {
            label.to_owned()
        }
        Some(label) => format!("{name} · {label}"),
    };
    // Some publishers use the exact same title for the DVD and the network ISO.
    if flavor.ends_with("-netinst")
        && !title.to_ascii_lowercase().contains("netinst")
        && !title.to_ascii_lowercase().contains("network install")
    {
        title.push_str(" (network installer)");
    }
    title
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
    fn installer_titles_keep_editions_without_repeating_the_os_name() {
        assert_eq!(
            installer_title("Alpine Linux 3.24", "alpinelinux", "3.24", "standard", Some("Alpinelinux 3.24 Standard")),
            "Alpine Linux 3.24 Standard",
        );
        assert_eq!(
            installer_title(
                "NixOS 26.05",
                "nixos",
                "26.05",
                "graphical",
                Some("NixOS 26.05 (graphical installation CD)")
            ),
            "NixOS 26.05 (graphical installation CD)",
        );
        assert_eq!(
            installer_title("Fedora Linux 44", "fedora", "44", "server-netinst", Some("Fedora Server 44")),
            "Fedora Server 44 (network installer)",
        );
        assert_eq!(
            installer_title("Fedora Linux 44", "fedora", "44", "server", Some("Fedora Server 44")),
            "Fedora Server 44",
        );
        assert_eq!(installer_title("OpenBSD 7.9", "openbsd", "7.9", "", None), "OpenBSD 7.9");
        assert!(after_name_prefix("Alpine Linux 3.2", "Alpinelinux 3.24 Standard").is_none());
    }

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
    fn newest_release_of_each_flavor_precedes_older_media() {
        let mut refs = parse(
            br#"<libosinfo>
            <os id="https://example.org/old">
                <name>Example OS 9</name><distro>example</distro><release-date>2025-12-01</release-date>
                <media arch="aarch64"><variant id="desktop"/><url>https://example.org/desktop-9.iso</url></media>
            </os>
            <os id="https://example.org/new">
                <name>Example OS 10</name><distro>example</distro><release-date>2026-10-01</release-date>
                <variant id="desktop"><name>Desktop</name></variant>
                <media arch="aarch64"><variant id="desktop"/><url>https://example.org/desktop-10.iso</url></media>
            </os>
            <os id="https://example.org/server">
                <name>Example Server 8</name><distro>example</distro><release-date>2025-01-01</release-date>
                <media arch="aarch64"><variant id="server"/><url>https://example.org/server-8.iso</url></media>
            </os>
        </libosinfo>"#,
        )
        .unwrap();
        sort_for_browse(&mut refs);
        assert_eq!(refs[0].name, "Example OS 10 · Desktop");
        assert!(refs[1].url.ends_with("server-8.iso"));
        assert!(refs[2].url.ends_with("desktop-9.iso"));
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
