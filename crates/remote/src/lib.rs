//! Transport-independent BoxCraft remote provider wire types and bounded URL validation.
//!
//! Used by native OpenSSH/HTTP providers (`boxcraft-provider`, `boxcraft-server`) and the
//! browser-only WebAssembly client (`boxcraft-web`). Performs no network, process, or filesystem
//! I/O so it compiles cleanly for `wasm32-unknown-unknown`.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use boxcraft_model::{Disk, MachineId};
use craft_http_url::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::str::FromStr;

pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_REQUEST: usize = 4096;
pub const MAX_REPLY: usize = 1024 * 1024;
pub const RPC_PATH: &str = "/api/v1/rpc";
pub const LIVE_PREVIEW_INTERVAL_SECS: f64 = 0.5;
/// Single-line US-keyboard ASCII limit per remote `TypeText` RPC so QEMU USB key pacing (~48 ms
/// worst-case shifted character) stays well inside server lock and 15-second status budgets.
pub const MAX_REMOTE_TEXT_CHARS: usize = 128;

/// Validate bounded single-line printable US-keyboard ASCII text (plus Tab) for remote `TypeText`.
/// Newlines are excluded so typing text cannot implicitly submit multi-line shell commands.
pub fn validate_remote_text(text: &str) -> Result<usize, String> {
    let count = text.chars().count();
    if count == 0 || count > MAX_REMOTE_TEXT_CHARS {
        return Err(format!("Enter 1 to {MAX_REMOTE_TEXT_CHARS} US-keyboard characters on a single line."));
    }
    if !text.chars().all(|c| matches!(c, ' '..='~' | '\t')) {
        return Err("Remote text typing accepts single-line printable US-keyboard ASCII characters and Tab.".into());
    }
    Ok(count)
}

/// Normalize a remote key or chord string to lowercase `GuestKey` syntax (mapping `del` tokens to
/// `delete` and legacy hyphen aliases to `+`) and report whether it holds `ctrl`, `alt`, and
/// `delete` together (requiring explicit reboot confirmation, including 4+-part chords).
pub fn canonicalize_remote_key(raw: &str) -> Result<(String, bool), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || trimmed.chars().any(char::is_control) {
        return Err("Enter one named key or key chord (for example enter, esc, tab or ctrl+c).".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    let expanded = match lower.as_str() {
        "ctrl-alt-del" => "ctrl+alt+delete".to_owned(),
        "alt-tab" => "alt+tab".to_owned(),
        "ctrl-esc" => "ctrl+esc".to_owned(),
        _ if lower == "del" => "delete".to_owned(),
        _ if lower.contains('+') => {
            lower.split('+').map(|part| if part == "del" { "delete" } else { part }).collect::<Vec<_>>().join("+")
        }
        _ => lower,
    };
    let parts: Vec<&str> = expanded.split('+').collect();
    let needs_confirm = parts.contains(&"ctrl") && parts.contains(&"alt") && parts.contains(&"delete");
    Ok((expanded, needs_confirm))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum Power {
    Pause,
    Resume,
    Shutdown,
    Reset,
    Off,
}

impl Power {
    /// Whether this power action can lose unsaved guest state and requires explicit confirmation.
    pub const fn requires_confirm(self) -> bool {
        matches!(self, Self::Off | Self::Reset)
    }

    /// Validate that destructive actions carry explicit confirmation.
    pub const fn validate(self, confirm: bool) -> Result<(), &'static str> {
        if self.requires_confirm() && !confirm {
            Err("Unsaved changes may be lost. Add --confirm to continue.")
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "clap", derive(clap::ValueEnum))]
#[serde(rename_all = "snake_case")]
pub enum RemotePointerButton {
    #[default]
    Left,
    Middle,
    Right,
}

impl RemotePointerButton {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Middle => "middle",
            Self::Right => "right",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Left click",
            Self::Middle => "Middle click",
            Self::Right => "Right click",
        }
    }
}

