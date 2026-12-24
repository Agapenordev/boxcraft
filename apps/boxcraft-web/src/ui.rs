//! `craft-ui` interface for the remote-server-only BoxCraft browser client.
use crate::state::{AppState, ConnectedHost, Outgoing, describe_backend, key_requires_confirm};
use boxcraft_model::MachineId;
use boxcraft_remote::{LIVE_PREVIEW_INTERVAL_SECS, MAX_REMOTE_TEXT_CHARS, RemotePointerButton, map_preview_point};
use craft_behavior::IconId;
use craft_theme::variant::Tone;
use craft_theme::{TypeRole, Variant};
use craft_ui::buttons::Button;
use craft_ui::choice::Checkbox;
use craft_ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft_ui::display::{Badge, Divider, Icon, Text};
use craft_ui::notices::Notice;
use craft_ui::runtime::access::Politeness;
use craft_ui::text::{SelectableText, TextField};
use egui::{ScrollArea, Ui};
use std::time::Duration;

const QUICK_KEYS: &[(&str, &str)] = &[
    ("Enter", "enter"),
    ("Esc", "esc"),
    ("Tab", "tab"),
    ("Backspace", "backspace"),
    ("Space", "space"),
    ("Up", "up"),
    ("Down", "down"),
    ("Left", "left"),
    ("Right", "right"),
];

enum PendingUiAction {
    CheckStatus(MachineId),
    Control(MachineId, boxcraft_remote::RemoteControl),
    Preview(MachineId),
    SetLive(MachineId, bool),
    TypeText(MachineId),
    SendKey { id: MachineId, key: String, confirm: bool },
    Click { id: MachineId, x: u16, y: u16, button: RemotePointerButton },
    Scroll { id: MachineId, x: u16, y: u16, dy: i32 },
}

pub fn show(ui: &mut Ui, state: &mut AppState, now_secs: f64) -> Option<Outgoing> {
    let mut outgoing = None;
    ScrollArea::vertical().show(ui, |ui| {
        egui::Frame::NONE.inner_margin(20).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(860.0));
            header(ui, state, &mut outgoing);
            ui.add_space(10.0);
            Divider::horizontal().show(ui);
            ui.add_space(12.0);
            if let Some(error) = &state.error {
                Notice::new(Tone::Bad, error.clone()).announce(Politeness::Assertive).show(ui);
                ui.add_space(10.0);
            }
            if let Some(notice) = &state.notice {
                Notice::new(Tone::Info, notice.clone()).announce(Politeness::Polite).show(ui);
                ui.add_space(10.0);
            }
            if state.connected.is_some() {
                connected_view(ui, state, now_secs, &mut outgoing);
            } else {
                connect_view(ui, state, &mut outgoing);
            }
        });
    });
    if outgoing.is_none() {
        outgoing = state.poll_live_preview(now_secs);
    }
    if state.live_preview {
        let wait = state
            .next_live_preview_secs
            .map_or(LIVE_PREVIEW_INTERVAL_SECS, |at| (at - now_secs).clamp(0.05, LIVE_PREVIEW_INTERVAL_SECS));
        ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
    }
    outgoing
}

fn header(ui: &mut Ui, state: &mut AppState, outgoing: &mut Option<Outgoing>) {
    ui.horizontal_wrapped(|ui| {
        Text::new("BoxCraft Web").role(TypeRole::Display).show(ui);
        Badge::new("Remote only").show(ui);
        if state.live_preview {
            Badge::new("Live console").show(ui);
        }
        if state.busy {
            Badge::new("Working…").show(ui);
        }
        if let Some(host) = &state.connected {
            let server_label = host.server.base_url();
            Text::new(server_label).role(TypeRole::Caption).show(ui);
            if state.busy && Button::new("Cancel").variant(Variant::GHOST).show(ui).clicked() {
                state.cancel_request();
            } else if Button::new("Refresh").variant(Variant::GHOST).enabled(!state.busy).show(ui).clicked() {
                *outgoing = state.request_connect();
            }
            if Button::new("Disconnect").variant(Variant::GHOST).show(ui).clicked() {
                state.disconnect();
            }
        } else if state.busy && Button::new("Cancel").variant(Variant::GHOST).show(ui).clicked() {
            state.cancel_connect();
        }
    });
}

fn fill_field_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let height = ui.spacing().interact_size.y.max(30.0);
    ui.allocate_ui(egui::vec2(ui.available_width(), height), add).inner
}

