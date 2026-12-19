//! The native Craft manager. Media selections live only in this window.
mod editor;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use boxcraft_engine::{
    Appliance, Definition, Host, LiveSession, MachineId, Manager, Status, check_vm_creation, inspect, plan_install,
};
use craft_behavior::IconId;
use craft_dialogs::{Answer, Dialogs, FileDialog, Wake};
use craft_theme::{AppDefaults, AppId, ComponentSet, ModeChoice, Size, ThemeId, ThemePair, TypeRole, Variant};
use craft_ui::buttons::Button;
use craft_ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft_ui::display::{Badge, Icon, Shade, Text};
use craft_ui::runtime::frame::FrameInput;
use craft_ui::shell::{SuiteFollow, app::ShellApp};
use craft_ui::text::TextField;
use editor::{Editor, Event};
use egui::{Context, Panel, ScrollArea, Ui};

enum Pick {
    Installer(Option<MachineId>),
    Appliance,
}

pub struct Desktop {
    manager: Manager,
    host: Host,
    appearance: SuiteFollow,
    selection: Option<MachineId>,
    editor: Option<Editor>,
    filter: String,
    confirm_remove: bool,
    message: String,
    media: HashMap<MachineId, PathBuf>,
    dialogs: Dialogs<Pick>,
    preview: Option<(PathBuf, Appliance)>,
    session: Option<(MachineId, LiveSession)>,
}

impl Desktop {
    pub fn new(ctx: &Context, manager: Manager, installer: Option<PathBuf>) -> Self {
        let selection = manager.machines().first().map(|m| m.id);
        let app = AppId::parse("boxcraft").expect("valid suite app ID");
        let appearance = SuiteFollow::open(
            ctx,
            app,
            AppDefaults {
                theme: ThemePair::same(ThemeId::parse("craft.artcraft").expect("valid theme ID")),
                mode: ModeChoice::Dark,
                size: Size::Comfortable,
                sizes: Default::default(),
                set: ComponentSet::Creative,
            },
        );
        let ctx = ctx.clone();
        let mut desktop = Self {
            manager,
            host: Host::probe(),
            appearance,
            selection,
            editor: selection.is_none().then(|| Editor::new(None, Definition::default())),
            filter: String::new(),
            confirm_remove: false,
            message: String::new(),
            media: HashMap::new(),
            dialogs: Dialogs::new(Wake::new(move || ctx.request_repaint())),
            session: None,
            preview: None,
        };
        if let Some(iso) = installer {
            desktop.editor = Some(Editor::new(None, Definition::default()));
            desktop.attach(None, iso);
        }
        desktop
    }

    fn select(&mut self, id: Option<MachineId>) {
        self.preview = None;
        self.selection = id;
        self.editor = id.is_none().then(|| Editor::new(None, Definition::default()));
        self.confirm_remove = false;
        self.message.clear();
    }

    fn reload(&mut self) {
        if let Err(err) = self.manager.reload() {
            self.message = err.to_string();
            return;
        }
        self.host = Host::probe();
        let selection = self
            .selection
            .filter(|id| self.manager.get(*id).is_ok())
            .or_else(|| self.manager.machines().first().map(|m| m.id));
        self.select(selection);
        self.media.retain(|id, _| self.manager.get(*id).is_ok());
        self.message = "Library reloaded".into();
    }

