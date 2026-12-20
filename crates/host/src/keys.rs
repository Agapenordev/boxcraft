//! Closed vocabulary shared by the CLI and MCP. No raw QMP or text input.
use std::str::FromStr;

#[derive(Clone, Copy, Debug)]
pub struct GuestKey {
    name: &'static str,
    codes: &'static [&'static str],
}

const KEYS: &[(&str, &[&str])] = &[
    ("enter", &["ret"]),
    ("esc", &["esc"]),
    ("tab", &["tab"]),
    ("backspace", &["backspace"]),
    ("space", &["spc"]),
    ("up", &["up"]),
    ("down", &["down"]),
    ("left", &["left"]),
    ("right", &["right"]),
    ("home", &["home"]),
    ("end", &["end"]),
    ("page-up", &["pgup"]),
    ("page-down", &["pgdn"]),
    ("insert", &["insert"]),
    ("delete", &["delete"]),
    ("f1", &["f1"]),
    ("f2", &["f2"]),
    ("f3", &["f3"]),
    ("f4", &["f4"]),
    ("f5", &["f5"]),
    ("f6", &["f6"]),
    ("f7", &["f7"]),
    ("f8", &["f8"]),
    ("f9", &["f9"]),
    ("f10", &["f10"]),
    ("f11", &["f11"]),
    ("f12", &["f12"]),
    ("alt-tab", &["alt", "tab"]),
    ("ctrl-esc", &["ctrl", "esc"]),
    ("ctrl-alt-del", &["ctrl", "alt", "delete"]),
];

impl FromStr for GuestKey {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        KEYS.iter()
            .find(|(label, _)| name == *label)
            .map(|&(name, codes)| Self { name, codes })
            .ok_or_else(|| format!("Choose a guest key from {}", Self::names().collect::<Vec<_>>().join(", ")))
    }
}

impl GuestKey {
    pub fn names() -> impl Iterator<Item = &'static str> {
        KEYS.iter().map(|(name, _)| *name)
    }
    pub fn name(self) -> &'static str {
        self.name
    }
    pub fn codes(self) -> &'static [&'static str] {
        self.codes
    }
    pub fn needs_confirmation(self) -> bool {
        self.name == "ctrl-alt-del"
    }
}

#[test]
fn named_guest_keys_are_unique_and_raw_input_is_unsupported() {
    let mut names = std::collections::HashSet::new();
    for name in GuestKey::names() {
        let key: GuestKey = name.parse().unwrap();
        assert!(names.insert(key.name()));
        assert!(!key.codes().is_empty());
        assert_eq!(key.needs_confirmation(), name == "ctrl-alt-del");
    }
    for invalid in ["", "a", "enter\n", "f13", "123", "up,down"] {
        assert!(invalid.parse::<GuestKey>().is_err());
    }
}

/// The Windows virtual key for an X keysym from the console, for Hyper-V's keyboard.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn virtual_key(sym: u32) -> Option<u8> {
    Some(match sym {
        0x30..=0x39 | 0x20 => sym as u8,
        0x61..=0x7a => (sym - 0x20) as u8,
        0x41..=0x5a => sym as u8,
        0xffbe..=0xffc9 => (0x70 + sym - 0xffbe) as u8,
        0xff08 => 0x08,
        0xff09 => 0x09,
        0xff0d => 0x0d,
        0xff1b => 0x1b,
        0xff50 => 0x24,
        0xff51 => 0x25,
        0xff52 => 0x26,
        0xff53 => 0x27,
        0xff54 => 0x28,
        0xff55 => 0x21,
        0xff56 => 0x22,
        0xff57 => 0x23,
        0xff63 => 0x2d,
        0xffff => 0x2e,
        0xffe1 | 0xffe2 => 0x10,
        0xffe3 | 0xffe4 => 0x11,
        0xffe9 | 0xffea => 0x12,
        0xffeb => 0x5b,
        0x2d => 0xbd,
        0x3d => 0xbb,
        0x5b => 0xdb,
        0x5d => 0xdd,
        0x5c => 0xdc,
        0x3b => 0xba,
        0x27 => 0xde,
        0x2c => 0xbc,
        0x2e => 0xbe,
        0x2f => 0xbf,
        0x60 => 0xc0,
        _ => return None,
    })
}

#[test]
fn console_keysyms_map_to_windows_virtual_keys() {
    assert_eq!(virtual_key(0x61), Some(0x41));
    assert_eq!(virtual_key(0xff0d), Some(0x0d));
    assert_eq!(virtual_key(0xffc9), Some(0x7b));
    assert_eq!(virtual_key(0xffe1), Some(0x10));
    assert_eq!(virtual_key(0x1f600), None);
}
