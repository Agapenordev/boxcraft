//! Remote-server-only browser state machine for `boxcraft-web`.
//!
//! Browsers cannot access local hypervisors or disk images; this client only talks to an explicit,
//! authenticated `boxcraft-server web` endpoint over HTTP(S).
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
use boxcraft_model::{Machine, MachineId};
use boxcraft_remote::{
    BackendStatus, GuestPreview, HostReport, LIVE_PREVIEW_INTERVAL_SECS, MachineStatus, Operation, PROTOCOL_VERSION,
    RemoteControl, RemotePointerButton, Reply, Request, ServerUrl, available_controls, canonicalize_remote_key,
    validate_remote_text,
};
use serde_json::Value;
use zeroize::Zeroizing;

/// Status older than 15 seconds cannot authorize a remote power, preview, or input command.
pub const STATUS_MAX_AGE_SECS: f64 = 15.0;
/// Proactive background status renewal threshold during live refresh so healthy connections renew
/// before the 15-second hard expiry without unmounting the input panel.
const LIVE_STATUS_RENEW_REMAINING_SECS: f64 = 3.0;
/// Watchdog deadline for an in-flight background live poll.
const LIVE_POLL_TIMEOUT_SECS: f64 = 15.0;

pub struct CheckedStatus {
    pub status: MachineStatus,
    pub checked_at_secs: f64,
}

pub struct ConnectedHost {
    pub server: ServerUrl,
    pub report: HostReport,
    pub machines: Vec<Machine>,
    pub selected: Option<MachineId>,
    pub checked: Option<CheckedStatus>,
}

impl ConnectedHost {
    pub fn fresh_remaining_secs(&self, id: MachineId, now_secs: f64) -> Option<f64> {
        let checked = self.checked.as_ref()?;
        if checked.status.id != id {
            return None;
        }
        let age = now_secs - checked.checked_at_secs;
        if (0.0..STATUS_MAX_AGE_SECS).contains(&age) { Some(STATUS_MAX_AGE_SECS - age) } else { None }
    }

    pub fn fresh_status(&self, id: MachineId, now_secs: f64) -> Option<&MachineStatus> {
        self.fresh_remaining_secs(id, now_secs)?;
        self.checked.as_ref().map(|checked| &checked.status)
    }

    pub fn controls_for(&self, id: MachineId, now_secs: f64) -> &'static [RemoteControl] {
        let Some(status) = self.fresh_status(id, now_secs) else {
            return &[];
        };
        available_controls(&self.report.operations, status.state.as_deref(), status.disk.is_some())
    }
}

pub struct PreviewFrame {
    pub id: MachineId,
    pub width: usize,
    pub height: usize,
    pub source_width: usize,
    pub source_height: usize,
    pub digest: String,
    pub unchanged_hits: u64,
    pub rgb: Vec<u8>,
    pub texture: Option<egui::TextureHandle>,
}

pub enum Outgoing {
    Connect {
        generation: u64,
        server: ServerUrl,
        token: Zeroizing<String>,
    },
    CheckStatus {
        generation: u64,
        server: ServerUrl,
        token: Zeroizing<String>,
        id: MachineId,
        background: bool,
    },
    Preview {
        generation: u64,
        server: ServerUrl,
        token: Zeroizing<String>,
        id: MachineId,
        if_none_match: Option<String>,
        live: bool,
    },
    Control {
        generation: u64,
        server: ServerUrl,
        token: Zeroizing<String>,
        id: MachineId,
        target_name: String,
        control: RemoteControl,
    },
    Input {
        generation: u64,
        server: ServerUrl,
        token: Zeroizing<String>,
        id: MachineId,
        label: String,
        operation: Operation,
    },
}

pub enum Incoming {
    Connected { generation: u64, server: ServerUrl, result: Result<(HostReport, Vec<Machine>), String> },
    Status { generation: u64, id: MachineId, now_secs: f64, background: bool, result: Result<MachineStatus, String> },
    Preview { generation: u64, id: MachineId, now_secs: f64, live: bool, result: Result<GuestPreview, String> },
    Controlled { generation: u64, label: &'static str, target_name: String, result: Result<(), String> },
    InputSent { generation: u64, id: MachineId, label: String, now_secs: f64, result: Result<(), String> },
}

pub struct AppState {
    pub server_input: String,
    pub token_input: Zeroizing<String>,
    pub connected: Option<ConnectedHost>,
    pub preview: Option<PreviewFrame>,
    pub live_preview: bool,
    pub live_poll_in_flight: bool,
    pub live_poll_started_secs: Option<f64>,
    pub next_live_preview_secs: Option<f64>,
    pub text_input: String,
    pub key_input: String,
    pub confirm_ctrl_alt_del: bool,
    pub busy: bool,
    pub generation: u64,
    pub error: Option<String>,
    pub notice: Option<String>,
}

pub fn key_requires_confirm(raw: &str) -> bool {
    canonicalize_remote_key(raw).is_ok_and(|(_, needs_confirm)| needs_confirm)
}

impl AppState {
    pub fn new(initial_server: String) -> Self {
        Self {
            server_input: initial_server,
            token_input: Zeroizing::new(String::new()),
            connected: None,
            preview: None,
            live_preview: false,
            live_poll_in_flight: false,
            live_poll_started_secs: None,
            next_live_preview_secs: None,
            text_input: String::new(),
            key_input: String::new(),
            confirm_ctrl_alt_del: false,
            busy: false,
            generation: 0,
            error: None,
            notice: None,
        }
    }

    fn stop_live_preview(&mut self) {
        self.live_preview = false;
        self.live_poll_in_flight = false;
        self.live_poll_started_secs = None;
        self.next_live_preview_secs = None;
    }

