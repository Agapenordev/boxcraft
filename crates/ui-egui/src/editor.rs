use super::{action, caption, heading};
use boxcraft_engine::{Architecture, Definition, Firmware, MachineId, Network, SetupPlan};
use craft_theme::Variant;
use craft_ui::buttons::Button;
use craft_ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft_ui::display::Text;
use craft_ui::text::TextField;
use egui::Ui;
use std::path::PathBuf;

pub struct Editor {
    pub id: Option<MachineId>,
    pub iso: Option<PathBuf>,
    pub fixed_disk: bool,
    hint: String,
    expanded: bool,
    suggested: Definition,
    name: String,
    guest: String,
    cpus: String,
    memory: String,
    disk: String,
    network: Network,
    architecture: Architecture,
    firmware: Firmware,
}

pub enum Event {
    ChooseIso,
    Catalog,
    Save,
    Install,
    Cancel,
}

impl Editor {
    pub fn new(id: Option<MachineId>, config: Definition) -> Self {
        Self {
            id,
            iso: None,
            fixed_disk: false,
            hint: String::new(),
            expanded: true,
            suggested: config.clone(),
            name: config.name,
            guest: config.guest,
            cpus: config.cpus.to_string(),
            memory: config.memory_mib.to_string(),
            disk: config.disk_gib.to_string(),
            network: config.network,
            architecture: config.architecture,
            firmware: config.firmware,
        }
    }

    pub fn suggest(&mut self, iso: PathBuf, plan: SetupPlan) {
        let old = &self.suggested;
        let next = plan.config;
        // Switching installers updates untouched defaults, preserving overrides.
        if self.name.is_empty() || self.name == old.name {
            self.name.clone_from(&next.name);
        }
        if self.guest == old.guest {
            self.guest.clone_from(&next.guest);
        }
        if self.cpus == old.cpus.to_string() {
            self.cpus = next.cpus.to_string();
        }
        if self.memory == old.memory_mib.to_string() {
            self.memory = next.memory_mib.to_string();
        }
        if self.disk == old.disk_gib.to_string() {
            self.disk = next.disk_gib.to_string();
        }
        if self.architecture == old.architecture {
            self.architecture = next.architecture;
        }
        if self.firmware == old.firmware {
            self.firmware = next.firmware;
        }
        self.expanded = next.name.is_empty()
            || self.architecture != next.architecture
            || self.firmware != next.firmware
            || self.cpus != next.cpus.to_string()
            || self.memory != next.memory_mib.to_string()
            || self.disk != next.disk_gib.to_string();
        self.suggested = next;
        self.iso = Some(iso);
        let modes = match plan.boot.map(|m| (m.bios, m.uefi)) {
            Some((true, true)) => " · BIOS and UEFI",
            Some((true, false)) => " · BIOS",
            Some((false, true)) => " · UEFI",
            _ => "",
        };
        self.hint = format!(
            "{} · {}{modes}\n{}",
            plan.source,
            plan.architecture.unwrap_or("Architecture unknown"),
            plan.guidance
        );
    }

    pub fn definition(&self) -> Result<Definition, String> {
        let definition = Definition {
            name: self.name.trim().to_owned(),
            guest: self.guest.trim().to_owned(),
            cpus: self.cpus.trim().parse().map_err(|_| "Enter a whole CPU count")?,
            memory_mib: self.memory.trim().parse().map_err(|_| "Enter memory in whole MiB")?,
            disk_gib: self.disk.trim().parse().map_err(|_| "Enter disk size in whole GiB")?,
            network: self.network,
            architecture: self.architecture,
            firmware: self.firmware,
        };
        definition.validate().map_err(|err| err.to_string())?;
        Ok(definition)
    }