const fn default_click_count() -> u8 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "clap", derive(clap::Subcommand))]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Inspect the server OS, backend and supported remote operations.
    Host {},
    /// List definitions stored on the server.
    List {},
    /// Read persistent state for a saved machine.
    Status { id: MachineId },
    /// Read a bounded frame from a running guest. Requires a separate server grant.
    /// When `if_none_match` matches the current frame digest, pixel bytes are omitted.
    Preview {
        id: MachineId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "clap", arg(long))]
        if_none_match: Option<String>,
    },
    /// Start from an existing server-side disk. Requires server approval.
    Start { id: MachineId },
    /// Send power control. Off and reset require confirmation.
    Power {
        id: MachineId,
        action: Power,
        #[cfg_attr(feature = "clap", arg(long))]
        confirm: bool,
    },
    /// Press and immediately release one named key or key chord. Requires a separate input grant.
    SendKey {
        id: MachineId,
        key: String,
        #[serde(default)]
        #[cfg_attr(feature = "clap", arg(long))]
        confirm: bool,
    },
    /// Type bounded US-keyboard text as atomic key press/release pairs. Requires a separate input grant.
    TypeText { id: MachineId, text: String },
    /// Click a pointer button 1 to 3 times at native guest display pixel `(x, y)`. Requires a separate input grant.
    Click {
        id: MachineId,
        x: u16,
        y: u16,
        #[serde(default)]
        #[cfg_attr(feature = "clap", arg(long, default_value = "left"))]
        button: RemotePointerButton,
        #[serde(default = "default_click_count")]
        #[cfg_attr(feature = "clap", arg(long, default_value_t = 1))]
        count: u8,
    },
    /// Scroll the wheel at native guest display pixel `(x, y)`. Requires a separate input grant.
    Scroll {
        id: MachineId,
        x: u16,
        y: u16,
        #[cfg_attr(feature = "clap", arg(long, allow_hyphen_values = true))]
        dy: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u16,
    pub command: Operation,
}

