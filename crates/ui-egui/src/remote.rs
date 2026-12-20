//! Read-only view of a separately administered SSH provider.
use super::{caption, heading, section};
use boxcraft_engine::{Machine, MachineId};
use boxcraft_provider::{BackendStatus, Destination, HostReport, machine_state, overview};
use craft_theme::{TypeRole, Variant};
use craft_ui::buttons::Button;
use craft_ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft_ui::display::Text;
use craft_ui::text::TextField;
use egui::{Context, ScrollArea, Ui};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Page {
    visible: bool,
    focus_alias: bool,
    generation: u64,
    alias: String,
    connected: Option<Connected>,
    pending: Option<Pending>,
    error: Option<String>,
}

struct Pending {
    generation: u64,
    reply: Receiver<Result<Reply, String>>,
}

struct Connected {
    destination: Destination,
    report: HostReport,
    machines: Vec<Machine>,
    checked: Option<(MachineId, Option<String>)>,
}

enum Reply {
    Connected(Connected),
    Checked(MachineId, Option<String>),
}

impl Page {
    pub(super) fn open(&mut self) {
        self.visible = true;
        self.focus_alias = true;
    }

    pub(super) fn is_open(&self) -> bool {
        self.visible
    }

    fn close(&mut self) {
        self.visible = false;
        self.alias.clear();
        self.connected = None;
        self.error = None;
        self.generation = self.generation.wrapping_add(1);
        // The bounded request can finish in the background but cannot update a reopened page.
    }

    fn start(&mut self, ctx: &Context, work: impl FnOnce() -> Result<Reply, String> + Send + 'static) {
        if self.pending.is_some() {
            return;
        }
        self.error = None;
        let ctx = ctx.clone();
        let (send, reply) = mpsc::channel();
        match std::thread::Builder::new().name("boxcraft-read-remote".into()).spawn(move || {
            let _ = send.send(work());
            ctx.request_repaint();
        }) {
            Ok(_) => self.pending = Some(Pending { generation: self.generation, reply }),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub(super) fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        let result = match pending.reply.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The remote request stopped unexpectedly.".into()),
        };
        let current = self.visible && pending.generation == self.generation;
        self.pending = None;
        if !current {
            return;
        }
        match result {
            Ok(Reply::Connected(host)) => self.connected = Some(host),
            Ok(Reply::Checked(id, state)) => {
                if let Some(host) = &mut self.connected {
                    host.checked = Some((id, state));
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn connect(&mut self, ctx: &Context) {
        self.connected = None;
        let destination: Destination = match self.alias.trim().parse() {
            Ok(destination) => destination,
            Err(error) => {
                self.error = Some(error.into());
                return;
            }
        };
        self.start(ctx, move || {
            let (report, machines) = overview(&destination).map_err(|error| error.to_string())?;
            Ok(Reply::Connected(Connected { destination, report, machines, checked: None }))
        });
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::NONE.inner_margin(18).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(760.));
                if Button::new("Back to This Computer").variant(Variant::SECONDARY).show(ui).clicked() {
                    self.close();
                    return;
                }
                ui.add_space(12.);
                heading(ui, "Remote Host");
                caption(ui, "View another BoxCraft library over SSH. Local machines are unchanged.");
                ui.add_space(10.);
                let busy = self.pending.is_some();
                let draining = self.pending.as_ref().is_some_and(|pending| pending.generation != self.generation);
                let before = self.alias.clone();
                let field = TextField::new("SSH host or alias", Bind::bound(&mut self.alias))
                    .placeholder("user@host or SSH alias")
                    .sizing(Sizing::Fill)
                    .enabled(!busy || draining)
                    .show(ui);
                if self.focus_alias && (!busy || draining) {
                    field.response.request_focus();
                    self.focus_alias = false;
                }
                if before != self.alias {
                    self.connected = None;
                    self.error = None;
                }
                caption(ui, "Configure SSH and verify the host key before connecting.");
                let enter = field.response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                let ready = !busy && !self.alias.trim().is_empty();
                if Button::new(if self.connected.is_some() { "Refresh" } else { "Connect" })
                    .variant(Variant::PRIMARY)
                    .enabled(ready)
                    .show(ui)
                    .clicked()
                    || (enter && ready)
                {
                    self.connect(ui.ctx());
                }
                if draining {
                    caption(ui, "The previous connection is closing. You can enter a different host now.");
                } else if busy {
                    caption(ui, "Waiting for the SSH provider… You can return to this computer while it finishes.");
                }
                if let Some(error) = &self.error {
                    Text::new(format!("Remote request failed: {error}")).show(ui);
                    caption(
                        ui,
                        "Check your SSH key, known host and provider subsystem. The CLI can show SSH diagnostics.",
                    );
                }
                if let Some(host) = &mut self.connected {
                    ui.add_space(15.);
                    if let Some(id) = host.show(ui, busy) {
                        let destination = host.destination.clone();
                        host.checked = None;
                        self.start(ui.ctx(), move || {
                            machine_state(&destination, id)
                                .map(|state| Reply::Checked(id, state))
                                .map_err(|error| error.to_string())
                        });
                    }
                }
            });
        });
    }
}