fn connect_view(ui: &mut Ui, state: &mut AppState, outgoing: &mut Option<Outgoing>) {
    Text::new("Connect to a remote BoxCraft server").role(TypeRole::Title).show(ui);
    ui.add_space(4.0);
    Text::new(
        "Web browsers cannot run local hypervisors. BoxCraft Web connects to a remote `boxcraft-server web` instance over authenticated HTTP(S) to inspect, view and control its virtual machines.",
    )
    .role(TypeRole::Caption)
    .show(ui);
    ui.add_space(14.0);

    let busy = state.busy;
    let url_submit = fill_field_row(ui, |ui| {
        TextField::new("Server URL", Bind::bound(&mut state.server_input))
            .id_salt("server_url")
            .placeholder("http://127.0.0.1:8698 or https://vm-host.example.com")
            .sizing(Sizing::Fill)
            .enabled(!busy)
            .submits()
            .show(ui)
            .submitted
    });
    ui.add_space(8.0);
    let token_submit = fill_field_row(ui, |ui| {
        TextField::new("Bearer token", Bind::bound(&mut *state.token_input))
            .id_salt("bearer_token")
            .placeholder("Paste the token from --token-file (kept in memory only)")
            .masked()
            .sizing(Sizing::Fill)
            .enabled(!busy)
            .submits()
            .show(ui)
            .submitted
    });
    ui.add_space(12.0);
    let clicked = Button::new("Connect").variant(Variant::PRIMARY).enabled(!busy).show(ui).clicked();
    if clicked || url_submit || token_submit {
        *outgoing = state.request_connect();
    }

    ui.add_space(18.0);
    Divider::horizontal().show(ui);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        Icon::new(IconId::new("terminal").into()).show(ui);
        Text::new("Start a server on your virtualization host").role(TypeRole::Title).show(ui);
    });
    ui.add_space(4.0);
    Text::new(
        "Serve both the RPC API and this browser app on the same origin (no CORS needed), or pass --allow-origin for a separately hosted page. Power, screen preview and guest input are separate opt-in server grants:",
    )
    .role(TypeRole::Caption)
    .show(ui);
    ui.add_space(6.0);
    SelectableText::new(
        "Server command",
        "boxcraft-server web --token-file ~/.config/boxcraft-web.token --static-dir ./boxcraft-web --allow-power --allow-preview --allow-input",
    )
    .mono()
    .show(ui);
}