    fn library(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            Text::new("Machines").role(TypeRole::Title).show(ui);
            Badge::count(self.manager.machines().len() as u32).show(ui);
        });
        ui.add_space(10.);
        ui.allocate_ui(egui::vec2(ui.available_width(), 32.), |ui| {
            TextField::search("Search machines", Bind::bound(&mut self.filter))
                .placeholder("Search machines")
                .sizing(Sizing::Fill)
                .show(ui);
        });
        ui.add_space(8.);
        let query = self.filter.to_lowercase();
        let mut chosen = None;
        let mut shown = false;
        ScrollArea::vertical().show(ui, |ui| {
            for machine in self.manager.machines() {
                let cfg = &machine.config;
                if !cfg.name.to_lowercase().contains(&query) && !cfg.guest.to_lowercase().contains(&query) {
                    continue;
                }
                shown = true;
                let selected = self.preview.is_none()
                    && self.editor.as_ref().is_none_or(|e| e.id.is_some())
                    && Some(machine.id) == self.selection;
                let clicked = ui
                    .allocate_ui(egui::vec2(ui.available_width(), 34.), |ui| {
                        Button::new(cfg.name.clone())
                            .id_salt(machine.id.as_u128())
                            .icon(IconId::new("monitor"))
                            .variant(if selected { Variant::PRIMARY } else { Variant::GHOST })
                            .selected(selected)
                            .enabled(self.editor.is_none())
                            .sizing(Sizing::Fill)
                            .show(ui)
                            .clicked()
                    })
                    .inner;
                if clicked {
                    chosen = Some(machine.id);
                }
            }
            if !shown {
                caption(
                    ui,
                    if self.manager.machines().is_empty() {
                        "Your machines will appear here."
                    } else {
                        "No matching machines"
                    },
                );
            }
        });
        if let Some(id) = chosen {
            self.select(Some(id));
        }
    }

    fn host_info(&mut self, ui: &mut Ui) {
        section(ui, "This computer");
        Text::new(format!("{}  ·  {}", self.host.os, self.host.arch)).show(ui);
        match &self.host.status {
            Status::Available { api_version, .. } => {
                caption(ui, &format!("{} API {api_version} available", self.host.backend));
                if action(ui, "Check virtualization", "check", Variant::SECONDARY) {
                    self.message =
                        check_vm_creation().err().unwrap_or_else(|| "KVM created and released an empty VM.".into());
                }
            }
            Status::Unavailable { reason } => caption(ui, reason),
            Status::Planned => caption(ui, &format!("{} support is planned.", self.host.backend)),
            Status::Unsupported => caption(ui, "No supported backend"),
        }
    }

    fn choose_iso(&mut self, machine: Option<MachineId>) {
        self.dialogs.ask(
            FileDialog::open().title("Choose a trusted installer image").filter("ISO image", &["iso"]),
            Pick::Installer(machine),
        );
    }

    pub fn preview_appliance(&mut self, path: PathBuf) {
        match inspect(&path) {
            Ok(appliance) => {
                self.message.clear();
                self.preview = Some((path, appliance));
            }
            Err(err) => self.message = err.to_string(),
        }
    }

    fn attach(&mut self, id: Option<MachineId>, path: PathBuf) {
        self.message.clear();
        if let Some(id) = id {
            self.media.insert(id, path);
        } else if let Some(editor) = &mut self.editor {
            match plan_install(&path) {
                Ok(plan) => editor.suggest(path, plan),
                Err(err) => self.message = err.to_string(),
            }
        }
    }

    fn save(&mut self) -> Result<(), String> {
        let Some(editor) = &self.editor else { return Ok(()) };
        let config = editor.definition()?;
        let id = if let Some(id) = editor.id {
            self.manager.update(id, config).map_err(|err| err.to_string())?;
            id
        } else {
            self.manager.create(config).map_err(|err| err.to_string())?
        };
        if let Some(path) = &editor.iso {
            self.media.insert(id, path.clone());
        }
        self.filter.clear();
        self.select(Some(id));
        self.message = "Machine definition saved".into();
        Ok(())
    }

    fn details(&mut self, ui: &mut Ui, id: MachineId) {
        let Ok(machine) = self.manager.get(id) else { return };
        let cfg = machine.config.clone();
        heading(ui, &cfg.name);
        caption(ui, &cfg.guest);
        ui.add_space(20.);
        section(ui, "Configuration");
        ui.vertical(|ui| {
            for (label, value) in [
                ("Virtual CPUs", cfg.cpus.to_string()),
                ("Memory", format!("{} MiB", cfg.memory_mib)),
                ("Planned disk", format!("{} GiB", cfg.disk_gib)),
                ("Planned network", cfg.network.label().into()),
                ("Machine ID", id.to_string()),
            ] {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(150.);
                        caption(ui, label);
                    });
                    Text::new(value).show(ui);
                });
            }
        });
        ui.add_space(16.);
        if self.confirm_remove {
            Text::new("Remove this definition? Files on disk will be kept.").show(ui);
            ui.horizontal(|ui| {
                if action(ui, "Remove definition", "trash", Variant::DANGER) {
                    match self.manager.remove(id) {
                        Ok(()) => {
                            self.media.remove(&id);
                            self.select(self.manager.machines().first().map(|m| m.id));
                        }
                        Err(err) => self.message = err.to_string(),
                    }
                }
                if Button::new("Cancel").show(ui).clicked() {
                    self.confirm_remove = false;
                }
            });
            return;
        }
        let running = self.session.as_ref().is_some_and(|(active, _)| *active == id);
        if !running {
            ui.horizontal(|ui| {
                if action(ui, "Edit", "pencil", Variant::SECONDARY) {
                    self.editor = Some(Editor::new(Some(id), cfg));
                    self.message.clear();
                }
                if action(ui, "Remove", "trash", Variant::GHOST) {
                    self.confirm_remove = true;
                }
            });
        }
        ui.add_space(20.);
        ui.separator();
        ui.add_space(16.);
        section(ui, "Live session");
        if running {
            Text::new("Console open in QEMU").role(TypeRole::Title).show(ui);
            caption(ui, "Close the console to end the session. Closing BoxCraft leaves the console open.");
            return;
        }
        if !cfg!(all(target_os = "linux", target_arch = "x86_64"))
            || !matches!(self.host.status, Status::Available { .. })
        {
            caption(ui, "Live boot requires Linux x86-64 with KVM and QEMU.");
            return;
        }
        caption(ui, "Boot a trusted BIOS ISO in QEMU. Changes are discarded on exit.");
        caption(ui, "Read-only ISO  ·  No writable disk  ·  No network");
        ui.add_space(12.);
        if let Some(path) = self.media.get(&id) {
            Text::new(path.display().to_string()).show(ui);
        }
        ui.horizontal(|ui| {
            if action(ui, "Choose ISO", "folder_open", Variant::SECONDARY) {
                self.choose_iso(Some(id));
            }
            if let Some(path) = self.media.get(&id)
                && Button::new("Boot live ISO")
                    .icon(IconId::new("play"))
                    .variant(Variant::PRIMARY)
                    .enabled(self.session.is_none())
                    .show(ui)
                    .clicked()
            {
                match self.manager.boot_live(id, path) {
                    Ok(session) => {
                        self.session = Some((id, session));
                        ui.ctx().request_repaint();
                        self.message = "Live session launched in a separate window".into();
                    }
                    Err(err) => self.message = err,
                }
            }
        });
        if self.session.is_some() {
            caption(ui, "Close the other live console before starting another.");
        }
    }

    fn body(&mut self, ui: &mut Ui) {
        ui.set_max_width(640.);
        ui.spacing_mut().item_spacing.y = 7.;
        if let Some((path, preview)) = &self.preview {
            heading(ui, "Appliance preview");
            caption(ui, &path.display().to_string());
            ui.add_space(14.);
            section(ui, "Declared resources");
            Text::new(format!(
                "Systems  {}    ·    Disks  {}    ·    Networks  {}",
                preview.systems.len(),
                preview.disks,
                preview.networks
            ))
            .show(ui);
            ui.add_space(12.);
            caption(ui, "Metadata only. Files and signatures have not been verified.");
            if action(ui, "Close preview", "x_circle", Variant::SECONDARY) {
                self.preview = None;
                return;
            }
            ui.add_space(16.);
            section(ui, "Virtual systems");
            for name in preview.systems.iter().take(128) {
                Text::new(name.chars().take(160).collect::<String>()).show(ui);
            }
            if preview.systems.len() > 128 {
                caption(ui, "Showing the first 128 systems. Use the CLI to list all systems.");
            }
        } else if let Some(editor) = &mut self.editor {
            let event = ui.push_id(editor.id, |ui| editor.show(ui, self.selection.is_some())).inner;
            match event {
                Some(Event::ChooseIso) => self.choose_iso(None),
                Some(Event::Save) => {
                    if let Err(err) = self.save() {
                        self.message = err;
                    }
                }
                Some(Event::Cancel) => self.select(self.selection),
                None => {}
            }
        } else if let Some(id) = self.selection {
            self.details(ui, id);
        }
    }
}