    /// Supersede any in-flight background live poll so an explicit user action dispatches at once
    /// without waiting for or colliding with the read-only poll reply.
    fn supersede_background_poll(&mut self) {
        if self.live_poll_in_flight {
            self.generation = self.generation.wrapping_add(1);
            self.live_poll_in_flight = false;
            self.live_poll_started_secs = None;
        }
    }

    fn clear_input_drafts(&mut self) {
        self.text_input.clear();
        self.key_input.clear();
        self.confirm_ctrl_alt_del = false;
    }

    pub fn disconnect(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.connected = None;
        self.preview = None;
        self.stop_live_preview();
        self.clear_input_drafts();
        self.token_input = Zeroizing::new(String::new());
        self.busy = false;
        self.error = None;
        self.notice = None;
    }

    pub fn cancel_connect(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.stop_live_preview();
        self.busy = false;
        self.notice = Some("Connection attempt cancelled.".into());
    }

    pub fn cancel_request(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.live_poll_in_flight = false;
        self.live_poll_started_secs = None;
        self.busy = false;
        self.notice = Some("Request cancelled. Check machine status before sending another control.".into());
    }

    pub fn can_preview(&self, id: MachineId, now_secs: f64) -> bool {
        self.connected.as_ref().is_some_and(|host| {
            host.report.operations.preview
                && host
                    .fresh_status(id, now_secs)
                    .is_some_and(|status| matches!(status.state.as_deref(), Some("running" | "paused")))
        })
    }

    pub fn can_send_input(&self, id: MachineId, now_secs: f64) -> bool {
        self.connected.as_ref().is_some_and(|host| {
            host.report.operations.input
                && host.fresh_status(id, now_secs).is_some_and(|status| status.state.as_deref() == Some("running"))
        })
    }

    pub fn request_connect(&mut self) -> Option<Outgoing> {
        if self.busy {
            return None;
        }
        self.error = None;
        self.notice = None;
        let server = match ServerUrl::parse(&self.server_input) {
            Ok(server) => server,
            Err(error) => {
                self.error = Some(error);
                return None;
            }
        };
        if !server.is_tls() && !server.is_loopback() {
            self.error = Some(
                "Use an https:// server URL for a remote host. Plain http:// is allowed only for loopback.".into(),
            );
            return None;
        }
        let token = self.token_input.trim();
        if token.is_empty() {
            self.error = Some("Enter the bearer token from the remote server's --token-file.".into());
            return None;
        }
        let token = Zeroizing::new(token.to_owned());
        self.generation = self.generation.wrapping_add(1);
        self.preview = None;
        self.stop_live_preview();
        self.busy = true;
        Some(Outgoing::Connect { generation: self.generation, server, token })
    }

    pub fn request_status(&mut self, id: MachineId) -> Option<Outgoing> {
        if self.busy {
            return None;
        }
        self.supersede_background_poll();
        let switching_machine = self.connected.as_ref().is_some_and(|host| host.selected != Some(id));
        if switching_machine {
            self.preview = None;
            self.stop_live_preview();
            self.clear_input_drafts();
        } else if self.preview.as_ref().is_some_and(|frame| frame.id != id) {
            self.preview = None;
        }
        let host = self.connected.as_mut()?;
        host.selected = Some(id);
        host.checked = None;
        self.error = None;
        self.notice = None;
        self.busy = true;
        Some(Outgoing::CheckStatus {
            generation: self.generation,
            server: host.server.clone(),
            token: Zeroizing::new(self.token_input.trim().to_owned()),
            id,
            background: false,
        })
    }

    fn request_background_status(&mut self, id: MachineId, now_secs: f64) -> Option<Outgoing> {
        if self.busy || self.live_poll_in_flight {
            return None;
        }
        let host = self.connected.as_ref()?;
        self.live_poll_in_flight = true;
        self.live_poll_started_secs = Some(now_secs);
        Some(Outgoing::CheckStatus {
            generation: self.generation,
            server: host.server.clone(),
            token: Zeroizing::new(self.token_input.trim().to_owned()),
            id,
            background: true,
        })
    }

    pub fn request_preview(&mut self, id: MachineId, now_secs: f64) -> Option<Outgoing> {
        self.request_preview_inner(id, now_secs, false)
    }

    fn request_preview_inner(&mut self, id: MachineId, now_secs: f64, live: bool) -> Option<Outgoing> {
        if self.busy || (live && self.live_poll_in_flight) {
            return None;
        }
        if !live {
            self.supersede_background_poll();
        }
        if !self.can_preview(id, now_secs) {
            self.stop_live_preview();
            self.error = Some("Check current machine status and enable remote previews on the server first.".into());
            return None;
        }
        if self.preview.as_ref().is_some_and(|frame| frame.id != id) {
            self.preview = None;
        }
        let if_none_match = self
            .preview
            .as_ref()
            .filter(|frame| frame.id == id && !frame.digest.is_empty())
            .map(|frame| frame.digest.clone());
        let host = self.connected.as_mut()?;
        host.selected = Some(id);
        self.error = None;
        if live {
            self.live_poll_in_flight = true;
            self.live_poll_started_secs = Some(now_secs);
        } else {
            self.notice = None;
            self.busy = true;
        }
        Some(Outgoing::Preview {
            generation: self.generation,
            server: host.server.clone(),
            token: Zeroizing::new(self.token_input.trim().to_owned()),
            id,
            if_none_match,
            live,
        })
    }

    pub fn set_live_preview(&mut self, id: MachineId, enabled: bool, now_secs: f64) -> Option<Outgoing> {
        if !enabled {
            self.supersede_background_poll();
            self.stop_live_preview();
            return None;
        }
        if !self.can_preview(id, now_secs) {
            self.stop_live_preview();
            self.error = Some("Check current machine status and enable remote previews on the server first.".into());
            return None;
        }
        if let Some(host) = self.connected.as_mut() {
            host.selected = Some(id);
        }
        self.live_preview = true;
        self.next_live_preview_secs = Some(now_secs);
        self.poll_live_preview(now_secs)
    }

