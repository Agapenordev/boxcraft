//! Preview an appliance without touching its disks; only an explicit import starts a background copy.
use super::*;
use boxcraft_engine::{Appliance, Architecture, Firmware};
use craft_ui::choice::Checkbox;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) struct Preview {
    path: PathBuf,
    appliance: Appliance,
    form: ImportForm,
    result: Option<Receiver<Result<MachineId, String>>>,
    error: String,
}

#[derive(Default)]
struct ImportForm {
    name: String,
    architecture: Option<Architecture>,
    firmware: Option<Firmware>,
    trusted: bool,
}

struct ImportRequest {
    name: String,
    architecture: Architecture,
    firmware: Firmware,
}

impl ImportForm {
    fn request(&self, enabled: bool) -> Option<ImportRequest> {
        let (architecture, firmware) = (self.architecture?, self.firmware?);
        let name = self.name.trim();
        if enabled
            && self.trusted
            && !name.is_empty()
            && name.chars().count() <= 80
            && !name.chars().any(char::is_control)
            && matches!(
                (architecture, firmware),
                (Architecture::X86, Firmware::Bios) | (Architecture::X86_64, Firmware::Bios | Firmware::Uefi)
            )
        {
            Some(ImportRequest { name: name.to_owned(), architecture, firmware })
        } else {
            None
        }
    }
}

impl Preview {
    pub(super) fn new(path: PathBuf, appliance: Appliance) -> Self {
        let name = appliance.systems.first().cloned().unwrap_or_default();
        Self { path, appliance, form: ImportForm { name, ..ImportForm::default() }, result: None, error: String::new() }
    }

    pub(super) fn importing(&self) -> bool {
        self.result.is_some()
    }

    pub(super) fn show(&mut self, ui: &mut Ui, library: &Path, idle: bool) -> bool {
        heading(ui, "Appliance preview");
        caption(ui, &self.path.display().to_string());
        if self.importing() {
            Text::new("Copying the virtual disk…").role(TypeRole::Title).show(ui);
            caption(ui, "Large disks can take a few minutes. The source files will not be changed.");
            return false;
        }
        ui.add_space(14.);
        section(ui, "Declared resources");
        Text::new(format!(
            "Systems  {}    ·    Disks  {}    ·    Networks  {}",
            self.appliance.systems.len(),
            self.appliance.disks,
            self.appliance.networks,
        ))
        .show(ui);
        caption(ui, "Preview only. Files and signatures have not been verified.");
        ui.add_space(12.);
        section(ui, "Virtual systems");
        for name in self.appliance.systems.iter().take(128) {
            Text::new(name.chars().take(160).collect::<String>()).show(ui);
        }
        if self.appliance.systems.len() > 128 {
            caption(ui, "Showing the first 128 systems. Use the CLI to list all systems.");
        }
        ui.add_space(16.);
        let single_disk = self.appliance.systems.len() == 1 && self.appliance.disks == 1;
        if PERSISTENT_HOST && single_disk {
            self.show_form(ui, library, idle);
        } else if !PERSISTENT_HOST {
            caption(ui, "You can inspect this appliance here. Disk import is currently available on Linux x86-64.");
        } else {
            caption(ui, "Import currently requires one virtual machine and one raw disk.");
        }
        ui.add_space(8.);
        !self.importing() && action(ui, "Close preview", "x_circle", Variant::SECONDARY)
    }

    fn show_form(&mut self, ui: &mut Ui, library: &Path, idle: bool) {
        section(ui, "Import a copy");
        caption(
            ui,
            "Only an uncompressed raw disk is supported. Standard VirtualBox exports use VMDK and cannot be imported yet.",
        );
        caption(
            ui,
            "Import copies the disk and creates a powered-off machine. Network devices and appliance settings are not applied.",
        );
        TextField::new("Machine name", Bind::bound(&mut self.form.name)).placeholder("Machine name").show(ui);
        ui.horizontal_wrapped(|ui| {
            Text::new("Architecture").show(ui);
            for architecture in [Architecture::X86, Architecture::X86_64] {
                if Button::new(architecture.label())
                    .selected(self.form.architecture == Some(architecture))
                    .show(ui)
                    .clicked()
                {
                    self.form.architecture = Some(architecture);
                    if architecture == Architecture::X86 && self.form.firmware == Some(Firmware::Uefi) {
                        self.form.firmware = None;
                    }
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            Text::new("Firmware").show(ui);
            for firmware in [Firmware::Bios, Firmware::Uefi] {
                if Button::new(firmware.label())
                    .selected(self.form.firmware == Some(firmware))
                    .enabled(firmware != Firmware::Uefi || self.form.architecture != Some(Architecture::X86))
                    .show(ui)
                    .clicked()
                {
                    self.form.firmware = Some(firmware);
                }
            }
        });
        Checkbox::new(Bind::bound(&mut self.form.trusted)).label("I trust this appliance’s source").show(ui);
        if !idle {
            caption(ui, "End or detach the running session before importing.");
        }
        if !self.error.is_empty() {
            Text::new(self.error.clone()).show(ui);
        }
        let request = self.form.request(idle);
        if Button::new("Import appliance")
            .icon(IconId::new("drive"))
            .enabled(request.is_some())
            .variant(Variant::PRIMARY)
            .show(ui)
            .clicked()
            && let Some(request) = request
        {
            self.start(library, request, ui.ctx().clone());
        }
    }

    fn start(&mut self, library: &Path, request: ImportRequest, ctx: Context) {
        let (tx, rx) = mpsc::channel();
        let path = self.path.clone();
        let library = library.to_owned();
        self.result = Some(rx);
        self.error.clear();
        std::thread::spawn(move || {
            let result = Manager::open(Some(library)).map_err(|error| error.to_string()).and_then(|mut manager| {
                manager.import_appliance(&path, Some(request.name), request.architecture, request.firmware)
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
}

impl Desktop {
    pub(super) fn poll_appliance_import(&mut self, ctx: &Context) {
        let Some(preview) = self.preview.as_mut() else { return };
        let Some(result) = &preview.result else { return };
        if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.message = "Wait for the appliance copy to finish before closing.".into();
        }
        let outcome = match result.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The appliance import worker stopped unexpectedly.".into()),
            Ok(outcome) => outcome,
        };
        preview.result = None;
        match outcome {
            Ok(id) => match self.manager.reload() {
                Ok(()) => {
                    self.select(Some(id));
                    self.message = "Appliance imported. Review its settings before starting.".into();
                }
                Err(error) => {
                    preview.error = format!("The disk copy was imported. Reload the library to see it: {error}")
                }
            },
            Err(error) => preview.error = error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_a_trusted_source_and_explicit_compatible_boot_settings() {
        let mut form = ImportForm { name: "  Imported Lab  ".into(), ..Default::default() };
        assert!(form.request(true).is_none());
        form.trusted = true;
        form.architecture = Some(Architecture::X86);
        form.firmware = Some(Firmware::Uefi);
        assert!(form.request(true).is_none());
        form.firmware = Some(Firmware::Bios);
        assert!(form.request(false).is_none());
        let request = form.request(true).unwrap();
        assert_eq!(request.name, "Imported Lab");
        assert_eq!(request.architecture, Architecture::X86);
        assert_eq!(request.firmware, Firmware::Bios);
        form.trusted = false;
        assert!(form.request(true).is_none());
    }
}