fn connected_view(ui: &mut Ui, state: &mut AppState, now_secs: f64, outgoing: &mut Option<Outgoing>) {
    let busy = state.busy;
    let Some(host) = state.connected.as_ref() else {
        return;
    };
    host_summary(ui, host);
    ui.add_space(14.0);
    Divider::horizontal().show(ui);
    ui.add_space(12.0);

    Text::new(format!("Remote machines ({})", host.machines.len())).role(TypeRole::Title).show(ui);
    ui.add_space(6.0);
    if host.machines.is_empty() {
        Text::new("This server's library currently has no virtual machines.").role(TypeRole::Caption).show(ui);
        return;
    }

    let machines = host.machines.clone();
    let selected = host.selected;
    let managed_state = host.report.operations.managed_state;
    let preview_granted = host.report.operations.preview;
    let input_granted = host.report.operations.input;
    let mut action: Option<PendingUiAction> = None;

    for machine in &machines {
        let id = machine.id;
        let is_selected = selected == Some(id);
        let (remaining, state_label, status_expired, controls) = {
            let host = state.connected.as_ref().expect("connected");
            let rem = host.fresh_remaining_secs(id, now_secs);
            let st = host.fresh_status(id, now_secs).and_then(|s| s.state.clone());
            let expired = is_selected && rem.is_none() && host.checked.as_ref().is_some_and(|c| c.status.id == id);
            let ctrls = host.controls_for(id, now_secs);
            (rem, st, expired, ctrls)
        };
        let can_preview = preview_granted && matches!(state_label.as_deref(), Some("running" | "paused"));
        let can_input = input_granted && state_label.as_deref() == Some("running");

        ui.push_id(id, |ui| {
            egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    Text::new(machine.config.name.clone()).role(TypeRole::Title).show(ui);
                    if !machine.config.guest.is_empty() {
                        Badge::new(machine.config.guest.clone()).show(ui);
                    }
                    if machine.disk.is_some() {
                        Badge::new("Disk attached").show(ui);
                    }
                });
                Text::new(format!(
                    "{} vCPU · {} MiB RAM · {}",
                    machine.config.cpus, machine.config.memory_mib, machine.id
                ))
                .role(TypeRole::Caption)
                .show(ui);

                if let Some(rem) = remaining {
                    ui.ctx().request_repaint_after(Duration::from_secs_f64(rem.max(0.05)));
                    let label = state_label.as_deref().unwrap_or("unknown");
                    Text::new(format!("Reported state: {label}")).show(ui);
                } else if status_expired {
                    Text::new("Status expired (older than 15 s). Check status again before sending controls.")
                        .role(TypeRole::Caption)
                        .show(ui);
                }

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if managed_state
                        && Button::new("Check status")
                            .description(machine.config.name.clone())
                            .variant(Variant::SECONDARY)
                            .enabled(!busy)
                            .show(ui)
                            .clicked()
                    {
                        action = Some(PendingUiAction::CheckStatus(id));
                    }
                    if can_preview {
                        let has_frame = state.preview.as_ref().is_some_and(|frame| frame.id == id);
                        let label = if has_frame { "Refresh frame" } else { "Guest preview" };
                        if Button::new(label)
                            .description(machine.config.name.clone())
                            .variant(Variant::SECONDARY)
                            .enabled(!busy)
                            .show(ui)
                            .clicked()
                        {
                            action = Some(PendingUiAction::Preview(id));
                        }
                        let mut live_on = is_selected && state.live_preview;
                        let before = live_on;
                        Checkbox::new(Bind::bound(&mut live_on)).label("Live refresh").show(ui);
                        if live_on != before {
                            action = Some(PendingUiAction::SetLive(id, live_on));
                        }
                    }
                    for &control in controls {
                        if Button::new(control.label())
                            .description(machine.config.name.clone())
                            .variant(Variant::PRIMARY)
                            .enabled(!busy)
                            .show(ui)
                            .clicked()
                        {
                            action = Some(PendingUiAction::Control(id, control));
                        }
                    }
                });

                let mut default_pointer_target: Option<(u16, u16)> = None;
                if let Some(frame) = state.preview.as_mut().filter(|frame| frame.id == id && is_selected) {
                    ui.add_space(8.0);
                    Text::new("Guest screen preview").role(TypeRole::Title).show(ui);
                    let mode_note = match (state.live_preview, can_input) {
                        (true, true) => {
                            "Live refresh active (unchanged frames are skipped). Click or secondary-click the screen, or use the keyboard controls below."
                        }
                        (true, false) => "Live refresh active (read-only; unchanged frames are skipped).",
                        (false, true) => {
                            "Still image with remote input enabled. Click the screen or use the controls below; turn on Live refresh to follow changes."
                        }
                        (false, false) => "Still image; read-only. Choose Refresh frame or turn on Live refresh.",
                    };
                    Text::new(format!(
                        "{} × {} preview of {} × {} guest display. {mode_note}",
                        frame.width, frame.height, frame.source_width, frame.source_height
                    ))
                    .role(TypeRole::Caption)
                    .show(ui);
                    default_pointer_target = Some((
                        u16::try_from(frame.source_width / 2).unwrap_or(0),
                        u16::try_from(frame.source_height / 2).unwrap_or(0),
                    ));
                    let texture = frame.texture.get_or_insert_with(|| {
                        ui.ctx().load_texture(
                            "boxcraft-guest-preview",
                            egui::ColorImage::from_rgb([frame.width, frame.height], &frame.rgb),
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    let width = (frame.width as f32).min(ui.available_width()).max(1.0);
                    let height = (width * frame.height as f32 / frame.width as f32).max(1.0);
                    let mut image = egui::Image::new((texture.id(), egui::vec2(width, height)))
                        .fit_to_exact_size(egui::vec2(width, height))
                        .alt_text(format!(
                            "Guest screen preview for {} ({} by {})",
                            machine.config.name, frame.source_width, frame.source_height
                        ));
                    if can_input && !busy {
                        // Pointer-only click sense so keyboard Tab goes directly to accessible controls
                        // below instead of stopping on an unfocus-styled image node.
                        image = image.sense(egui::Sense::CLICK);
                    }
                    let resp = ui.add(image);
                    if can_input && !busy {
                        let clicked_button = if resp.clicked() {
                            Some(RemotePointerButton::Left)
                        } else if resp.secondary_clicked() {
                            Some(RemotePointerButton::Right)
                        } else if resp.middle_clicked() {
                            Some(RemotePointerButton::Middle)
                        } else {
                            None
                        };
                        if let (Some(button), Some(pos)) = (clicked_button, resp.interact_pointer_pos()) {
                            let local = pos - resp.rect.min;
                            if let Some((gx, gy)) = map_preview_point(
                                resp.rect.width(),
                                resp.rect.height(),
                                frame.source_width,
                                frame.source_height,
                                local.x,
                                local.y,
                            ) {
                                action = Some(PendingUiAction::Click { id, x: gx, y: gy, button });
                            }
                        }
                    }
                }

                if is_selected && can_input {
                    ui.add_space(8.0);
                    input_panel(ui, state, id, busy, default_pointer_target, &mut action);
                }
            });
            Divider::horizontal().show(ui);
        });
    }

    match action {
        Some(PendingUiAction::CheckStatus(id)) => *outgoing = state.request_status(id),
        Some(PendingUiAction::Control(id, control)) => *outgoing = state.request_control(id, control, now_secs),
        Some(PendingUiAction::Preview(id)) => *outgoing = state.request_preview(id, now_secs),
        Some(PendingUiAction::SetLive(id, enabled)) => *outgoing = state.set_live_preview(id, enabled, now_secs),
        Some(PendingUiAction::TypeText(id)) => *outgoing = state.request_type_text(id, now_secs),
        Some(PendingUiAction::SendKey { id, key, confirm }) => {
            *outgoing = state.request_send_key(id, &key, confirm, now_secs);
        }
        Some(PendingUiAction::Click { id, x, y, button }) => {
            *outgoing = state.request_click(id, x, y, button, now_secs);
        }
        Some(PendingUiAction::Scroll { id, x, y, dy }) => {
            *outgoing = state.request_scroll(id, x, y, dy, now_secs);
        }
        None => {}
    }
}

