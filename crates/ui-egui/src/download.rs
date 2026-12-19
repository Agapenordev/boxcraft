//! Network and hashing work happens outside the frame loop.
use super::*;
use boxcraft_engine::catalog::{self, IMAGES};
use boxcraft_engine::osinfo::{self, Reference};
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
    osinfo: Vec<Reference>,
    osinfo_job: Option<Receiver<Result<Vec<Reference>, String>>>,
    osinfo_status: String,
    osinfo_page: usize,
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
    BrowseOsinfo,
}

impl Catalog {
    pub(super) fn browse_osinfo(&mut self, path: PathBuf, ctx: Context) {
        let (tx, rx) = mpsc::channel();
        self.osinfo_job = Some(rx);
        self.osinfo.clear();
        self.osinfo_page = 0;
        self.osinfo_status = "Reading local metadata…".into();
        std::thread::spawn(move || {
            let _ = tx.send(osinfo::browse(&path));
            ctx.request_repaint();
        });
    }

    fn available(&self, arch: boxcraft_engine::Architecture) -> bool {
        self.all
            || arch == boxcraft_engine::Architecture::Native.resolved()
            || (arch == boxcraft_engine::Architecture::X86
                && cfg!(all(target_arch = "x86_64", any(target_os = "linux", target_os = "windows"))))
    }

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
        if let Some(job) = &self.osinfo_job {
            match job.try_recv() {
                Ok(Ok(rows)) => {
                    self.osinfo_status = format!("{} HTTPS references read from local metadata.", rows.len());
                    self.osinfo = rows;
                    self.osinfo_job = None;
                }
                Ok(Err(e)) => {
                    self.osinfo_status = e;
                    self.osinfo_job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.osinfo_status = "Catalog reader stopped.".into();
                    self.osinfo_job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.osinfo_job.is_none()
            && Button::new("Browse local osinfo catalog").variant(Variant::SECONDARY).show(ui).clicked()
        {
            return Some(Event::BrowseOsinfo);
        }
        if Button::new("Get osinfo-db from its project").variant(Variant::GHOST).show(ui).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab("https://libosinfo.org/download/"));
        }
        if !self.osinfo_status.is_empty() {
            caption(ui, &self.osinfo_status);
        }
        let mut found = false;
        let query = self.query.to_lowercase();
        for image in IMAGES {
            if !self.available(image.arch) || !image.name.to_lowercase().contains(&query) {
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
        if !self.osinfo.is_empty() {
            const PAGE: usize = 40;
            let matching: Vec<_> = self
                .osinfo
                .iter()
                .filter(|entry| self.available(entry.arch) && entry.name.to_lowercase().contains(&query))
                .collect();
            found |= !matching.is_empty();
            let pages = matching.len().div_ceil(PAGE);
            self.osinfo_page = self.osinfo_page.min(pages.saturating_sub(1));
            ui.separator();
            heading(ui, "Unverified links from local osinfo-db");
            caption(
                ui,
                "Verify media with its publisher before using Choose ISO. A link may be stale, unsupported, or point to an older build.",
            );
            if pages > 1 {
                ui.horizontal(|ui| {
                    if Button::new("Previous page").enabled(self.osinfo_page > 0).show(ui).clicked() {
                        self.osinfo_page -= 1;
                    }
                    caption(ui, &format!("Page {} of {pages}", self.osinfo_page + 1));
                    if Button::new("Next page").enabled(self.osinfo_page + 1 < pages).show(ui).clicked() {
                        self.osinfo_page += 1;
                    }
                });
            }
            for entry in matching.into_iter().skip(self.osinfo_page * PAGE).take(PAGE) {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 142.).max(125.));
                        Text::new(entry.name.clone()).role(TypeRole::Title).show(ui);
                        let domain = entry.url.split('/').nth(2).unwrap_or_default();
                        caption(ui, &format!("{}   ·   {domain}", entry.arch.label()));
                    });
                    if Button::new("Open external link").variant(Variant::SECONDARY).show(ui).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&entry.url));
                    }
                });
            }
        }
        if !found {
            caption(ui, "No matching images. Change the search or show all architectures.")
        }
        ui.separator();
        caption(ui, &format!("Storage   ·   {}", dir.display()));
        None
    }
}