    /// Bounded single-flight live refresh loop: renews server status proactively before the 15 s
    /// window expires (without tearing down active input controls), guards against stalled background
    /// polls, and otherwise polls `Preview` with `if_none_match` at [`LIVE_PREVIEW_INTERVAL_SECS`].
    pub fn poll_live_preview(&mut self, now_secs: f64) -> Option<Outgoing> {
        if !self.live_preview || self.busy {
            return None;
        }
        if self.live_poll_in_flight {
            if self.live_poll_started_secs.is_some_and(|started| now_secs - started >= LIVE_POLL_TIMEOUT_SECS) {
                self.supersede_background_poll();
                self.stop_live_preview();
                self.error = Some("Live preview request timed out; live refresh paused.".into());
            }
            return None;
        }
        let (id, preview_supported, remaining, status_state) = {
            let Some(host) = self.connected.as_ref() else {
                self.stop_live_preview();
                return None;
            };
            let Some(id) = host.selected else {
                self.stop_live_preview();
                return None;
            };
            let rem = host.fresh_remaining_secs(id, now_secs);
            let state = host.fresh_status(id, now_secs).map(|s| s.state.clone());
            (id, host.report.operations.preview, rem, state)
        };
        if !preview_supported {
            self.stop_live_preview();
            return None;
        }
        if self.next_live_preview_secs.is_some_and(|at| now_secs < at) {
            return None;
        }
        if remaining.is_none_or(|rem| rem < LIVE_STATUS_RENEW_REMAINING_SECS) {
            return self.request_background_status(id, now_secs);
        }
        match status_state {
            Some(Some(ref s)) if matches!(s.as_str(), "running" | "paused") => {
                self.request_preview_inner(id, now_secs, true)
            }
            _ => {
                self.stop_live_preview();
                self.preview = None;
                self.notice = Some("Guest is no longer running; live refresh stopped.".into());
                None
            }
        }
    }

    pub fn request_control(&mut self, id: MachineId, control: RemoteControl, now_secs: f64) -> Option<Outgoing> {
        if self.busy {
            return None;
        }
        self.supersede_background_poll();
        let (target_name, server) = {
            let host = self.connected.as_mut()?;
            if !host.controls_for(id, now_secs).contains(&control) {
                self.error = Some("Check current machine status before sending a command.".into());
                return None;
            }
            let name =
                host.machines.iter().find(|m| m.id == id).map_or_else(|| id.to_string(), |m| m.config.name.clone());
            // Invalidate cached status immediately so a lost reply can never enable a duplicate mutation.
            host.checked = None;
            (name, host.server.clone())
        };
        self.preview = None;
        self.stop_live_preview();
        self.error = None;
        self.notice = None;
        self.busy = true;
        Some(Outgoing::Control {
            generation: self.generation,
            server,
            token: Zeroizing::new(self.token_input.trim().to_owned()),
            id,
            target_name,
            control,
        })
    }

    pub fn request_send_key(&mut self, id: MachineId, key: &str, confirm: bool, now_secs: f64) -> Option<Outgoing> {
        if self.busy {
            return None;
        }
        if !self.can_send_input(id, now_secs) {
            self.error = Some("Remote input requires an active running status and --allow-input on the server.".into());
            return None;
        }
        let (canonical, needs_confirm) = match canonicalize_remote_key(key) {
            Ok(pair) => pair,
            Err(error) => {
                self.error = Some(error);
                return None;
            }
        };
        if needs_confirm && !confirm {
            self.error = Some("Ctrl+Alt+Del can restart a guest. Tick Confirm Ctrl+Alt+Del before sending.".into());
            return None;
        }
        self.supersede_background_poll();
        self.confirm_ctrl_alt_del = false;
        let host = self.connected.as_mut()?;
        host.selected = Some(id);
        self.error = None;
        self.notice = None;
        self.busy = true;
        Some(Outgoing::Input {
            generation: self.generation,
            server: host.server.clone(),
            token: Zeroizing::new(self.token_input.trim().to_owned()),
            id,
            label: format!("Key {canonical}"),
            operation: Operation::SendKey { id, key: canonical, confirm: needs_confirm && confirm },
        })
    }

    pub fn request_type_text(&mut self, id: MachineId, now_secs: f64) -> Option<Outgoing> {
        if self.busy {
            return None;
        }
        if !self.can_send_input(id, now_secs) {
            self.error = Some("Remote input requires an active running status and --allow-input on the server.".into());
            return None;
        }
        let count = match validate_remote_text(&self.text_input) {
            Ok(count) => count,
            Err(error) => {
                self.error = Some(error);
                return None;
            }
        };
        self.supersede_background_poll();
        let text = std::mem::take(&mut self.text_input);
        let host = self.connected.as_mut()?;
        host.selected = Some(id);
        self.error = None;
        self.notice = None;
        self.busy = true;
        Some(Outgoing::Input {
            generation: self.generation,
            server: host.server.clone(),
            token: Zeroizing::new(self.token_input.trim().to_owned()),
            id,
            label: format!("Typed {count} character(s)"),
            operation: Operation::TypeText { id, text },
        })
    }

    pub fn request_click(
        &mut self,
        id: MachineId,
        x: u16,
        y: u16,
        button: RemotePointerButton,
        now_secs: f64,
    ) -> Option<Outgoing> {
        if self.busy {
            return None;
        }
        if !self.can_send_input(id, now_secs) {
            self.error = Some("Remote input requires an active running status and --allow-input on the server.".into());
            return None;
        }
        self.supersede_background_poll();
        let host = self.connected.as_mut()?;
        host.selected = Some(id);
        self.error = None;
        self.notice = None;
        self.busy = true;
        Some(Outgoing::Input {
            generation: self.generation,
            server: host.server.clone(),
            token: Zeroizing::new(self.token_input.trim().to_owned()),
            id,
            label: format!("{} at ({x}, {y})", button.label()),
            operation: Operation::Click { id, x, y, button, count: 1 },
        })
    }