impl Request {
    pub fn new(command: Operation) -> Self {
        Self { version: PROTOCOL_VERSION, command }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub version: u16,
    pub result: Result<Value, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineStatus {
    pub id: MachineId,
    pub state: Option<String>,
    pub disk: Option<Disk>,
}

/// A bounded guest frame fits within one existing RPC reply even for an incompressible framebuffer.
pub const PREVIEW_WIDTH: usize = 640;
pub const PREVIEW_HEIGHT: usize = 360;
const MAX_SOURCE_DIMENSION: usize = 16384;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestPreview {
    pub id: MachineId,
    pub width: usize,
    pub height: usize,
    #[serde(default)]
    pub source_width: usize,
    #[serde(default)]
    pub source_height: usize,
    #[serde(default)]
    pub digest: String,
    #[serde(default)]
    pub unchanged: bool,
    #[serde(default)]
    pub rgb_base64: String,
}

fn is_valid_digest(digest: &str) -> bool {
    digest.len() == 32 && digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Deterministic 128-bit frame digest over dimensions and downsampled RGB bytes, formatted as 32
/// lowercase hex digits so `if_none_match` can skip re-sending unchanged frames without extra crates.
pub fn preview_digest(width: usize, height: usize, source_width: usize, source_height: usize, rgb: &[u8]) -> String {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for dim in [width, height, source_width, source_height] {
        for &byte in &(dim as u64).to_le_bytes() {
            h1 ^= u64::from(byte);
            h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
            h2 = h2.wrapping_add(u64::from(byte).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            h2 = h2.rotate_left(13) ^ h1;
        }
    }
    for (idx, &byte) in rgb.iter().enumerate() {
        h1 ^= u64::from(byte);
        h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
        h2 ^= u64::from(byte).wrapping_add((idx as u64) & 0xff);
        h2 = h2.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(7);
    }
    format!("{h1:016x}{h2:016x}")
}

/// Map a pointer click `(px, py)` inside a drawn `[0, drawn_w) x [0, drawn_h)` preview rectangle
/// to native guest framebuffer coordinates in `0..source_w` and `0..source_h`.
pub fn map_preview_point(
    drawn_w: f32,
    drawn_h: f32,
    source_w: usize,
    source_h: usize,
    px: f32,
    py: f32,
) -> Option<(u16, u16)> {
    if !(drawn_w.is_finite() && drawn_h.is_finite() && px.is_finite() && py.is_finite())
        || drawn_w <= 0.0
        || drawn_h <= 0.0
        || source_w == 0
        || source_h == 0
        || source_w > usize::from(u16::MAX)
        || source_h > usize::from(u16::MAX)
        || px < 0.0
        || py < 0.0
        || px > drawn_w
        || py > drawn_h
    {
        return None;
    }
    let nx = (f64::from(px) / f64::from(drawn_w)).clamp(0.0, 1.0);
    let ny = (f64::from(py) / f64::from(drawn_h)).clamp(0.0, 1.0);
    let gx = ((nx * source_w as f64).floor() as usize).min(source_w - 1);
    let gy = ((ny * source_h as f64).floor() as usize).min(source_h - 1);
    Some((u16::try_from(gx).ok()?, u16::try_from(gy).ok()?))
}

impl GuestPreview {
    pub fn from_rgba(id: MachineId, width: usize, height: usize, rgba: &[u8]) -> Result<Self, String> {
        Self::from_rgba_if_changed(id, width, height, rgba, None)
    }

    pub fn from_rgba_if_changed(
        id: MachineId,
        width: usize,
        height: usize,
        rgba: &[u8],
        if_none_match: Option<&str>,
    ) -> Result<Self, String> {
        if width == 0
            || height == 0
            || width > MAX_SOURCE_DIMENSION
            || height > MAX_SOURCE_DIMENSION
            || width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(rgba.len())
        {
            return Err("Invalid guest framebuffer dimensions or sample length.".into());
        }
        let (w, h) = if width <= PREVIEW_WIDTH && height <= PREVIEW_HEIGHT {
            (width, height)
        } else if width * PREVIEW_HEIGHT >= height * PREVIEW_WIDTH {
            (PREVIEW_WIDTH, (height * PREVIEW_WIDTH / width).max(1))
        } else {
            ((width * PREVIEW_HEIGHT / height).max(1), PREVIEW_HEIGHT)
        };
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let start = ((y * height / h) * width + x * width / w) * 4;
                rgb.extend_from_slice(&rgba[start..start + 3]);
            }
        }
        let digest = preview_digest(w, h, width, height, &rgb);
        if if_none_match.is_some_and(|known| is_valid_digest(known) && known == digest) {
            return Ok(Self {
                id,
                width: w,
                height: h,
                source_width: width,
                source_height: height,
                digest,
                unchanged: true,
                rgb_base64: String::new(),
            });
        }
        Ok(Self {
            id,
            width: w,
            height: h,
            source_width: width,
            source_height: height,
            digest,
            unchanged: false,
            rgb_base64: STANDARD.encode(rgb),
        })
    }

    pub const fn effective_source_width(&self) -> usize {
        if self.source_width == 0 { self.width } else { self.source_width }
    }

    pub const fn effective_source_height(&self) -> usize {
        if self.source_height == 0 { self.height } else { self.source_height }
    }

    fn validate_dimensions(&self) -> Result<(usize, usize), String> {
        if !(1..=PREVIEW_WIDTH).contains(&self.width) || !(1..=PREVIEW_HEIGHT).contains(&self.height) {
            return Err("Guest preview dimensions exceed the bound.".into());
        }
        let (sw, sh) = (self.effective_source_width(), self.effective_source_height());
        if !(1..=MAX_SOURCE_DIMENSION).contains(&sw)
            || !(1..=MAX_SOURCE_DIMENSION).contains(&sh)
            || sw < self.width
            || sh < self.height
        {
            return Err("Invalid guest source framebuffer dimensions.".into());
        }
        Ok((sw, sh))
    }

    pub fn validate_unchanged(&self) -> Result<(), String> {
        self.validate_dimensions()?;
        if !self.unchanged {
            return Err("Expected an unchanged preview frame.".into());
        }
        if !self.rgb_base64.is_empty() {
            return Err("Unchanged guest preview must not carry pixel data.".into());
        }
        if !is_valid_digest(&self.digest) {
            return Err("Unchanged guest preview is missing a valid frame digest.".into());
        }
        Ok(())
    }

    pub fn rgb(&self) -> Result<Vec<u8>, String> {
        let (sw, sh) = self.validate_dimensions()?;
        if self.unchanged {
            return Err("Unchanged guest preview carries no pixel buffer.".into());
        }
        let len = self.width * self.height * 3;
        if self.rgb_base64.len() != len.div_ceil(3) * 4 {
            return Err("Invalid guest preview encoded length.".into());
        }
        let rgb = STANDARD.decode(&self.rgb_base64).map_err(|_| "Invalid guest preview encoding.".to_owned())?;
        if rgb.len() != len {
            return Err("Invalid guest preview sample length.".into());
        }
        if !self.digest.is_empty() {
            if !is_valid_digest(&self.digest) {
                return Err("Invalid guest preview digest format.".into());
            }
            let actual = preview_digest(self.width, self.height, sw, sh, &rgb);
            if actual != self.digest {
                return Err("Guest preview digest does not match pixel buffer.".into());
            }
        }
        Ok(rgb)
    }
}

/// Bounded control surface for interactive clients. Force-off and reset remain CLI-only unless
/// explicitly confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteControl {
    Start,
    Pause,
    Resume,
    Shutdown,
}

impl RemoteControl {
    pub fn operation(self, id: MachineId) -> Operation {
        let action = match self {
            Self::Start => return Operation::Start { id },
            Self::Pause => Power::Pause,
            Self::Resume => Power::Resume,
            Self::Shutdown => Power::Shutdown,
        };
        Operation::Power { id, action, confirm: false }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Start => "Start from disk",
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::Shutdown => "Shut down",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostReport {
    pub host: ServerHost,
    pub operations: Capabilities,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerHost {
    pub os: String,
    pub arch: String,
    pub backend: String,
    pub status: BackendStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BackendStatus {
    Available,
    NativeReady,
    Unavailable { reason: String },
    Planned,
    Unsupported,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub managed_state: bool,
    pub start_from_disk: bool,
    pub power: bool,
    #[serde(default)]
    pub preview: bool,
    #[serde(default)]
    pub input: bool,
}

/// Validated `http://` or `https://` base URL for a `boxcraft-server web` endpoint or browser origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerUrl {
    tls: bool,
    host: String,
    port: u16,
    /// Optional base path prefix without a trailing slash (empty when served at `/`).
    prefix: String,
}

impl ServerUrl {
    /// Parse an HTTP/HTTPS base URL for a remote BoxCraft web server.
    ///
    /// Rejects userinfo, query strings, fragments, non-HTTP(S) schemes, and oversized input.
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err("Enter a BoxCraft server URL (for example http://127.0.0.1:8698).".into());
        }
        if trimmed.contains('#') {
            return Err("Server URL must not include a #fragment.".into());
        }
        if trimmed.contains('?') {
            return Err("Server URL must not include a query string.".into());
        }
        let parsed = Url::parse(trimmed).map_err(|error| format!("Invalid server URL: {error}"))?;
        // Trim again after removing the RPC path, so `//api/v1/rpc` leaves no trailing slash either.
        let path = parsed.path.trim_end_matches('/');
        let prefix = path.strip_suffix(RPC_PATH).unwrap_or(path).trim_end_matches('/').to_owned();
        let raw_host = parsed.host.trim_matches(|c| c == '[' || c == ']');
        let host =
            raw_host.parse::<std::net::IpAddr>().map_or_else(|_| parsed.host.to_ascii_lowercase(), |ip| ip.to_string());
        Ok(Self { tls: parsed.tls, host, port: parsed.port, prefix })
    }

    /// Parse a strict browser `Origin` (`scheme://host[:port]` with no path, query, or fragment).
    pub fn parse_origin(input: &str) -> Result<String, String> {
        let url = Self::parse(input)?;
        // Check the path as written: parsing removes the RPC path and extra slashes, which would let
        // a value such as `https://a//api/v1/rpc` pass as an origin.
        let written = Url::parse(input.trim()).map_err(|error| format!("Invalid server URL: {error}"))?;
        if !url.prefix.is_empty() || !written.path.trim_matches('/').is_empty() {
            return Err("Origin must contain only scheme, host and optional port (no path).".into());
        }
        Ok(url.origin())
    }

    /// Canonical `scheme://host[:port]` origin (omits default port 80/443).
    pub fn origin(&self) -> String {
        let scheme = if self.tls { "https" } else { "http" };
        let default_port = if self.tls { 443 } else { 80 };
        let host = if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == default_port {
            format!("{scheme}://{host}")
        } else {
            format!("{scheme}://{host}:{}", self.port)
        }
    }

    /// Canonical base URL without trailing slash.
    pub fn base_url(&self) -> String {
        format!("{}{}", self.origin(), self.prefix)
    }

    /// Canonical RPC endpoint URL (`<base>/api/v1/rpc`).
    pub fn rpc_url(&self) -> String {
        format!("{}{RPC_PATH}", self.base_url())
    }

    /// Whether the URL uses TLS (`https://`).
    pub const fn is_tls(&self) -> bool {
        self.tls
    }

    /// Whether the host refers to local loopback (`127.0.0.1`, `::1`, or `localhost`).
    pub fn is_loopback(&self) -> bool {
        let host = self.host.trim_matches(|c| c == '[' || c == ']');
        host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
    }
}

impl FromStr for ServerUrl {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for ServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.base_url())
    }
}

