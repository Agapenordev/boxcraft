//! Local guest badges. Names are metadata, never filenames or URLs to load artwork from.
use craft_behavior::IconId;
use craft_ui::contract::Show as _;
use craft_ui::display::{Icon, Picture};
use craft_ui::primitives::IconSpec;
use egui::{Color32, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Artwork(&'static str, &'static [u8]),
    Glyph(&'static str),
    Initial(&'static str),
    Unknown,
}

use Mark::{Artwork, Glyph, Initial, Unknown};

const DEBIAN: Mark = Artwork("D", include_bytes!("../../../assets/guest-icons/debian-open-logo.svg"));
const FREEDOS: Mark = Artwork("F", include_bytes!("../../../assets/guest-icons/freedos-fish.svg"));
const NIXOS: Mark = Artwork("N", include_bytes!("../../../assets/guest-icons/nixos-snowflake.svg"));

const ORANGE: (u8, u8, u8) = (214, 94, 39);
const RED: (u8, u8, u8) = (216, 76, 101);
const BLUE: (u8, u8, u8) = (68, 140, 219);
const TEAL: (u8, u8, u8) = (35, 152, 151);
const GREEN: (u8, u8, u8) = (102, 151, 56);
const VIOLET: (u8, u8, u8) = (153, 116, 209);
const SLATE: (u8, u8, u8) = (119, 133, 151);

type Color = (u8, u8, u8);

// The Windows glyph is a regular application window, not Microsoft's Windows flag.
const FAMILIES: &[(&[&str], Mark, Color)] = &[
    (&["windows", "microsoft windows", "tiny11", "tiny 11", "win"], Glyph("app_window"), BLUE),
    (&["ubuntu", "kubuntu", "xubuntu", "lubuntu", "edubuntu", "ubuntu-mate"], Initial("U"), ORANGE),
    (&["debian"], DEBIAN, RED),
    (&["nixos", "nix os"], NIXOS, BLUE),
    (&["fedora", "silverblue", "kinoite"], Initial("F"), BLUE),
    (&["opensuse", "suse", "leap", "tumbleweed"], Initial("S"), GREEN),
    (&["red hat", "redhat", "rhel"], Initial("R"), RED),
    (&["arch linux", "archlinux", "arch"], Initial("A"), BLUE),
    (&["alpine"], Glyph("mountains"), TEAL),
    (&["rocky", "rockylinux"], Glyph("mountains"), GREEN),
    (&["linux mint", "linuxmint", "mint"], Initial("M"), GREEN),
    (&["gentoo"], Initial("G"), VIOLET),
    (&["mandriva", "mandrake"], Glyph("star"), ORANGE),
    (&["turbolinux"], Initial("T"), BLUE),
    (&["xandros"], Initial("X"), VIOLET),
    (&["freebsd"], Initial("F"), RED),
    (&["netbsd"], Glyph("flag"), ORANGE),
    (&["openbsd"], Initial("O"), ORANGE),
    (&["dragonflybsd", "dragonfly bsd"], Initial("D"), VIOLET),
    (&["oracle solaris", "oraclesolaris", "solaris", "opensolaris", "illumos"], Glyph("sun"), ORANGE),
    (&["oracle linux", "oracle"], Initial("O"), RED),
    (&["centos"], Initial("C"), VIOLET),
    (&["almalinux"], Initial("A"), ORANGE),
    (&["macos", "mac os", "os x", "darwin", "apple"], Glyph("monitor"), SLATE),
    (&["freedos", "free dos"], FREEDOS, VIOLET),
    (&["ms-dos", "msdos", "dos"], Glyph("drive"), VIOLET),
    (&["os/2", "os2", "ecomstation", "arcaos", "ibm os/2"], Initial("O"), BLUE),
    (&["netware", "novell netware"], Glyph("network"), RED),
    (&["qnx"], Initial("Q"), TEAL),
    (&["jrockitve", "jrockit"], Initial("J"), ORANGE),
    (&["l4"], Initial("L"), VIOLET),
    (&["gnome"], Initial("G"), BLUE),
    (&["endless"], Initial("E"), VIOLET),
    (&["linux", "gnu/linux"], Initial("L"), TEAL),
    (&["cloud"], Glyph("cloud"), BLUE),
];

fn badge(name: &str) -> (Mark, Color) {
    let normalized = name.trim().to_ascii_lowercase();
    let matches = |prefix: &str| {
        normalized.strip_prefix(prefix).is_some_and(|rest| {
            rest.is_empty() || rest.starts_with(|c: char| !c.is_alphabetic() && (prefix.len() > 2 || !c.is_numeric()))
        })
    };
    let starts = |aliases: &[&str]| aliases.iter().any(|alias| matches(alias));
    FAMILIES.iter().find(|(aliases, _, _)| starts(aliases)).map_or((Unknown, SLATE), |&(_, mark, color)| (mark, color))
}

pub(super) fn icon(name: &str) -> IconSpec<'static> {
    spec(badge(name), name)
}

fn spec((mark, (r, g, b)): (Mark, Color), name: &str) -> IconSpec<'static> {
    let icon = match mark {
        Artwork(label, _) => IconSpec::initial(label),
        Glyph(id) => IconId::new(id).into(),
        Initial(label) => IconSpec::initial(label),
        Unknown if name.trim().is_empty() => return IconId::new("monitor").into(),
        Unknown => IconSpec::initial(name),
    };
    icon.data_color(Color32::from_rgb(r, g, b).into())
}

