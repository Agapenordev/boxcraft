//! Network and hashing work happens outside the frame loop.
use super::*;
use boxcraft_engine::catalog::{self, IMAGES};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
};

#[derive(Default)]
pub(super) struct Catalog {
    query: String,
    all: bool,
    job: Option<Job>,
    error: String,
}

struct Job {
    name: &'static str,
    progress: Arc<Mutex<(&'static str, u64, u64)>>,
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<PathBuf, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) enum Event {
    Close,
    Use(PathBuf),
}

impl Catalog {
    pub(super) fn show(&mut self, ui: &mut Ui, dir: PathBuf) -> Option<Event> {
        heading(ui, "Download an operating system");
        caption(ui, "Choose an installer. BoxCraft checks its SHA-256 before suggesting a configuration.");
        ui.add_space(12.);
        if let Some(job) = &self.job {
            let (phase, n, total) = *job.progress.lock().unwrap();
            Text::new(job.name).role(TypeRole::Title).show(ui);
            caption(
                ui,
                &format!(
                    "{phase}   ·   {:.0} / {:.0} MiB   ·   {:.1}%",
                    n as f64 / 1048576.,
                    total as f64 / 1048576.,
                    n as f64 * 100. / total as f64
                ),
            );
            if action(ui, "Cancel download", "x_circle", Variant::SECONDARY) {
                job.cancel.store(true, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(150));
            match job.result.try_recv() {
                Ok(Ok(path)) => {
                    self.job = None;
                    return Some(Event::Use(path));
                }
                Ok(Err(e)) => self.error = e,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => self.error = "Download worker stopped".into(),
            }
            self.job = None;
        }
        if ui
            .horizontal(|ui| {
                if action(ui, "Back", "arrow_left_fixed", Variant::GHOST) {
                    self.error.clear();
                    return true;
                }
                if Button::new(if self.all { "All architectures" } else { "For this computer" })
                    .variant(Variant::SECONDARY)
                    .show(ui)
                    .clicked()
                {
                    self.all = !self.all;
                }
                ui.allocate_ui(egui::vec2(ui.available_width(), 32.), |ui| {
                    TextField::search("Find an OS", Bind::bound(&mut self.query))
                        .placeholder("Search images")
                        .sizing(Sizing::Fill)
                        .show(ui);
                });
                false
            })
            .inner
        {
            return Some(Event::Close);
        }
        if !self.error.is_empty() {
            Text::new(self.error.clone()).show(ui);
        }
        let mut found = false;
        let query = self.query.to_lowercase();
        for image in IMAGES {
            let native = image.arch == boxcraft_engine::Architecture::Native.resolved()
                || (image.arch == boxcraft_engine::Architecture::X86
                    && cfg!(all(target_arch = "x86_64", any(target_os = "linux", target_os = "windows"))));
            if (!native && !self.all) || !image.name.to_lowercase().contains(&query) {
                continue;
            }
            found = true;
            ui.separator();
            let cached = dir.join(image.filename).is_file();
            let clicked = ui
                .horizontal(|ui| {
                    Icon::new(IconId::new("drive").into()).show(ui);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 142.).max(125.));
                        Text::new(image.name).role(TypeRole::Title).show(ui);
                        let domain = image.url.split('/').nth(2).unwrap_or_default();
                        caption(
                            ui,
                            &format!(
                                "{}   ·   {:.0} MiB   ·   {domain}",
                                image.arch.label(),
                                image.download_size as f64 / 1048576.
                            ),
                        );
                    });
                    action(
                        ui,
                        if cached { "Verify" } else { "Download" },
                        if cached { "check" } else { "arrow_line_down" },
                        Variant::SECONDARY,
                    )
                })
                .inner;
            if clicked {
                self.error.clear();
                let cancel = Arc::new(AtomicBool::new(false));
                let progress = Arc::new(Mutex::new(("Connecting", 0, image.download_size)));
                let (tx, result) = mpsc::channel();
                self.job = Some(Job { name: image.name, progress: progress.clone(), cancel: cancel.clone(), result });
                let destination = dir.clone();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let result = catalog::download(image.id, &destination, &mut |phase, done, total| {
                        *progress.lock().unwrap() = (phase, done, total);
                        !cancel.load(Ordering::Relaxed)
                    })
                    .map_err(|e| e.to_string());
                    let _ = tx.send(result);
                    ctx.request_repaint();
                });
                ui.ctx().request_repaint();
                break;
            }
        }
        for &(name, reason, url) in catalog::VENDOR_INSTALLERS {
            if !name.to_lowercase().contains(&query) {
                continue;
            }
            found = true;
            ui.separator();
            ui.horizontal(|ui| {
                Icon::new(IconId::new("drive").into()).show(ui);
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 142.).max(125.));
                    Text::new(name).role(TypeRole::Title).show(ui);
                    caption(ui, reason);
                });
                if Button::new("Open vendor site").variant(Variant::SECONDARY).show(ui).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            });
        }
        if !found {
            caption(ui, "No matching images. Change the search or show all architectures.")
        }
        ui.separator();
        caption(ui, &format!("Storage   ·   {}", dir.display()));
        None
    }
}
