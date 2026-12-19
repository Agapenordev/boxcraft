use super::*;
use boxcraft_engine::{boot_desktop, compatibility};
use craft_ui::menu::{MenuBar, MenuItem, MenuTitle};

#[derive(Clone, Copy)]
enum Command {
    New,
    Settings,
    Download,
    Inspect,
    Reload,
    Remove,
    About,
    Start,
    Media,
    Console,
}

impl Desktop {
    fn execute(&mut self, cmd: Command) {
        let selected = self.selection;
        self.about = false;
        self.preview = None;
        self.confirm_remove = false;
        self.message.clear();
        match cmd {
            Command::New => self.editor = Some(Editor::new(None, Definition::default())),
            Command::Download => self.catalog = Some(Default::default()),
            Command::Inspect => self.dialogs.ask(
                FileDialog::open().title("Inspect a virtual appliance").filter("Virtual appliance", &["ova", "ovf"]),
                Pick::Appliance,
            ),
            Command::Reload => self.reload(),
            Command::About => self.about = true,
            Command::Remove => self.confirm_remove = true,
            Command::Console => {
                if let Some(r) = &mut self.session {
                    r.visible = r.session.console().is_some()
                }
            }
            Command::Settings => {
                if let Some(id) = selected
                    && let Ok(m) = self.manager.get(id)
                {
                    self.editor = Some(Editor::new(Some(id), m.config.clone()));
                }
            }
            Command::Media => self.choose_iso(selected),
            Command::Start => {
                if let Some(id) = selected
                    && let Ok(m) = self.manager.get(id)
                {
                    if self.session.is_some() {
                        return;
                    }
                    let Some(path) = self.media.get(&id) else {
                        self.choose_iso(Some(id));
                        return;
                    };
                    match boot_desktop(&m.config, path, &self.selected_devices) {
                        Ok(s) => {
                            self.session = Some(Running::new(id, m.config.name.clone(), s));
                            self.selected_devices = Default::default();
                            self.devices = None;
                        }
                        Err(e) => self.message = e,
                    }
                }
            }
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        use Command::*;
        let available = self.editor.is_none() && self.catalog.is_none();
        let selected = available && self.selection.is_some() && self.preview.is_none() && !self.about;
        let active = self.session.as_ref().is_some_and(|r| Some(r.id) == self.selection);
        let idle = selected && !active;
        let console = self.session.as_ref().is_some_and(|r| r.session.console().is_some());
        let start = idle
            && self.session.is_none()
            && self.selection.is_some_and(|id| self.media.contains_key(&id))
            && matches!(self.host.status, Status::Available { .. } | Status::NativeReady);
        let pick = std::cell::Cell::new(None);
        let item = |ui: &mut Ui, label: &'static str, cmd: Command, enabled: bool| {
            if MenuItem::new(label).enabled(enabled).show(ui).ran {
                pick.set(Some(cmd))
            }
        };
        ui.horizontal(|ui| {
            ui.add_space(8.);
            Icon::new(IconId::new("cube").into()).show(ui);
            Text::new("BoxCraft").role(TypeRole::Heading).show(ui);
            ui.add_space(16.);
            MenuBar::new(
                "Main menu",
                vec![
                    MenuTitle::new("&File", |ui| {
                        item(ui, "Download ISO…", Download, available);
                        item(ui, "Inspect appliance…", Inspect, available);
                        item(ui, "Reload library", Reload, available);
                    }),
                    MenuTitle::new("&Machine", |ui| {
                        item(ui, "New…", New, available);
                        item(ui, "Settings…", Settings, idle);
                        item(ui, "Choose ISO…", Media, idle);
                        item(ui, "Start live ISO", Start, start);
                        item(ui, "Show console", Console, console);
                        item(ui, "Remove…", Remove, idle);
                    }),
                    MenuTitle::new("&Help", |ui| item(ui, "About and keyboard shortcuts", About, available)),
                ],
            )
            .show(ui);
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.add_space(7.);
            for (name, icon, cmd, enabled) in [
                ("New", "plus", New, available),
                ("Download ISO", "arrow_line_down", Download, available),
                ("Inspect appliance", "file_text", Inspect, available),
                ("Settings", "settings", Settings, idle),
                ("Choose ISO", "folder_open", Media, idle),
            ] {
                if Button::new(name).icon(IconId::new(icon)).variant(Variant::GHOST).enabled(enabled).show(ui).clicked()
                {
                    pick.set(Some(cmd))
                }
            }
            if Button::new(if console { "Show console" } else { "Start live ISO" })
                .icon(IconId::new("play_filled"))
                .variant(Variant::PRIMARY)
                .enabled(start || console)
                .show(ui)
                .clicked()
            {
                pick.set(Some(if console { Console } else { Start }));
            }
        });
        ui.add_space(5.);
        if let Some(cmd) = pick.get() {
            self.execute(cmd)
        }
    }

    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        ui.add_space(14.);
        heading(ui, "Virtual machines");
        caption(ui, "Choose a starting point for your first machine.");
        ui.add_space(16.);
        for (name, icon, cmd, hint) in [
            (
                "New machine",
                "plus",
                Command::New,
                "Start with a local installer or configure hardware now and choose media later.",
            ),
            (
                "Download ISO",
                "arrow_line_down",
                Command::Download,
                "Browse Ubuntu, Debian, Alpine and FreeDOS. Verify the image before setup.",
            ),
            (
                "Inspect appliance",
                "file_text",
                Command::Inspect,
                "Review the machines, disks and networks in an OVF or OVA export.",
            ),
        ] {
            ui.separator();
            if action(ui, name, icon, Variant::SECONDARY) {
                self.execute(cmd)
            }
            caption(ui, hint);
            ui.add_space(9.);
        }
    }
    pub(super) fn details(&mut self, ui: &mut Ui, id: MachineId) {
        let Ok(m) = self.manager.get(id) else { return };
        let cfg = m.config.clone();
        let running = self.session.as_ref().filter(|s| s.id == id);
        ui.horizontal_wrapped(|ui| {
            heading(ui, &cfg.name);
            Badge::new(running.map_or("Powered off", Running::status)).show(ui);
        });
        let path = self.media.get(&id);
        let file = path.and_then(|p| p.file_name()).map(|p| p.to_string_lossy().into_owned()).unwrap_or("Empty".into());
        let firmware = compatibility(&cfg);
        let fw = firmware.as_ref().map_or(cfg.firmware.label(), |f| f.label());
        if self.confirm_remove {
            Text::new("Remove this definition? Files on disk will be kept.").show(ui);
            ui.horizontal(|ui| {
                if action(ui, "Remove definition", "trash", Variant::DANGER) {
                    match self.manager.remove(id) {
                        Ok(()) => {
                            self.media.remove(&id);
                            self.select(self.manager.machines().first().map(|m| m.id));
                        }
                        Err(e) => self.message = e.to_string(),
                    }
                }
                if Button::new("Cancel").show(ui).clicked() {
                    self.confirm_remove = false;
                }
            });
            return;
        }
        let width = ui.available_width();
        let column = if width >= 570. { (width * 0.6).floor() } else { width };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(column);
                group(
                    ui,
                    "General",
                    "cube",
                    &[("Guest OS", &cfg.guest), ("Architecture", cfg.architecture.resolved().label())],
                );
                group(
                    ui,
                    "System",
                    "settings",
                    &[
                        ("Memory", &format!("{} MiB", cfg.memory_mib)),
                        ("Processors", &cfg.cpus.to_string()),
                        ("Firmware", fw),
                    ],
                );
                group(
                    ui,
                    "Storage",
                    "drive",
                    &[("Optical drive", &file), ("Planned disk", &format!("{} GiB", cfg.disk_gib))],
                );
                group(
                    ui,
                    "Network",
                    "network",
                    &[("Planned mode", cfg.network.label()), ("Live session", "Disconnected")],
                );
            });
            if width >= 570. {
                ui.vertical(|ui| {
                    section(ui, "Preview");
                    let size = egui::vec2(ui.available_width(), ui.available_width() * 0.60);
                    if let Some(t) = running.and_then(|r| r.texture.as_ref()) {
                        ui.image((t.id(), t.size_vec2() * (size.x / t.size_vec2().x).min(size.y / t.size_vec2().y)));
                    } else {
                        egui::Frame::NONE.fill(egui::Color32::from_gray(13)).corner_radius(6.).show(ui, |ui| {
                            ui.set_min_size(size);
                            ui.vertical_centered(|ui| {
                                ui.add_space(size.y * 0.35);
                                Icon::new(IconId::new("monitor").into()).show(ui);
                                Text::new(running.map_or("Powered off", Running::status)).show(ui);
                            });
                        });
                    }
                    ui.add_space(10.);
                    section(ui, "Live session");
                    caption(ui, "Read-only ISO. No writable guest disk or network. Changes are lost at power off.");
                });
            }
        });
        if let Some(r) = running {
            if r.session.console().is_some() {
                if action(ui, "Show console", "monitor", Variant::PRIMARY) {
                    self.execute(Command::Console);
                }
            } else {
                caption(ui, "The native console opens separately. Close it to end the session.");
            }
            return;
        }
        if let Err(reason) = firmware {
            caption(ui, &reason);
        }
        if path.is_none() {
            caption(ui, "Choose an ISO to start a temporary session.");
        }
        if width < 570. {
            caption(ui, "Live boot has no writable disk or network. Changes are discarded.")
        }
        ui.horizontal_wrapped(|ui| {
            if cfg!(all(target_os = "linux", target_arch = "x86_64"))
                && action(ui, "USB & GPU", "settings", Variant::SECONDARY)
            {
                self.devices = Some(boxcraft_engine::devices());
            }
            if action(ui, "Remove", "trash", Variant::GHOST) {
                self.confirm_remove = true;
            }
        });
        if let Some(devices) = &self.devices {
            caption(
                ui,
                "Optional for this boot only. Selected devices leave the host and become accessible to the guest.",
            );
            if devices.is_empty() {
                caption(ui, "No devices found.")
            }
            for d in devices {
                let target = if d.gpu { &mut self.selected_devices.gpu } else { &mut self.selected_devices.usb };
                let chosen = target.as_ref() == Some(&d.id);
                let label = format!("{}   ·   {}", d.id, d.label);
                if Button::new(label)
                    .selected(chosen)
                    .enabled(d.blocked.is_none())
                    .variant(if chosen { Variant::PRIMARY } else { Variant::SECONDARY })
                    .show(ui)
                    .clicked()
                {
                    *target = if chosen { None } else { Some(d.id.clone()) };
                }
                if let Some(msg) = &d.blocked {
                    caption(ui, msg);
                }
            }
        }
    }
}
fn group(ui: &mut Ui, name: &'static str, icon: &'static str, items: &[(&str, &str)]) {
    ui.separator();
    ui.horizontal(|ui| {
        Icon::new(IconId::new(icon).into()).show(ui);
        Text::new(name).role(TypeRole::Title).show(ui);
    });
    for &(key, value) in items {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(118.);
                caption(ui, key);
            });
            Text::new(value.to_string()).show(ui);
        });
    }
    ui.add_space(3.);
}