    pub fn request_scroll(&mut self, id: MachineId, x: u16, y: u16, dy: i32, now_secs: f64) -> Option<Outgoing> {
        if self.busy {
            return None;
        }
        if !self.can_send_input(id, now_secs) {
            self.error = Some("Remote input requires an active running status and --allow-input on the server.".into());
            return None;
        }
        if dy == 0 || !(-24..=24).contains(&dy) {
            self.error = Some("Scroll step must be between -24 and 24 notches.".into());
            return None;
        }
        self.supersede_background_poll();
        let host = self.connected.as_mut()?;
        host.selected = Some(id);
        self.error = None;
        self.notice = None;
        self.busy = true;
        Some(Outgoing::Input {
            generation: self.generation,
            server: host.server.clone(),
            token: Zeroizing::new(self.token_input.trim().to_owned()),
            id,
            label: format!("Wheel ({dy}) at ({x}, {y})"),
            operation: Operation::Scroll { id, x, y, dy },
        })
    }

    pub fn apply(&mut self, event: Incoming) {
        let event_gen = match &event {
            Incoming::Connected { generation, .. }
            | Incoming::Status { generation, .. }
            | Incoming::Preview { generation, .. }
            | Incoming::Controlled { generation, .. }
            | Incoming::InputSent { generation, .. } => *generation,
        };
        if event_gen != self.generation {
            return;
        }
        let is_background =
            matches!(&event, Incoming::Status { background: true, .. } | Incoming::Preview { live: true, .. });
        if is_background {
            self.live_poll_in_flight = false;
            self.live_poll_started_secs = None;
        } else {
            self.busy = false;
        }
        match event {
            Incoming::Connected { server, result, .. } => match result {
                Ok((report, machines)) => {
                    let selected = machines.first().map(|m| m.id);
                    self.connected = Some(ConnectedHost { server, report, machines, selected, checked: None });
                    self.preview = None;
                    self.stop_live_preview();
                    self.error = None;
                    self.notice = None;
                }
                Err(error) => {
                    self.connected = None;
                    self.preview = None;
                    self.stop_live_preview();
                    self.error = Some(error);
                }
            },
            Incoming::Status { id, now_secs, background, result, .. } => match result {
                Ok(status) => {
                    if status.id != id {
                        self.stop_live_preview();
                        self.preview = None;
                        self.error = Some("Server returned status for a different machine.".into());
                    } else {
                        let state_label = status.state.clone().unwrap_or_else(|| "unknown".into());
                        let keep_preview = matches!(status.state.as_deref(), Some("running" | "paused"));
                        let was_live = self.live_preview;
                        let mut vm_name = id.to_string();
                        if let Some(host) = &mut self.connected {
                            if let Some(m) = host.machines.iter().find(|m| m.id == id) {
                                vm_name.clone_from(&m.config.name);
                            }
                            host.checked = Some(CheckedStatus { status, checked_at_secs: now_secs });
                        }
                        if !keep_preview {
                            self.stop_live_preview();
                            self.preview = None;
                            if was_live {
                                self.notice = Some(format!("{vm_name} is now {state_label}; live refresh stopped."));
                            }
                        } else if self.live_preview {
                            self.next_live_preview_secs = Some(now_secs);
                        }
                        if !background {
                            self.notice = Some(format!("Reported state for {vm_name}: {state_label}."));
                        }
                    }
                }
                Err(error) => {
                    self.stop_live_preview();
                    self.error = Some(format!("Status check failed: {error}"));
                }
            },
            Incoming::Preview { id, now_secs, live, result, .. } => {
                let allowed = self
                    .connected
                    .as_ref()
                    .is_some_and(|host| host.selected == Some(id) && host.report.operations.preview);
                if !allowed {
                    self.preview = None;
                    self.stop_live_preview();
                    return;
                }
                match result {
                    Ok(frame) if frame.id != id => {
                        self.preview = None;
                        self.stop_live_preview();
                        self.error = Some("Server returned a preview for a different machine.".into());
                    }
                    Ok(frame) if frame.unchanged => match frame.validate_unchanged() {
                        Ok(()) => {
                            let sw = frame.effective_source_width();
                            let sh = frame.effective_source_height();
                            if let Some(existing) = self.preview.as_mut().filter(|existing| {
                                existing.id == id
                                    && existing.digest == frame.digest
                                    && existing.width == frame.width
                                    && existing.height == frame.height
                                    && existing.source_width == sw
                                    && existing.source_height == sh
                            }) {
                                existing.unchanged_hits = existing.unchanged_hits.saturating_add(1);
                                if self.live_preview {
                                    self.next_live_preview_secs = Some(now_secs + LIVE_PREVIEW_INTERVAL_SECS);
                                }
                                if !live {
                                    self.notice = Some("Guest screen unchanged.".into());
                                }
                            } else {
                                self.preview = None;
                                self.stop_live_preview();
                                self.error = Some(
                                    "Guest preview failed: Server reported an unchanged frame without a matching cached frame."
                                        .into(),
                                );
                            }
                        }
                        Err(error) => {
                            self.preview = None;
                            self.stop_live_preview();
                            self.error = Some(format!("Guest preview failed: {error}"));
                        }
                    },
                    Ok(frame) => match frame.rgb() {
                        Ok(rgb) => {
                            self.preview = Some(PreviewFrame {
                                id,
                                width: frame.width,
                                height: frame.height,
                                source_width: frame.effective_source_width(),
                                source_height: frame.effective_source_height(),
                                digest: frame.digest,
                                unchanged_hits: 0,
                                rgb,
                                texture: None,
                            });
                            if self.live_preview {
                                self.next_live_preview_secs = Some(now_secs + LIVE_PREVIEW_INTERVAL_SECS);
                            }
                            if !live {
                                self.notice = Some("Guest preview received.".into());
                            }
                        }
                        Err(error) => {
                            self.preview = None;
                            self.stop_live_preview();
                            self.error = Some(format!("Guest preview failed: {error}"));
                        }
                    },
                    Err(error) => {
                        self.preview = None;
                        self.stop_live_preview();
                        self.error = Some(format!("Guest preview failed: {error}"));
                    }
                }
            }
            Incoming::Controlled { label, target_name, result, .. } => match result {
                Ok(()) => {
                    self.notice = Some(format!("{label} requested for {target_name}. Check status to confirm."));
                }
                Err(error) => {
                    self.error = Some(format!(
                        "{label} was not confirmed for {target_name}: {error}. Check status before trying again."
                    ));
                }
            },
            Incoming::InputSent { id, label, now_secs, result, .. } => match result {
                Ok(()) => {
                    self.notice = Some(format!("{label} sent."));
                    if self.live_preview
                        && self
                            .connected
                            .as_ref()
                            .is_some_and(|host| host.selected == Some(id) && host.report.operations.preview)
                    {
                        self.next_live_preview_secs = Some(now_secs + 0.08);
                    }
                }
                Err(error) => {
                    self.error = Some(format!("{label} failed: {error}"));
                }
            },
        }
    }