impl ShellApp for Desktop {
    fn frame_input(&mut self) -> FrameInput {
        FrameInput::new(Default::default())
    }

    fn suite_follow(&mut self) -> Option<&mut SuiteFollow> {
        Some(&mut self.appearance)
    }

    fn logic(&mut self, ctx: &Context) {
        for (pick, answer) in self.dialogs.take_answers() {
            match answer {
                Answer::Paths(paths) => {
                    if let Some(path) = paths.into_iter().next() {
                        match pick {
                            Pick::Installer(id) => self.attach(id, path),
                            Pick::Appliance => self.preview_appliance(path),
                        }
                    }
                }
                Answer::Unavailable(err) => self.message = err,
                _ => {}
            }
        }
        if let Some((_, session)) = &mut self.session {
            match session.try_wait() {
                Ok(None) => {
                    ctx.request_repaint_after(Duration::from_millis(500));
                    return;
                }
                Ok(Some(status)) if status.success() => self.message = "Live session ended".into(),
                Ok(Some(status)) => self.message = format!("QEMU exited with {status}. Check GTK and the ISO."),
                Err(err) => self.message = err.to_string(),
            }
            self.session = None;
        }
    }

    fn ui(&mut self, ui: &mut Ui) {
        Panel::top("toolbar").resizable(false).show(ui, |ui| {
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.add_space(8.);
                Icon::new(IconId::new("cube").into()).show(ui);
                Text::new("BoxCraft").role(TypeRole::Heading).show(ui);
                ui.add_space(18.);
                if Button::new("New machine")
                    .icon(IconId::new("plus"))
                    .variant(Variant::PRIMARY)
                    .enabled(self.editor.is_none())
                    .show(ui)
                    .clicked()
                {
                    self.preview = None;
                    self.editor = Some(Editor::new(None, Definition::default()));
                    self.message.clear();
                }
                if action(ui, "Inspect appliance", "file_text", Variant::GHOST) {
                    self.dialogs.ask(
                        FileDialog::open()
                            .title("Inspect a virtual appliance")
                            .filter("Virtual appliance", &["ova", "ovf"]),
                        Pick::Appliance,
                    );
                }
                if Button::new("Reload")
                    .icon(IconId::new("refresh"))
                    .variant(Variant::GHOST)
                    .enabled(self.editor.is_none() || self.manager.machines().is_empty())
                    .show(ui)
                    .clicked()
                {
                    self.reload();
                }
            });
            ui.add_space(6.);
        });
        Panel::bottom("status").resizable(false).show(ui, |ui| {
            ui.add_space(4.);
            if self.message.is_empty() {
                caption(ui, &self.manager.path().display().to_string());
            } else {
                Text::new(self.message.clone()).show(ui);
            }
            ui.add_space(4.);
        });
        Panel::left("sidebar").exact_size(248.).resizable(false).show(ui, |ui| {
            Panel::bottom("host").resizable(false).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(12).show(ui, |ui| self.host_info(ui));
            });
            egui::Frame::NONE.inner_margin(12).show(ui, |ui| self.library(ui));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                egui::Frame::NONE.inner_margin(26).show(ui, |ui| self.body(ui));
            });
        });
        self.dialogs.show_pending::<eframe::Frame>(None);
    }
}

fn caption(ui: &mut Ui, value: &str) {
    Text::new(value.to_owned()).shade(Shade::Muted).show(ui);
}

fn section(ui: &mut Ui, value: &'static str) {
    Text::new(value).role(TypeRole::SectionCaption).show(ui);
    ui.add_space(6.);
}

fn heading(ui: &mut Ui, value: &str) {
    Text::new(value.to_owned()).role(TypeRole::PageTitle).show(ui);
    ui.add_space(4.);
}

fn action(ui: &mut Ui, text: &'static str, icon: &'static str, variant: Variant) -> bool {
    Button::new(text).icon(IconId::new(icon)).variant(variant).show(ui).clicked()
}