/// Allowed controls for a machine given server capabilities and its last reported managed state.
pub fn available_controls(
    capabilities: &Capabilities,
    state: Option<&str>,
    has_disk: bool,
) -> &'static [RemoteControl] {
    use RemoteControl::{Pause, Resume, Shutdown, Start};
    if !capabilities.power {
        return &[];
    }
    match state {
        Some("off") | Some("suspended") if capabilities.start_from_disk && has_disk => &[Start],
        Some("running") => &[Pause, Shutdown],
        Some("paused") => &[Resume],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_encodes_exact_small_pixels_tracks_change_digest_and_bounds_large_or_malformed_frames() {
        let id = MachineId::new_v4();
        let good = GuestPreview::from_rgba(id, 2, 1, &[1, 2, 3, 255, 7, 8, 9, 255]).unwrap();
        assert_eq!(good.rgb().unwrap(), [1, 2, 3, 7, 8, 9]);
        assert_eq!((good.source_width, good.source_height), (2, 1));
        assert!(!good.unchanged);
        assert_eq!(good.digest.len(), 32);

        // Matching `if_none_match` omits base64 pixel payload and flags `unchanged`.
        let same =
            GuestPreview::from_rgba_if_changed(id, 2, 1, &[1, 2, 3, 255, 7, 8, 9, 255], Some(&good.digest)).unwrap();
        assert!(same.unchanged && same.rgb_base64.is_empty());
        same.validate_unchanged().unwrap();
        assert!(same.rgb().is_err());

        // Changed pixels produce a new digest and full payload even when `if_none_match` was supplied.
        let diff =
            GuestPreview::from_rgba_if_changed(id, 2, 1, &[9, 2, 3, 255, 7, 8, 9, 255], Some(&good.digest)).unwrap();
        assert!(!diff.unchanged && diff.digest != good.digest);
        assert_eq!(diff.rgb().unwrap(), [9, 2, 3, 7, 8, 9]);

        let larger = GuestPreview::from_rgba(id, 1920, 1080, &vec![9; 1920 * 1080 * 4]).unwrap();
        assert_eq!((larger.width, larger.height), (640, 360));
        assert_eq!((larger.source_width, larger.source_height), (1920, 1080));
        let reply = Reply { version: PROTOCOL_VERSION, result: Ok(serde_json::to_value(&larger).unwrap()) };
        assert!(serde_json::to_vec(&reply).unwrap().len() < MAX_REPLY);
        assert!(GuestPreview::from_rgba(id, usize::MAX, 2, &[0; 4]).is_err());

        let mut tampered = good.clone();
        tampered.digest = "0".repeat(32);
        assert!(tampered.rgb().is_err(), "mismatched digest must be rejected");

        let mut bad = good;
        bad.width = PREVIEW_WIDTH + 1;
        assert!(bad.rgb().is_err());
        bad.width = 2;
        bad.rgb_base64.push('A');
        assert!(bad.rgb().is_err());
    }

    #[test]
    fn preview_coordinate_mapping_scales_to_native_display_and_rejects_out_of_bounds() {
        assert_eq!(map_preview_point(640.0, 360.0, 1920, 1080, 0.0, 0.0), Some((0, 0)));
        assert_eq!(map_preview_point(640.0, 360.0, 1920, 1080, 320.0, 180.0), Some((960, 540)));
        assert_eq!(map_preview_point(640.0, 360.0, 1920, 1080, 640.0, 360.0), Some((1919, 1079)));
        assert_eq!(map_preview_point(640.0, 360.0, 1920, 1080, -1.0, 10.0), None);
        assert_eq!(map_preview_point(640.0, 360.0, 1920, 1080, 641.0, 10.0), None);
        assert_eq!(map_preview_point(0.0, 360.0, 1920, 1080, 0.0, 0.0), None);
    }

    #[test]
    fn request_and_reply_round_trip_for_power_preview_and_input_operations() {
        let id = MachineId::new_v4();
        for command in [
            Operation::Power { id, action: Power::Shutdown, confirm: false },
            Operation::Preview { id, if_none_match: Some("0123456789abcdef0123456789abcdef".into()) },
            Operation::SendKey { id, key: "ctrl+c".into(), confirm: false },
            Operation::TypeText { id, text: "echo ok".into() },
            Operation::Click { id, x: 320, y: 200, button: RemotePointerButton::Right, count: 1 },
            Operation::Scroll { id, x: 320, y: 200, dy: -3 },
        ] {
            let req = Request::new(command);
            let bytes = serde_json::to_vec(&req).unwrap();
            let parsed: Request = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(parsed, req);
            assert_eq!(parsed.version, PROTOCOL_VERSION);
        }
    }

    #[test]
    fn remote_text_and_key_helpers_enforce_single_line_bounds_and_ctrl_alt_del_detection() {
        assert_eq!(validate_remote_text("echo ok\t123").unwrap(), 11);
        assert!(validate_remote_text("").is_err());
        assert!(validate_remote_text("line1\nline2").is_err());
        assert!(validate_remote_text(&"a".repeat(MAX_REMOTE_TEXT_CHARS + 1)).is_err());

        for raw in ["Ctrl+Alt+Del", "ctrl+alt+delete", "ctrl-alt-del", "ctrl+alt+shift+del", "alt+super+ctrl+delete"] {
            let (canon, confirm) = canonicalize_remote_key(raw).unwrap();
            assert!(confirm && canon.contains("delete"), "{raw} -> {canon}");
        }
        let (canon, confirm) = canonicalize_remote_key("Ctrl+C").unwrap();
        assert_eq!((canon.as_str(), confirm), ("ctrl+c", false));
        assert!(canonicalize_remote_key("").is_err());
        assert!(canonicalize_remote_key("bad\nkey").is_err());
    }

    #[test]
    fn destructive_power_requires_confirmation() {
        assert!(Power::Pause.validate(false).is_ok());
        assert!(Power::Resume.validate(false).is_ok());
        assert!(Power::Shutdown.validate(false).is_ok());
        assert!(Power::Reset.validate(false).is_err());
        assert!(Power::Off.validate(false).is_err());
        assert!(Power::Reset.validate(true).is_ok());
        assert!(Power::Off.validate(true).is_ok());
    }

    #[test]
    fn server_url_normalizes_origins_and_rpc_paths() {
        let local = ServerUrl::parse("http://127.0.0.1:8698/").unwrap();
        assert_eq!(local.origin(), "http://127.0.0.1:8698");
        assert_eq!(local.rpc_url(), "http://127.0.0.1:8698/api/v1/rpc");
        assert_eq!(local.to_string(), "http://127.0.0.1:8698");
        assert!(local.is_loopback());
        assert!(!local.is_tls());

        let root_rpc: ServerUrl = "http://[::1]:8698/api/v1/rpc".parse().unwrap();
        assert_eq!(root_rpc.base_url(), "http://[::1]:8698");
        assert!(root_rpc.is_loopback());

        let expanded_v6 = ServerUrl::parse("http://[0:0:0:0:0:0:0:1]:8698").unwrap();
        assert_eq!(expanded_v6.origin(), "http://[::1]:8698");
        assert!(expanded_v6.is_loopback());
        assert_eq!(ServerUrl::parse_origin("http://[0:0:0:0:0:0:0:1]:8698").unwrap(), "http://[::1]:8698");

        let default_http = ServerUrl::parse("http://localhost:80").unwrap();
        assert_eq!(default_http.origin(), "http://localhost");
        assert!(default_http.is_loopback());

        let proxied = ServerUrl::parse("https://vm.example.com:443/boxcraft/api/v1/rpc").unwrap();
        assert_eq!(proxied.origin(), "https://vm.example.com");
        assert_eq!(proxied.base_url(), "https://vm.example.com/boxcraft");
        assert_eq!(proxied.rpc_url(), "https://vm.example.com/boxcraft/api/v1/rpc");
        assert!(proxied.is_tls());
        assert!(!proxied.is_loopback());

        assert_eq!(ServerUrl::parse_origin("https://app.example.com:443/").unwrap(), "https://app.example.com");
        assert!(ServerUrl::parse_origin("https://app.example.com/subpath").is_err());
        // A path that parsing would remove is still a path.
        assert!(ServerUrl::parse_origin("https://app.example.com/api/v1/rpc").is_err());
        assert!(ServerUrl::parse_origin("https://app.example.com//api/v1/rpc").is_err());
        assert_eq!(ServerUrl::parse_origin("https://app.example.com//").unwrap(), "https://app.example.com");
    }

    #[test]
    fn server_url_with_a_doubled_slash_before_the_rpc_path_has_no_trailing_slash() {
        let doubled = ServerUrl::parse("http://a//api/v1/rpc").unwrap();
        assert_eq!(doubled.base_url(), "http://a");
        assert_eq!(doubled, ServerUrl::parse("http://a/").unwrap());
        assert_eq!(ServerUrl::parse(&doubled.base_url()).unwrap(), doubled);
        let proxied = ServerUrl::parse("https://vm.example.com/boxcraft///api/v1/rpc/").unwrap();
        assert_eq!(proxied.base_url(), "https://vm.example.com/boxcraft");
    }

    #[test]
    fn server_url_rejects_invalid_or_ambiguous_inputs() {
        for bad in [
            "",
            "ssh://boxcraft-lab",
            "javascript:alert(1)",
            "http://127.0.0.1:8698/?token=abc",
            "http://127.0.0.1:8698/#frag",
            "http://user:pass@127.0.0.1:8698",
        ] {
            assert!(ServerUrl::parse(bad).is_err(), "expected failure for {bad:?}");
        }
    }

    #[test]
    fn controls_respect_capabilities_and_state() {
        let ro =
            Capabilities { managed_state: true, start_from_disk: false, power: false, preview: false, input: false };
        assert!(available_controls(&ro, Some("running"), true).is_empty());

        let rw = Capabilities { managed_state: true, start_from_disk: true, power: true, preview: false, input: false };
        assert_eq!(available_controls(&rw, Some("off"), true), &[RemoteControl::Start]);
        assert_eq!(available_controls(&rw, Some("suspended"), true), &[RemoteControl::Start]);
        assert!(available_controls(&rw, Some("off"), false).is_empty());
        assert_eq!(available_controls(&rw, Some("running"), true), &[RemoteControl::Pause, RemoteControl::Shutdown]);
        assert_eq!(available_controls(&rw, Some("paused"), true), &[RemoteControl::Resume]);
        assert!(available_controls(&rw, None, true).is_empty());

        assert_eq!(RemoteControl::Start.label(), "Start from disk");
        assert_eq!(RemoteControl::Pause.label(), "Pause");
        assert_eq!(RemoteControl::Resume.label(), "Resume");
        assert_eq!(RemoteControl::Shutdown.label(), "Shut down");
    }
}