    pub fn show(&mut self, ui: &mut Ui, can_install: bool) -> Option<Event> {
        let mut event = None;
        let new = self.id.is_none();
        heading(ui, if new { "New virtual machine" } else { "Edit virtual machine" });
        if new {
            caption(ui, "Choose an installer for suggested settings, or fill in the details yourself.");
            ui.add_space(12.);
            ui.horizontal(|ui| {
                if action(ui, "Choose ISO", "folder_open", Variant::SECONDARY) {
                    event = Some(Event::ChooseIso);
                }
                if action(ui, "Download ISO", "arrow_line_down", Variant::GHOST) {
                    event = Some(Event::Catalog);
                }
                if let Some(iso) = &self.iso {
                    Text::new(iso.file_name().unwrap_or_default().to_string_lossy().into_owned()).show(ui);
                }
            });
            if !self.hint.is_empty() {
                caption(ui, &self.hint);
            }
        }
        ui.add_space(18.);
        super::section(ui, "Machine");
        field(ui, "Name", &mut self.name, "My virtual machine");
        field(ui, "Guest OS", &mut self.guest, "Operating system");
        ui.add_space(14.);
        super::section(ui, "Hardware");
        if self.expanded {
            self.hardware(ui);
        } else {
            Text::new(format!(
                "{} {}   ·   {} MiB memory   ·   {} GiB disk   ·   {}",
                self.cpus,
                if self.cpus == "1" { "virtual CPU" } else { "virtual CPUs" },
                self.memory,
                self.disk,
                self.network.label()
            ))
            .show(ui);
            caption(ui, &format!("{}  ·  Firmware  {}", self.architecture.label(), self.firmware.label()));
            if action(ui, "Customize hardware", "settings", Variant::SECONDARY) {
                self.expanded = true;
            }
        }

        ui.add_space(18.);
        caption(
            ui,
            if new && can_install && self.iso.is_some() {
                "Create machine saves settings only. Install OS also opens a disk review."
            } else if self.fixed_disk {
                "CPU, memory and network changes apply at the next disk boot."
            } else {
                "Live ISO sessions run without a writable disk or a network adapter."
            },
        );
        ui.add_space(8.);
        ui.horizontal(|ui| {
            if action(ui, if new { "Create machine" } else { "Save changes" }, "save", Variant::PRIMARY) {
                event = Some(Event::Save);
            }
            if new && can_install && self.iso.is_some() && action(ui, "Install OS…", "drive", Variant::SECONDARY) {
                event = Some(Event::Install);
            }
            if Button::new("Cancel").show(ui).clicked() {
                event = Some(Event::Cancel);
            }
        });
        event
    }

    fn hardware(&mut self, ui: &mut Ui) {
        if self.fixed_disk {
            Text::new(format!(
                "{}   ·   {}   ·   {} GiB disk",
                self.architecture.label(),
                self.firmware.label(),
                self.disk
            ))
            .show(ui);
            caption(ui, "Architecture, firmware and capacity are fixed for this disk.");
        } else {
            choices(ui, "Architecture", &mut self.architecture, Architecture::ALL, Architecture::label);
            choices(ui, "Firmware", &mut self.firmware, Firmware::ALL, Firmware::label);
        }
        field(ui, "Virtual CPUs", &mut self.cpus, "Count");
        field(ui, "Memory (MiB)", &mut self.memory, "MiB");
        if !self.fixed_disk {
            field(ui, "Disk (GiB)", &mut self.disk, "GiB");
        }
        ui.horizontal_wrapped(|ui| {
            field_label(ui, "Network");
            for mode in Network::ALL {
                if Button::new(mode.label())
                    .variant(if self.network == mode { Variant::PRIMARY } else { Variant::SECONDARY })
                    .selected(self.network == mode)
                    .enabled(!super::PERSISTENT_HOST || matches!(mode, Network::Disconnected | Network::Nat))
                    .show(ui)
                    .clicked()
                {
                    self.network = mode;
                }
            }
        });
    }
}

fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &'static str,
    current: &mut T,
    all: &[T],
    title: fn(T) -> &'static str,
) {
    ui.horizontal_wrapped(|ui| {
        field_label(ui, label);
        for &choice in all {
            let selected = choice == *current;
            if Button::new(title(choice))
                .variant(if selected { Variant::PRIMARY } else { Variant::SECONDARY })
                .selected(selected)
                .show(ui)
                .clicked()
            {
                *current = choice;
            }
        }
    });
}

fn field_label(ui: &mut Ui, label: &'static str) {
    ui.vertical(|ui| {
        ui.set_width(118.);
        Text::new(label).show(ui);
    });
}

fn field(ui: &mut Ui, label: &'static str, value: &mut String, hint: &'static str) {
    ui.horizontal(|ui| {
        field_label(ui, label);
        ui.allocate_ui(egui::vec2(ui.available_width(), 30.), |ui| {
            TextField::new(label, Bind::bound(value)).id_salt(label).placeholder(hint).sizing(Sizing::Fill).show(ui);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{Definition, Editor, Network, SetupPlan};

    #[test]
    fn choosing_a_second_installer_preserves_user_changes() {
        let mut editor = Editor::new(None, Definition::default());
        let plan = |guest: &str, cpus| SetupPlan {
            config: Definition { name: guest.into(), guest: guest.into(), cpus, ..Definition::default() },
            source: "ISO filename",
            volume: None,
            boot: None,
            architecture: None,
            guidance: "",
        };
        editor.suggest("debian.iso".into(), plan("Debian", 2));
        assert!(!editor.expanded);
        editor.name = "Lab".into();
        editor.memory = "6144".into();
        editor.network = Network::HostOnly;
        editor.suggest("fedora.iso".into(), plan("Fedora", 4));
        let config = editor.definition().unwrap();
        assert_eq!(config.name, "Lab");
        assert_eq!(config.guest, "Fedora");
        assert_eq!(config.cpus, 4);
        assert_eq!(config.memory_mib, 6144);
        assert_eq!(config.network, Network::HostOnly);
    }
}
