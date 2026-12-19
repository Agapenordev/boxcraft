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