    /// JSON summary exposed to `window.boxcraft` (`craft-web-api`) without ever revealing the token.
    pub fn public_status_json(&self) -> Value {
        match &self.connected {
            Some(host) => serde_json::json!({
                "mode": "remote-web",
                "connected": true,
                "server": host.server.base_url(),
                "host": {
                    "os": host.report.host.os,
                    "arch": host.report.host.arch,
                    "backend": host.report.host.backend,
                },
                "operations": {
                    "power": host.report.operations.power,
                    "preview": host.report.operations.preview,
                    "input": host.report.operations.input,
                },
                "machine_count": host.machines.len(),
                "live_preview": self.live_preview,
                "busy": self.busy,
            }),
            None => serde_json::json!({
                "mode": "remote-web",
                "connected": false,
                "live_preview": false,
                "busy": self.busy,
            }),
        }
    }
}

pub fn decode_reply(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() >= boxcraft_remote::MAX_REPLY {
        return Err("Server reply exceeds the protocol size limit.".into());
    }
    let reply: Reply = serde_json::from_slice(bytes).map_err(|error| format!("Invalid server JSON reply: {error}"))?;
    if reply.version != PROTOCOL_VERSION {
        return Err(format!("Unsupported server protocol version {}", reply.version));
    }
    reply.result
}

pub fn encode_request(operation: Operation) -> Result<String, String> {
    serde_json::to_string(&Request::new(operation)).map_err(|error| format!("Failed to encode request: {error}"))
}

pub fn describe_backend(status: &BackendStatus) -> String {
    match status {
        BackendStatus::Available => "Available".into(),
        BackendStatus::NativeReady => "Native ready".into(),
        BackendStatus::Unavailable { reason } => format!("Unavailable ({reason})"),
        BackendStatus::Planned => "Planned".into(),
        BackendStatus::Unsupported => "Unsupported".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boxcraft_model::{Definition, Disk};
    use boxcraft_remote::{Capabilities, ServerHost};

    fn sample_host(power: bool) -> (HostReport, Vec<Machine>, MachineId) {
        let id = MachineId::new_v4();
        let report = HostReport {
            host: ServerHost {
                os: "linux".into(),
                arch: "x86_64".into(),
                backend: "KVM".into(),
                status: BackendStatus::Available,
            },
            operations: Capabilities {
                managed_state: true,
                start_from_disk: power,
                power,
                preview: false,
                input: false,
            },
        };
        let machine = Machine {
            id,
            config: Definition { name: "Lab VM".into(), ..Default::default() },
            disk: Some(Disk {
                id: MachineId::new_v4(),
                gib: 20,
                architecture: boxcraft_model::Architecture::X86_64,
                firmware: boxcraft_model::Firmware::Bios,
            }),
            forwards: Vec::new(),
            shares: Vec::new(),
            data_disks: Vec::new(),
            created: Some(0),
        };
        (report, vec![machine], id)
    }

    #[test]
    fn connect_validates_url_and_token_and_never_leaks_token_in_public_status() {
        let mut state = AppState::new("not-a-url".into());
        assert!(state.request_connect().is_none());
        assert!(state.error.is_some());

        state.server_input = "http://127.0.0.1:8698".into();
        assert!(state.request_connect().is_none());
        assert!(state.error.as_deref().unwrap().contains("bearer token"));

        state.token_input = Zeroizing::new("secret-token-value-1234567890123456".into());
        let outgoing = state.request_connect().unwrap();
        let Outgoing::Connect { generation, server, .. } = outgoing else {
            panic!("expected connect");
        };
        let (report, machines, _) = sample_host(true);
        state.apply(Incoming::Connected { generation, server, result: Ok((report, machines)) });
        let public = state.public_status_json().to_string();
        assert!(public.contains("remote-web"));
        assert!(!public.contains("secret-token-value"));
    }

    #[test]
    fn status_expires_after_15_seconds_and_controls_invalidate_cached_status() {
        let mut state = AppState::new("http://127.0.0.1:8698".into());
        state.token_input = Zeroizing::new("0123456789abcdef0123456789abcdef".into());
        let (report, machines, id) = sample_host(true);
        let disk = machines[0].disk.clone();
        state.connected = Some(ConnectedHost {
            server: ServerUrl::parse("http://127.0.0.1:8698").unwrap(),
            report,
            machines,
            selected: Some(id),
            checked: Some(CheckedStatus {
                status: MachineStatus { id, state: Some("running".into()), disk },
                checked_at_secs: 100.0,
            }),
        });
        assert!(state.connected.as_ref().unwrap().controls_for(id, 110.0).contains(&RemoteControl::Shutdown));
        assert!(state.connected.as_ref().unwrap().controls_for(id, 116.0).is_empty());

        let outgoing = state.request_control(id, RemoteControl::Shutdown, 105.0);
        assert!(outgoing.is_some());
        assert!(state.connected.as_ref().unwrap().checked.is_none());
    }

    #[test]
    fn browser_uses_server_capabilities_regardless_of_its_host_platform() {
        for (os, arch, backend) in [
            ("linux", "x86_64", BackendStatus::Available),
            ("macos", "aarch64", BackendStatus::NativeReady),
            ("windows", "x86_64", BackendStatus::NativeReady),
        ] {
            let (mut report, machines, id) = sample_host(true);
            report.host.os = os.into();
            report.host.arch = arch.into();
            report.host.status = backend;
            let disk = machines[0].disk.clone();
            let mut host = ConnectedHost {
                server: ServerUrl::parse("https://vm-host.example.com").unwrap(),
                report,
                machines,
                selected: Some(id),
                checked: Some(CheckedStatus {
                    status: MachineStatus { id, state: Some("off".into()), disk },
                    checked_at_secs: 100.0,
                }),
            };
            assert_eq!(host.controls_for(id, 101.0), &[RemoteControl::Start]);
            host.checked.as_mut().unwrap().status.state = Some("running".into());
            assert!(host.controls_for(id, 101.0).contains(&RemoteControl::Shutdown));
            host.report.operations.power = false;
            assert!(host.controls_for(id, 101.0).is_empty());
        }
    }

    #[test]
    fn preview_is_grant_scoped_supports_non_blocking_live_digest_and_proactive_status_renewal() {
        let mut state = AppState::new("https://vm-host.example.com".into());
        let (mut report, machines, id) = sample_host(false);
        let disk = machines[0].disk.clone();
        state.connected = Some(ConnectedHost {
            server: ServerUrl::parse("https://vm-host.example.com").unwrap(),
            report: report.clone(),
            machines,
            selected: Some(id),
            checked: Some(CheckedStatus {
                status: MachineStatus { id, state: Some("running".into()), disk: disk.clone() },
                checked_at_secs: 100.0,
            }),
        });
        assert!(state.request_preview(id, 101.0).is_none());
        report.operations.preview = true;
        report.operations.input = true;
        state.connected.as_mut().unwrap().report = report;
        assert!(state.request_preview(id, 116.0).is_none());

        let Some(Outgoing::Preview { generation, if_none_match, .. }) = state.request_preview(id, 101.0) else {
            panic!("expected preview");
        };
        assert!(if_none_match.is_none());
        let wrong = GuestPreview::from_rgba(MachineId::new_v4(), 1, 1, &[1, 2, 3, 255]).unwrap();
        state.apply(Incoming::Preview { generation, id, now_secs: 101.1, live: false, result: Ok(wrong) });
        assert!(state.preview.is_none());

        // Turn on live refresh: background poll sets `live_poll_in_flight` without setting `busy`.
        let Some(Outgoing::Preview { generation, live, .. }) = state.set_live_preview(id, true, 102.0) else {
            panic!("expected initial live preview");
        };
        assert!(live && state.live_preview && state.live_poll_in_flight && !state.busy);
        let frame = GuestPreview::from_rgba(id, 1, 1, &[1, 2, 3, 255]).unwrap();
        state.apply(Incoming::Preview { generation, id, now_secs: 102.1, live: true, result: Ok(frame.clone()) });
        assert!(!state.live_poll_in_flight);
        assert_eq!(state.preview.as_ref().unwrap().rgb, [1, 2, 3]);
        assert!(!state.public_status_json().to_string().contains(&frame.rgb_base64));

        // Before `LIVE_PREVIEW_INTERVAL_SECS` elapses, no duplicate request fires.
        assert!(state.poll_live_preview(102.3).is_none());
        let Some(Outgoing::Preview { generation, if_none_match: Some(sent_digest), live: true, .. }) =
            state.poll_live_preview(102.7)
        else {
            panic!("expected conditional live preview poll");
        };
        assert_eq!(sent_digest, frame.digest);
        let mut unchanged = GuestPreview::from_rgba_if_changed(id, 1, 1, &[1, 2, 3, 255], Some(&sent_digest)).unwrap();
        assert!(unchanged.unchanged);
        state.apply(Incoming::Preview { generation, id, now_secs: 102.8, live: true, result: Ok(unchanged.clone()) });
        assert_eq!(state.preview.as_ref().unwrap().unchanged_hits, 1);

        // A mismatched `source_width` on an `unchanged` reply is rejected instead of shifting click coordinates.
        let Some(Outgoing::Preview { generation, .. }) = state.poll_live_preview(103.5) else {
            panic!("expected conditional poll");
        };
        unchanged.source_width = 9999;
        state.apply(Incoming::Preview { generation, id, now_secs: 103.6, live: true, result: Ok(unchanged) });
        assert!(state.preview.is_none() && !state.live_preview);

        // Re-enable live preview; an explicit user input action while a live poll is in flight
        // supersedes the background poll without blocking the user.
        let Some(Outgoing::Preview { generation: stale_poll_gen, .. }) = state.set_live_preview(id, true, 104.0) else {
            panic!("expected live poll");
        };
        assert!(state.live_poll_in_flight);
        let Some(Outgoing::Input { generation: input_gen, .. }) = state.request_send_key(id, "enter", false, 104.1)
        else {
            panic!("user input must supersede background live poll");
        };
        assert_ne!(input_gen, stale_poll_gen);
        assert!(!state.live_poll_in_flight && state.busy);
        state.apply(Incoming::Preview {
            generation: stale_poll_gen,
            id,
            now_secs: 104.15,
            live: true,
            result: Ok(frame.clone()),
        });
        assert!(state.busy, "stale background poll reply must be ignored");
        state.apply(Incoming::InputSent {
            generation: input_gen,
            id,
            label: "Key enter".into(),
            now_secs: 104.2,
            result: Ok(()),
        });
        assert!(!state.busy);

        // Proactive renewal before 15 s expiry keeps `host.checked` intact until the reply arrives.
        let Some(Outgoing::CheckStatus { generation: st_gen, background: true, .. }) = state.poll_live_preview(113.0)
        else {
            panic!("expected proactive background status renewal");
        };
        assert!(state.connected.as_ref().unwrap().checked.is_some(), "proactive renewal must keep UI mounted");
        state.apply(Incoming::Status {
            generation: st_gen,
            id,
            now_secs: 113.1,
            background: true,
            result: Ok(MachineStatus { id, state: Some("off".into()), disk }),
        });
        assert!(!state.live_preview && state.preview.is_none());
        assert!(state.notice.as_deref().unwrap().contains("live refresh stopped"));

        state.disconnect();
        assert!(state.preview.is_none());
        state.apply(Incoming::Preview { generation, id, now_secs: 117.0, live: false, result: Ok(frame) });
        assert!(state.preview.is_none());
    }

    #[test]
    fn remote_input_requires_independent_grant_running_state_and_ctrl_alt_del_confirmation() {
        let mut state = AppState::new("https://vm-host.example.com".into());
        state.token_input = Zeroizing::new("0123456789abcdef0123456789abcdef".into());
        let (mut report, machines, id) = sample_host(true);
        let disk = machines[0].disk.clone();
        report.operations.preview = true;
        state.connected = Some(ConnectedHost {
            server: ServerUrl::parse("https://vm-host.example.com").unwrap(),
            report,
            machines,
            selected: Some(id),
            checked: Some(CheckedStatus {
                status: MachineStatus { id, state: Some("running".into()), disk },
                checked_at_secs: 100.0,
            }),
        });

        // Power + preview without `operations.input` still refuses every input action.
        assert!(state.request_send_key(id, "enter", false, 101.0).is_none());
        state.connected.as_mut().unwrap().report.operations.input = true;

        // Paused VM refuses input; running VM accepts it.
        state.connected.as_mut().unwrap().checked.as_mut().unwrap().status.state = Some("paused".into());
        assert!(state.request_send_key(id, "enter", false, 101.0).is_none());
        state.connected.as_mut().unwrap().checked.as_mut().unwrap().status.state = Some("running".into());

        // Ctrl+Alt+Del requires explicit confirmation in any spelling (including 4+-part chords).
        for spelling in [
            "ctrl+alt+delete",
            "Ctrl+Alt+Del",
            "alt+ctrl+delete",
            "ctrl-alt-del",
            "ctrl+alt+shift+del",
            "ctrl+alt+super+delete",
        ] {
            assert!(state.request_send_key(id, spelling, false, 101.0).is_none(), "{spelling}");
            assert!(state.error.as_deref().unwrap().contains("Confirm"));
        }
        state.confirm_ctrl_alt_del = true;
        let Some(Outgoing::Input { generation, operation, .. }) =
            state.request_send_key(id, "Ctrl+Alt+Del", true, 101.0)
        else {
            panic!("expected confirmed Ctrl+Alt+Del");
        };
        assert!(!state.confirm_ctrl_alt_del, "confirmation must be single-use");
        assert_eq!(operation, Operation::SendKey { id, key: "ctrl+alt+delete".into(), confirm: true });
        state.apply(Incoming::InputSent {
            generation,
            id,
            label: "Key ctrl+alt+delete".into(),
            now_secs: 101.1,
            result: Ok(()),
        });

        // Non-reboot chord drops any accidental `confirm: true` flag to `confirm: false`.
        let Some(Outgoing::Input { generation, operation, .. }) = state.request_send_key(id, "Ctrl+C", true, 101.5)
        else {
            panic!("expected ctrl+c");
        };
        assert_eq!(operation, Operation::SendKey { id, key: "ctrl+c".into(), confirm: false });
        state.apply(Incoming::InputSent {
            generation,
            id,
            label: "Key ctrl+c".into(),
            now_secs: 101.6,
            result: Ok(()),
        });

        // Typing text clears the draft and enforces single-line printable ASCII bounds.
        state.text_input = "bad\nline".into();
        assert!(state.request_type_text(id, 102.0).is_none());
        state.text_input = "echo ok".into();
        let Some(Outgoing::Input { generation, operation, .. }) = state.request_type_text(id, 102.0) else {
            panic!("expected type_text");
        };
        assert!(state.text_input.is_empty());
        assert_eq!(operation, Operation::TypeText { id, text: "echo ok".into() });
        state.apply(Incoming::InputSent {
            generation,
            id,
            label: "Typed 7 character(s)".into(),
            now_secs: 102.1,
            result: Ok(()),
        });

        // Click and scroll emit bounded coordinates.
        let Some(Outgoing::Input { generation, operation, .. }) =
            state.request_click(id, 320, 180, RemotePointerButton::Left, 103.0)
        else {
            panic!("expected click");
        };
        assert_eq!(operation, Operation::Click { id, x: 320, y: 180, button: RemotePointerButton::Left, count: 1 });
        state.apply(Incoming::InputSent {
            generation,
            id,
            label: "Left click".into(),
            now_secs: 103.1,
            result: Ok(()),
        });

        assert!(state.request_scroll(id, 320, 180, 0, 104.0).is_none());
        let Some(Outgoing::Input { operation, .. }) = state.request_scroll(id, 320, 180, -3, 104.0) else {
            panic!("expected scroll");
        };
        assert_eq!(operation, Operation::Scroll { id, x: 320, y: 180, dy: -3 });
    }

    #[test]
    fn refuses_cleartext_http_for_non_loopback_hosts_and_clears_token_on_disconnect() {
        let mut state = AppState::new("http://vm-host.example.com:8698".into());
        state.token_input = Zeroizing::new("0123456789abcdef0123456789abcdef".into());
        assert!(state.request_connect().is_none());
        assert!(state.error.as_deref().unwrap().contains("https://"));

        // HTTPS remote host is accepted, and cancel_connect releases busy without dropping user inputs.
        state.server_input = "https://vm-host.example.com".into();
        let Some(Outgoing::Connect { generation, server, .. }) = state.request_connect() else {
            panic!("expected connect for https remote host");
        };
        assert!(state.busy);
        state.cancel_connect();
        assert!(!state.busy);
        assert_ne!(state.generation, generation);
        assert!(!state.token_input.is_empty());

        // Stale connect reply after cancel is ignored.
        let (report, machines, _) = sample_host(false);
        state.apply(Incoming::Connected { generation, server, result: Ok((report, machines)) });
        assert!(state.connected.is_none());

        // Disconnect clears the token from memory so changing hosts cannot submit it to another server.
        state.disconnect();
        assert!(state.token_input.is_empty());
    }

    #[test]
    fn covers_state_transitions_generation_guard_and_codecs() {
        let mut state = AppState::new("http://127.0.0.1:8698".into());
        assert_eq!(state.public_status_json()["connected"], false);

        state.token_input = Zeroizing::new("0123456789abcdef0123456789abcdef".into());
        let Some(Outgoing::Connect { generation, server, .. }) = state.request_connect() else {
            panic!("expected connect");
        };
        // Busy guards reject concurrent requests.
        assert!(state.request_connect().is_none());
        assert!(state.request_status(MachineId::new_v4()).is_none());
        assert!(state.request_control(MachineId::new_v4(), RemoteControl::Pause, 1.0).is_none());

        // Connection failure clears connected host and records error.
        state.apply(Incoming::Connected { generation, server: server.clone(), result: Err("refused".into()) });
        assert!(state.connected.is_none());
        assert_eq!(state.error.as_deref(), Some("refused"));

        // Connect cleanly, then exercise status request, mismatch, error, control success/error, and disconnect.
        let (report, machines, id) = sample_host(true);
        let disk = machines[0].disk.clone();
        let Some(Outgoing::Connect { generation, .. }) = state.request_connect() else {
            panic!("expected connect");
        };
        state.apply(Incoming::Connected { generation, server, result: Ok((report, machines)) });

        // Reject control before fresh status exists.
        assert!(state.request_control(id, RemoteControl::Pause, 50.0).is_none());
        assert!(state.error.as_deref().unwrap().contains("Check current machine status"));

        let Some(Outgoing::CheckStatus { generation: status_gen, .. }) = state.request_status(id) else {
            panic!("expected status request");
        };
        state.apply(Incoming::Status {
            generation: status_gen,
            id,
            now_secs: 50.0,
            background: false,
            result: Ok(MachineStatus { id: MachineId::new_v4(), state: Some("running".into()), disk: disk.clone() }),
        });
        assert!(state.error.as_deref().unwrap().contains("different machine"));

        let Some(Outgoing::CheckStatus { generation: status_gen, .. }) = state.request_status(id) else {
            panic!("expected status request");
        };
        state.apply(Incoming::Status {
            generation: status_gen,
            id,
            now_secs: 50.0,
            background: false,
            result: Err("timeout".into()),
        });
        assert!(state.error.as_deref().unwrap().contains("timeout"));

        let Some(Outgoing::CheckStatus { generation: status_gen, .. }) = state.request_status(id) else {
            panic!("expected status request");
        };
        state.apply(Incoming::Status {
            generation: status_gen,
            id,
            now_secs: 50.0,
            background: false,
            result: Ok(MachineStatus { id, state: Some("running".into()), disk }),
        });
        assert!(state.connected.as_ref().unwrap().fresh_status(MachineId::new_v4(), 55.0).is_none());
        assert!(state.connected.as_ref().unwrap().fresh_status(id, 55.0).is_some());

        let Some(Outgoing::Control { generation: ctrl_gen, target_name, .. }) =
            state.request_control(id, RemoteControl::Pause, 55.0)
        else {
            panic!("expected control");
        };
        assert_eq!(target_name, "Lab VM");
        state.apply(Incoming::Controlled { generation: ctrl_gen, label: "Pause", target_name, result: Ok(()) });
        assert!(state.notice.as_deref().unwrap().contains("Pause requested"));

        state.apply(Incoming::Controlled {
            generation: ctrl_gen,
            label: "Shut down",
            target_name: "Lab VM".into(),
            result: Err("io".into()),
        });
        assert!(state.error.as_deref().unwrap().contains("not confirmed"));

        // Stale event after disconnect is ignored.
        state.disconnect();
        assert!(state.connected.is_none());
        assert!(!state.busy);
        state.apply(Incoming::Controlled {
            generation: ctrl_gen,
            label: "Pause",
            target_name: "Lab VM".into(),
            result: Ok(()),
        });
        assert!(state.notice.is_none());

        // Wire helpers & backend descriptions.
        let encoded = encode_request(Operation::Host {}).unwrap();
        assert!(encoded.contains("\"host\""));
        assert_eq!(decode_reply(br#"{"version":1,"result":{"Ok":{"ok":true}}}"#).unwrap()["ok"], true);
        assert!(decode_reply(br#"{"version":2,"result":{"Ok":null}}"#).unwrap_err().contains("version 2"));
        assert!(decode_reply(b"not json").is_err());

        assert_eq!(describe_backend(&BackendStatus::Available), "Available");
        assert_eq!(describe_backend(&BackendStatus::NativeReady), "Native ready");
        assert_eq!(describe_backend(&BackendStatus::Unavailable { reason: "no kvm".into() }), "Unavailable (no kvm)");
        assert_eq!(describe_backend(&BackendStatus::Planned), "Planned");
        assert_eq!(describe_backend(&BackendStatus::Unsupported), "Unsupported");
    }
}