impl Connected {
    fn show(&self, ui: &mut Ui, busy: bool) -> Option<MachineId> {
        section(ui, "Remote provider");
        let info = &self.report.host;
        Text::new(format!("{}   ·   {}   ·   {}", info.os, info.arch, info.backend)).role(TypeRole::Title).show(ui);
        caption(
            ui,
            match &info.status {
                BackendStatus::Available | BackendStatus::NativeReady => "Virtualization available",
                BackendStatus::Unavailable { reason } => reason,
                BackendStatus::Planned => "Virtualization support is planned.",
                BackendStatus::Unsupported => "Virtualization is not supported.",
            },
        );
        caption(
            ui,
            if self.report.operations.start_from_disk || self.report.operations.power {
                "The server offers some power operations through the CLI. This view is read-only."
            } else {
                "The server does not offer remote power operations."
            },
        );
        if !self.report.operations.managed_state {
            caption(ui, "This provider reports definitions but not live VM state.");
        }
        ui.add_space(12.);
        section(ui, "Remote machines");
        if self.machines.is_empty() {
            caption(ui, "No remote machines.");
        }
        let mut check = None;
        for machine in &self.machines {
            ui.push_id(machine.id, |ui| {
                egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                    Text::new(machine.config.name.clone()).role(TypeRole::Title).show(ui);
                    caption(ui, &machine.config.guest);
                    if self.report.operations.managed_state
                        && Button::new("Check status").variant(Variant::SECONDARY).enabled(!busy).show(ui).clicked()
                    {
                        check = Some(machine.id);
                    }
                    if let Some((id, state)) = &self.checked
                        && *id == machine.id
                    {
                        caption(ui, &format!("Last checked: {}", state.as_deref().unwrap_or("Not reported")));
                    }
                });
            });
        }
        check
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_during_a_request_is_immediate_and_discards_its_reply_after_reopen() {
        let mut page = Page::default();
        page.open();
        let (send, reply) = mpsc::channel();
        page.pending = Some(Pending { generation: page.generation, reply });
        page.alias = "first-host".into();
        page.poll();
        assert!(page.pending.is_some());
        page.close();
        assert!(!page.is_open());
        assert!(page.alias.is_empty());
        page.open();
        page.alias = "second-host".into();
        send.send(Err("first host failed".into())).unwrap();
        page.poll();
        assert_eq!(page.alias, "second-host");
        assert!(page.error.is_none());
        assert!(page.connected.is_none());
        assert!(page.pending.is_none());
    }

    #[test]
    fn initial_ui_focuses_alias_and_invalid_alias_does_not_start_ssh() {
        let ctx = Context::default();
        let mut page = Page::default();
        page.open();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 700.))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| page.show(ui));
        assert!(!output.shapes.is_empty());
        output.textures_delta.clear();
        assert!(ctx.memory(|memory| memory.focused().is_some()));
        assert!(!page.focus_alias);
        assert!(page.pending.is_none());
        page.alias = "-option".into();
        page.connect(&ctx);
        assert!(page.error.is_some());
        assert!(page.pending.is_none());
    }

    #[test]
    fn status_updates_only_the_connected_remote_machine() {
        let mut page = Page::default();
        page.open();
        let id = MachineId::new_v4();
        let second = MachineId::new_v4();
        let def = |id| Machine { id, config: Default::default(), disk: None, forwards: Vec::new() };
        page.connected = Some(Connected {
            destination: "example-host".parse().unwrap(),
            report: HostReport {
                host: boxcraft_provider::ServerHost {
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    backend: "KVM".into(),
                    status: BackendStatus::Available,
                },
                operations: boxcraft_provider::Capabilities {
                    managed_state: true,
                    start_from_disk: false,
                    power: false,
                },
            },
            machines: vec![def(id), def(second)],
            checked: None,
        });
        let (send, reply) = mpsc::channel();
        page.pending = Some(Pending { generation: page.generation, reply });
        send.send(Ok(Reply::Checked(id, Some("running".into())))).unwrap();
        page.poll();
        let connection = page.connected.unwrap();
        assert_eq!(connection.checked, Some((id, Some("running".into()))));
        assert_eq!(connection.machines[1].id, second);
    }
}