fn input_panel(
    ui: &mut Ui,
    state: &mut AppState,
    id: MachineId,
    busy: bool,
    pointer_center: Option<(u16, u16)>,
    action: &mut Option<PendingUiAction>,
) {
    Text::new("Remote guest input").role(TypeRole::Title).show(ui);
    Text::new(
        "Each key or text request presses and immediately releases its keys on the server, so a dropped connection never leaves a modifier stuck.",
    )
    .role(TypeRole::Caption)
    .show(ui);
    ui.add_space(4.0);

    // Keep text fields enabled even while a request is in flight so keyboard focus and caret never drop.
    let submitted = fill_field_row(ui, |ui| {
        TextField::new("Type text", Bind::bound(&mut state.text_input))
            .id_salt("remote_type_text")
            .placeholder("Single-line US-keyboard ASCII text to type")
            .limit(MAX_REMOTE_TEXT_CHARS)
            .sizing(Sizing::Fill)
            .submits()
            .show(ui)
            .submitted
    });
    ui.add_space(4.0);
    let can_send_text = !busy && !state.text_input.is_empty();
    if Button::new("Send text").variant(Variant::SECONDARY).enabled(can_send_text).show(ui).clicked()
        || (submitted && can_send_text)
    {
        *action = Some(PendingUiAction::TypeText(id));
    }

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for &(label, key) in QUICK_KEYS {
            if Button::new(label).variant(Variant::GHOST).enabled(!busy).show(ui).clicked() {
                *action = Some(PendingUiAction::SendKey { id, key: key.to_owned(), confirm: false });
            }
        }
        if let Some((cx, cy)) = pointer_center {
            if Button::new("Click center").variant(Variant::GHOST).enabled(!busy).show(ui).clicked() {
                *action = Some(PendingUiAction::Click { id, x: cx, y: cy, button: RemotePointerButton::Left });
            }
            if Button::new("Right-click center").variant(Variant::GHOST).enabled(!busy).show(ui).clicked() {
                *action = Some(PendingUiAction::Click { id, x: cx, y: cy, button: RemotePointerButton::Right });
            }
            if Button::new("Scroll up").variant(Variant::GHOST).enabled(!busy).show(ui).clicked() {
                *action = Some(PendingUiAction::Scroll { id, x: cx, y: cy, dy: -3 });
            }
            if Button::new("Scroll down").variant(Variant::GHOST).enabled(!busy).show(ui).clicked() {
                *action = Some(PendingUiAction::Scroll { id, x: cx, y: cy, dy: 3 });
            }
        }
    });

    ui.add_space(6.0);
    let chord_submitted = fill_field_row(ui, |ui| {
        TextField::new("Key chord", Bind::bound(&mut state.key_input))
            .id_salt("remote_key_chord")
            .placeholder("Key or chord (e.g. ctrl+c, alt+f2, shift+tab)")
            .limit(64)
            .sizing(Sizing::Fill)
            .submits()
            .show(ui)
            .submitted
    });
    let needs_confirm = key_requires_confirm(&state.key_input);
    if !needs_confirm {
        state.confirm_ctrl_alt_del = false;
    }
    if needs_confirm {
        ui.add_space(4.0);
        Checkbox::new(Bind::bound(&mut state.confirm_ctrl_alt_del)).label("Confirm Ctrl+Alt+Del").show(ui);
    }
    ui.add_space(4.0);
    let can_send_chord = !busy && !state.key_input.trim().is_empty();
    if Button::new("Send key").variant(Variant::SECONDARY).enabled(can_send_chord).show(ui).clicked()
        || (chord_submitted && can_send_chord)
    {
        let key = state.key_input.trim().to_owned();
        let confirm = needs_confirm && state.confirm_ctrl_alt_del;
        *action = Some(PendingUiAction::SendKey { id, key, confirm });
    }
}