pub(super) fn show(ui: &mut Ui, distro: &str, name: &str) {
    let family = badge(distro);
    let family = if family.0 == Unknown { badge(name) } else { family };
    if let Artwork(_, svg) = family.0 {
        Picture::svg("", svg).show(ui);
    } else {
        Icon::new(spec(family, name)).show(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_guests_have_family_badges_across_catalog_and_machine_labels() {
        for group in [
            &["Ubuntu Desktop 26.10", "ubuntu", "Kubuntu"][..],
            &["Fedora Workstation 45", "fedora", "Silverblue"],
            &["Windows 11 ARM64", "Microsoft Windows XP", "win2k", "Tiny11 ARM64"],
            &["openSUSE Tumbleweed", "opensuse", "SUSE", "Leap 16.0"],
            &["Oracle Solaris", "Solaris", "oraclesolaris"],
            &["OS/2 Warp 4", "IBM OS/2", "os2", "eComStation", "ArcaOS"],
            &["FreeDOS 1.4", "freedos", "free dos"],
            &["NixOS 26.05", "nixos", "nix os"],
            &["MS-DOS", "dos"],
        ] {
            let expected = badge(group[0]);
            assert_ne!(expected.0, Unknown);
            for name in group {
                assert_eq!(badge(name), expected, "{name}");
            }
        }

        for name in [
            "Alpine Linux",
            "Arch Linux",
            "Cloud",
            "Debian 13",
            "Endless OS",
            "FreeBSD",
            "GNOME OS",
            "Gentoo",
            "JRockitVE",
            "L4",
            "Linux 2.6",
            "macOS",
            "Mandriva",
            "NetBSD",
            "NetWare",
            "OpenBSD",
            "Oracle Linux",
            "QNX",
            "Red Hat Enterprise Linux",
            "Rocky Linux",
            "Turbolinux",
            "Xandros",
        ] {
            assert_ne!(badge(name).0, Unknown, "{name}");
        }
        assert_eq!(badge("FreeDOS 1.4").0, FREEDOS);
        assert_eq!(badge("NixOS 26.05").0, NIXOS);
        assert_ne!(badge("MS-DOS").0, FREEDOS);
        assert_eq!(badge("Windowsill").0, Unknown);
        assert_eq!(badge("Custom Unix").0, Unknown);
        assert_ne!(icon("Custom Unix").source, icon("").source);
    }
}