fn host_summary(ui: &mut Ui, host: &ConnectedHost) {
    let info = &host.report.host;
    let ops = &host.report.operations;
    Text::new("Remote host").role(TypeRole::Title).show(ui);
    ui.add_space(4.0);
    Text::new(format!("{} ({}) · Backend: {} · {}", info.os, info.arch, info.backend, describe_backend(&info.status)))
        .show(ui);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        Badge::new(if ops.managed_state { "Managed state" } else { "Definitions only" }).show(ui);
        Badge::new(if ops.power { "Power enabled" } else { "Read-only" }).show(ui);
        Badge::new(if ops.preview { "Preview enabled" } else { "Preview disabled" }).show(ui);
        Badge::new(if ops.input { "Input enabled" } else { "Input disabled" }).show(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::CheckedStatus;
    use boxcraft_model::{Architecture, Definition, Disk, Firmware, Machine};
    use boxcraft_remote::{
        BackendStatus, Capabilities, HostReport, MachineStatus, Operation, RemoteControl, ServerHost, ServerUrl,
    };
    use std::cell::RefCell;
    use std::rc::Rc;
    use zeroize::Zeroizing;

    fn sample_machine(name: &str, guest: &str, with_disk: bool) -> Machine {
        Machine {
            id: MachineId::new_v4(),
            config: Definition { name: name.into(), guest: guest.into(), ..Default::default() },
            disk: with_disk.then(|| Disk {
                id: MachineId::new_v4(),
                gib: 20,
                architecture: Architecture::X86_64,
                firmware: Firmware::Bios,
            }),
            forwards: Vec::new(),
            shares: Vec::new(),
            data_disks: Vec::new(),
            created: Some(0),
        }
    }

    fn sample_report(managed_state: bool, power: bool) -> HostReport {
        HostReport {
            host: ServerHost {
                os: "linux".into(),
                arch: "x86_64".into(),
                backend: "KVM".into(),
                status: BackendStatus::Available,
            },
            operations: Capabilities { managed_state, start_from_disk: power, power, preview: false, input: false },
        }
    }

    #[test]
    fn disconnected_view_shows_banners_and_emits_connect_on_click() {
        let state = Rc::new(RefCell::new(AppState::new("http://127.0.0.1:8698".into())));
        {
            let mut s = state.borrow_mut();
            s.token_input = Zeroizing::new("0123456789abcdef0123456789abcdef".into());
            s.error = Some("Previous connection failed".into());
            s.notice = Some("Saved server URL".into());
        }
        let emitted: Rc<RefCell<Option<Outgoing>>> = Rc::new(RefCell::new(None));
        let state_ref = Rc::clone(&state);
        let emitted_ref = Rc::clone(&emitted);
        let mut fixture = craft_ui::testing::Fixture::new(move |ui| {
            let mut s = state_ref.borrow_mut();
            if let Some(out) = show(ui, &mut s, 10.0) {
                *emitted_ref.borrow_mut() = Some(out);
            }
        });
        fixture.window(egui::vec2(960., 760.));
        fixture.settle();

        let connect = fixture.by_label("Connect").expect("Connect button");
        fixture.click(&connect);
        fixture.settle();

        assert!(matches!(*emitted.borrow(), Some(Outgoing::Connect { .. })));
        assert!(state.borrow().busy);

        // Render busy state and verify Cancel releases a stalled first connection.
        fixture.idle(1);
        let cancel = fixture.by_label("Cancel").expect("Cancel button");
        fixture.click(&cancel);
        fixture.settle();
        assert!(!state.borrow().busy);
    }

    #[test]
    fn guest_preview_and_live_refresh_toggle_and_accessible_remote_input_controls_work() {
        let machine = sample_machine("Preview VM", "Debian", true);
        let id = machine.id;
        let disk = machine.disk.clone();
        let state = Rc::new(RefCell::new(AppState::new("https://vm-host.example.com".into())));
        {
            let mut s = state.borrow_mut();
            s.token_input = Zeroizing::new("0123456789abcdef0123456789abcdef".into());
            let mut report = sample_report(true, false);
            report.operations.preview = true;
            report.operations.input = true;
            s.connected = Some(ConnectedHost {
                server: ServerUrl::parse("https://vm-host.example.com").unwrap(),
                report,
                machines: vec![machine],
                selected: Some(id),
                checked: Some(CheckedStatus {
                    status: MachineStatus { id, state: Some("running".into()), disk },
                    checked_at_secs: 100.0,
                }),
            });
            s.text_input = "ls -la".into();
        }
        let emitted = Rc::new(RefCell::new(None));
        let state_ref = Rc::clone(&state);
        let emitted_ref = Rc::clone(&emitted);
        let mut fixture = craft_ui::testing::Fixture::new(move |ui| {
            if let Some(out) = show(ui, &mut state_ref.borrow_mut(), 101.0) {
                *emitted_ref.borrow_mut() = Some(out);
            }
        });
        fixture.window(egui::vec2(960., 960.));
        fixture.settle();

        let button = fixture.by_label("Guest preview").expect("Preview button");
        fixture.click(&button);
        fixture.settle();
        let Some(Outgoing::Preview { generation, .. }) = emitted.borrow_mut().take() else {
            panic!("expected preview")
        };
        state.borrow_mut().apply(crate::state::Incoming::Preview {
            generation,
            id,
            now_secs: 101.1,
            live: false,
            result: Ok(boxcraft_remote::GuestPreview::from_rgba(id, 4, 4, &[255; 64]).unwrap()),
        });
        fixture.settle();
        assert!(state.borrow().preview.as_ref().unwrap().texture.is_some());

        // Toggle Live refresh by accessible label; background live poll leaves controls enabled (`!busy`).
        let live_toggle = fixture.by_label("Live refresh").expect("Live refresh checkbox");
        fixture.click(&live_toggle);
        fixture.settle();
        let Some(Outgoing::Preview { if_none_match: Some(_), live: true, .. }) = emitted.borrow_mut().take() else {
            panic!("expected conditional live preview request")
        };
        assert!(!state.borrow().busy && state.borrow().live_poll_in_flight);

        // User clicking "Send text" while a live poll is in flight supersedes the background poll immediately.
        let send_text = fixture.by_label("Send text").expect("Send text button");
        fixture.click(&send_text);
        fixture.settle();
        let Some(Outgoing::Input { operation, .. }) = emitted.borrow_mut().take() else {
            panic!("expected TypeText input request")
        };
        assert_eq!(operation, Operation::TypeText { id, text: "ls -la".into() });

        state.borrow_mut().busy = false;
        state.borrow_mut().live_preview = false;
        fixture.settle();

        // Accessible quick key and non-pointer center click buttons work by keyboard/label.
        let enter = fixture.by_label("Enter").expect("Enter quick key button");
        fixture.click(&enter);
        fixture.settle();
        let Some(Outgoing::Input { operation, .. }) = emitted.borrow_mut().take() else {
            panic!("expected Enter key request")
        };
        assert_eq!(operation, Operation::SendKey { id, key: "enter".into(), confirm: false });

        state.borrow_mut().busy = false;
        fixture.settle();
        let click_center = fixture.by_label("Click center").expect("Click center button");
        fixture.click(&click_center);
        fixture.settle();
        let Some(Outgoing::Input { operation, .. }) = emitted.borrow_mut().take() else {
            panic!("expected Click center request")
        };
        assert_eq!(operation, Operation::Click { id, x: 2, y: 2, button: RemotePointerButton::Left, count: 1 });
    }

    #[test]
    fn connected_empty_view_supports_refresh_and_disconnect() {
        let state = Rc::new(RefCell::new(AppState::new("http://127.0.0.1:8698".into())));
        {
            let mut s = state.borrow_mut();
            s.token_input = Zeroizing::new("0123456789abcdef0123456789abcdef".into());
            s.connected = Some(ConnectedHost {
                server: ServerUrl::parse("http://127.0.0.1:8698").unwrap(),
                report: sample_report(false, false),
                machines: Vec::new(),
                selected: None,
                checked: None,
            });
        }
        let emitted: Rc<RefCell<Option<Outgoing>>> = Rc::new(RefCell::new(None));
        let state_ref = Rc::clone(&state);
        let emitted_ref = Rc::clone(&emitted);
        let mut fixture = craft_ui::testing::Fixture::new(move |ui| {
            let mut s = state_ref.borrow_mut();
            if let Some(out) = show(ui, &mut s, 20.0) {
                *emitted_ref.borrow_mut() = Some(out);
            }
        });
        fixture.window(egui::vec2(960., 760.));
        fixture.settle();

        let refresh = fixture.by_label("Refresh").expect("Refresh button");
        fixture.click(&refresh);
        fixture.settle();
        assert!(matches!(*emitted.borrow(), Some(Outgoing::Connect { .. })));

        state.borrow_mut().busy = false;
        fixture.settle();
        let disconnect = fixture.by_label("Disconnect").expect("Disconnect button");
        fixture.click(&disconnect);
        fixture.settle();
        assert!(state.borrow().connected.is_none());
    }

    #[test]
    fn connected_machines_view_checks_status_and_triggers_controls() {
        let machine = sample_machine("Lab VM", "Debian 12", true);
        let id = machine.id;
        let disk = machine.disk.clone();
        let state = Rc::new(RefCell::new(AppState::new("http://127.0.0.1:8698".into())));
        {
            let mut s = state.borrow_mut();
            s.token_input = Zeroizing::new("0123456789abcdef0123456789abcdef".into());
            s.connected = Some(ConnectedHost {
                server: ServerUrl::parse("http://127.0.0.1:8698").unwrap(),
                report: sample_report(true, true),
                machines: vec![machine],
                selected: Some(id),
                checked: Some(CheckedStatus {
                    status: MachineStatus { id, state: Some("running".into()), disk: disk.clone() },
                    checked_at_secs: 100.0,
                }),
            });
        }
        let now = Rc::new(RefCell::new(105.0_f64));
        let emitted: Rc<RefCell<Option<Outgoing>>> = Rc::new(RefCell::new(None));
        let state_ref = Rc::clone(&state);
        let now_ref = Rc::clone(&now);
        let emitted_ref = Rc::clone(&emitted);
        let mut fixture = craft_ui::testing::Fixture::new(move |ui| {
            let mut s = state_ref.borrow_mut();
            let t = *now_ref.borrow();
            if let Some(out) = show(ui, &mut s, t) {
                *emitted_ref.borrow_mut() = Some(out);
            }
        });
        fixture.window(egui::vec2(960., 760.));
        fixture.settle();

        // Click a fresh power control ("Pause").
        let pause = fixture.by_label("Pause").expect("Pause button");
        fixture.click(&pause);
        fixture.settle();
        assert!(matches!(*emitted.borrow(), Some(Outgoing::Control { control: RemoteControl::Pause, .. })));

        // Advance time past the 15 s status window so the expired banner renders, then click Check status.
        {
            let mut s = state.borrow_mut();
            s.busy = false;
            if let Some(host) = s.connected.as_mut() {
                host.checked =
                    Some(CheckedStatus { status: MachineStatus { id, state: None, disk }, checked_at_secs: 100.0 });
            }
        }
        *now.borrow_mut() = 120.0;
        *emitted.borrow_mut() = None;
        fixture.settle();

        let check = fixture.by_label("Check status").expect("Check status button");
        fixture.click(&check);
        fixture.settle();
        assert!(
            matches!(*emitted.borrow(), Some(Outgoing::CheckStatus { id: got, background: false, .. }) if got == id)
        );
    }
}
