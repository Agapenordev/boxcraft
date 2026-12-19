use super::*;
use crate::viewer::{self, Choice, View};
use boxcraft_engine::{Control, Frame, LiveSession, Notice};
use egui::{Color32, Event as Input, Key, TextureHandle, TextureOptions, ViewportCommand};
use std::collections::BTreeSet;
use std::time::Instant;

pub(super) struct Running {
    pub id: MachineId,
    pub name: String,
    pub session: LiveSession,
    pub visible: bool,
    pub texture: Option<TextureHandle>,
    frame: Option<Frame>,
    status: &'static str,
    pressed: BTreeSet<u32>,
    pointer: (u16, u16, u8),
    captured: bool,
    menu_open: bool,
    fullscreen: bool,
    started: Instant,
    confirm: Option<Control>,
    closing: bool,
    pub stopping: Option<Instant>,
    exit_after_stop: bool,
    info: String,
}

impl Running {
    pub fn new(id: MachineId, name: String, session: LiveSession) -> Self {
        let visible = session.console().is_some();
        Self {
            id,
            name,
            session,
            visible,
            texture: None,
            frame: None,
            status: if visible { "Starting" } else { "External console" },
            pressed: BTreeSet::new(),
            pointer: (0, 0, 0),
            captured: false,
            menu_open: false,
            fullscreen: false,
            started: Instant::now(),
            confirm: None,
            closing: false,
            stopping: None,
            exit_after_stop: false,
            info: String::new(),
        }
    }
    pub fn status(&self) -> &'static str {
        self.status
    }
    fn send(&mut self, action: Control) {
        self.dispatch(action);
    }
    fn dispatch(&mut self, action: Control) -> bool {
        let Some(console) = self.session.console() else { return false };
        if let Err(e) = console.send(action) {
            self.info = e;
            return false;
        }
        true
    }
    fn release(&mut self) {
        self.captured = false;
        for key in self.pressed.clone() {
            self.key(key, false);
        }
        if self.pointer.2 != 0 && self.dispatch(Control::Pointer(self.pointer.0, self.pointer.1, 0)) {
            self.pointer.2 = 0;
        }
    }
    fn toggle_fullscreen(&mut self, ctx: &Context) {
        self.release();
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
    }
    fn hide(&mut self, ctx: &Context) {
        self.release();
        if self.fullscreen {
            self.toggle_fullscreen(ctx);
        }
        self.visible = false;
    }
    pub fn update(&mut self, ctx: &Context) {
        let Some(console) = self.session.console() else { return };
        while let Some(event) = console.next_event() {
            match event {
                Notice::Running => {
                    self.status = "Running";
                    self.info.clear();
                }
                Notice::Paused => {
                    self.status = "Paused";
                    self.info.clear();
                }
                Notice::Message(m) | Notice::Error(m) => self.info = m,
            }
        }
        if let Some(frame) = console.frame() {
            let image = egui::ColorImage::from_rgba_premultiplied([frame.width, frame.height], &frame.pixels);
            if let Some(handle) = &mut self.texture {
                handle.set(image, TextureOptions::LINEAR)
            } else {
                self.texture = Some(ctx.load_texture("guest", image, TextureOptions::LINEAR));
            }
            self.frame = Some(frame);
        }
        if let Some(started) = self.stopping
            && started.elapsed() > Duration::from_secs(2)
        {
            let _ = self.session.force_stop();
        }
        if !self.exit_after_stop && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.visible = true;
            self.closing = true;
            self.confirm = None;
            self.release();
        }
        // If the bounded queue fills, retry releases before processing fresh input.
        if (!self.captured && (!self.pressed.is_empty() || self.pointer.2 != 0))
            || (self.captured
                && (self.status != "Running" || ctx.input(|i| !i.focused || i.modifiers.ctrl && i.modifiers.alt)))
        {
            self.release();
        }
    }

    pub fn finished(&mut self, ctx: &Context) {
        if self.exit_after_stop {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
    }
    fn snapshot(&mut self, dir: PathBuf) {
        let Some(frame) = self.frame.as_ref() else { return };
        let result = (|| -> Result<PathBuf, Box<dyn std::error::Error>> {
            std::fs::create_dir_all(&dir)?;
            let dest = dir.join(format!("BoxCraft-{}.png", MachineId::new_v4()));
            let file = std::fs::File::create_new(&dest)?;
            craft_png::write_8bit(
                file,
                frame.width as u32,
                frame.height as u32,
                craft_png::Layout::Rgba,
                &frame.pixels,
            )?;
            Ok(dest)
        })();
        self.info = match result {
            Ok(path) => format!("Saved {}", path.display()),
            Err(e) => e.to_string(),
        };
    }
    fn menu_choice(&mut self, choice: Choice, view: &mut View) {
        match choice {
            Choice::Fit => view.set_size(false),
            Choice::Actual | Choice::Center => view.set_size(true),
            Choice::Eject => self.send(Control::Eject),
            Choice::Network(on) => self.send(Control::Link(on)),
            Choice::Keys(keys) if self.pressed.is_empty() => {
                for (sym, down) in viewer::sequence(keys) {
                    if !self.key(sym, down) {
                        self.release();
                        break;
                    }
                }
            }
            Choice::Keys(_) => {}
        }
    }
    pub fn show(&mut self, ui: &mut Ui, dir: PathBuf, view: &mut View) {
        let paused = self.status == "Paused";
        let ready = self.status == "Running";
        let persistent = self.session.persistent();
        let mode = if self.session.installing() {
            "Guided install"
        } else if persistent {
            "Virtual disk"
        } else {
            "Live ISO"
        };
        let elapsed = self.started.elapsed().as_secs();
        let mut block_input = self.menu_open;
        if !self.captured && !self.menu_open && ui.input(|i| i.key_pressed(Key::F11)) {
            self.toggle_fullscreen(ui.ctx());
        }
        Panel::top("session_header").resizable(false).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if action(ui, "Manager", "arrow_left_fixed", Variant::GHOST) && !self.closing {
                        self.confirm = None;
                        self.hide(ui.ctx());
                    }
                    ui.separator();
                    Icon::new(IconId::new("monitor").into()).show(ui);
                    Text::new(self.name.clone()).role(TypeRole::Heading).show(ui);
                    Badge::new(self.status).show(ui);
                    caption(ui, &format!("{:02}:{:02}:{:02}", elapsed / 3600, (elapsed / 60) % 60, elapsed % 60));
                    ui.separator();
                    let (open, choice) = view.menus(
                        ui,
                        viewer::Options {
                            active: ready && self.confirm.is_none() && !self.closing,
                            captured: self.captured,
                            optical: self.session.can_eject(),
                            network: self.session.has_network(),
                        },
                    );
                    self.menu_open = open;
                    block_input |= open || choice.is_some();
                    if block_input {
                        self.release();
                    }
                    if let Some(choice) = choice {
                        self.menu_choice(choice, view);
                    }
                });
                ui.add_space(5.);
                if self.closing || self.confirm.is_some() {
                    let reset = self.confirm == Some(Control::Reset);
                    let label = if self.closing && persistent {
                        "Close BoxCraft? Cutting power can damage the guest disk."
                    } else if self.closing {
                        "Close BoxCraft and power off this guest? All live changes will be lost."
                    } else if reset {
                        "Reset the guest now? Unsaved work will be lost."
                    } else if persistent {
                        "Cut power? Unsaved work will be lost and the guest disk may be damaged."
                    } else {
                        "Cut power to this guest? All live changes will be lost."
                    };
                    ui.horizontal_wrapped(|ui| {
                        Icon::new(IconId::new("warning").into()).show(ui);
                        Text::new(label).show(ui);
                        if self.closing && persistent && action(ui, "Keep running", "play", Variant::PRIMARY) {
                            self.closing = false;
                            self.exit_after_stop = true;
                            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                        }
                        if action(ui, "Cancel", "x_circle", Variant::SECONDARY) {
                            self.closing = false;
                            self.confirm = None;
                        }
                        if action(ui, if reset { "Reset now" } else { "Power off now" }, "square", Variant::DANGER) {
                            if reset {
                                self.send(Control::Reset)
                            } else {
                                self.exit_after_stop = self.closing;
                                self.stopping = Some(Instant::now());
                                self.status = "Powering off";
                                self.send(Control::PowerOff);
                            }
                            self.closing = false;
                            self.confirm = None;
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if control(
                            ui,
                            if paused { "Resume" } else { "Pause" },
                            if paused { "play" } else { "pause" },
                            ready || paused,
                        ) {
                            self.release();
                            self.send(if paused { Control::Resume } else { Control::Pause });
                        }
                        if control(ui, "Ctrl+Alt+Del", "keyboard", ready) {
                            self.release();
                            self.send(Control::CtrlAltDel);
                        }
                        if control(ui, "Screenshot", "camera", self.frame.is_some()) {
                            self.release();
                            self.snapshot(dir);
                        }
                        if control(ui, if self.fullscreen { "Window" } else { "Full screen" }, "monitor", true) {
                            self.toggle_fullscreen(ui.ctx());
                        }
                        ui.separator();
                        if control(ui, "Shut down", "circle", ready) {
                            self.release();
                            self.send(Control::Shutdown);
                            self.info = "Shutdown requested. Guest support is required.".into();
                        }
                        if control(ui, "Reset", "refresh", ready) {
                            self.release();
                            self.confirm = Some(Control::Reset);
                        }
                        if action(ui, "Power off", "square", Variant::SECONDARY) {
                            self.release();
                            self.confirm = Some(Control::PowerOff);
                        }
                    });
                }
            });
        });
        Panel::bottom("capture").resizable(false).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    Icon::new(IconId::new("keyboard").into()).show(ui);
                    Text::new(if paused {
                        "Input paused  ·  Resume to interact"
                    } else if self.captured {
                        "Guest has input  ·  Ctrl+Alt to release"
                    } else if view.actual() {
                        "Click to enter   ·   Middle-drag to pan"
                    } else {
                        "Click the display to send input"
                    })
                    .show(ui);
                    if let Some(frame) = self.frame.as_ref() {
                        ui.separator();
                        caption(
                            ui,
                            &format!(
                                "{} × {}    ·    {}    ·    KVM    ·    {mode}    ·    {}    ·    {}",
                                frame.width,
                                frame.height,
                                if view.actual() { "Actual size" } else { "Fit" },
                                if self.session.has_network() { "NAT" } else { "Offline" },
                                if self.captured {
                                    "US keyboard"
                                } else if self.fullscreen {
                                    "F11 exit full screen"
                                } else {
                                    "F11 full screen"
                                }
                            ),
                        );
                    }
                });
                if !self.info.is_empty() {
                    caption(ui, &self.info);
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| {
            let Some(texture) = &self.texture else {
                ui.centered_and_justified(|ui| {
                    Text::new("Connecting to the display…").show(ui);
                });
                return;
            };
            let area = ui.available_rect_before_wrap();
            let size = texture.size_vec2();
            let available = !block_input && self.confirm.is_none() && !self.closing;
            let pan = view.pan_delta(ui, !self.captured && available && ui.rect_contains_pointer(area));
            let rect = view.rect(area, size, ui.ctx().pixels_per_point(), pan.unwrap_or_default());
            ui.painter().with_clip_rect(area).image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
            if paused {
                ui.painter().rect_filled(rect.intersect(area), 0., Color32::from_black_alpha(125));
                ui.add_space((area.height() * 0.5 - 17.).max(0.));
                if self.confirm.is_none() && !self.closing {
                    ui.vertical_centered(|ui| {
                        if action(ui, "Resume guest", "play", Variant::PRIMARY) {
                            self.send(Control::Resume);
                        }
                    });
                }
            } else if ready && available && pan.is_none() {
                self.input(ui, area, rect, size);
            }
        });
    }
    fn input(&mut self, ui: &mut Ui, area: egui::Rect, rect: egui::Rect, size: egui::Vec2) {
        let visible = rect.intersect(area);
        let (position, down, mods) = ui.input(|i| (i.pointer.hover_pos(), i.pointer.any_pressed(), i.modifiers));
        if down {
            if position.is_some_and(|p| visible.contains(p)) {
                self.captured = true;
            } else {
                self.release();
                return;
            }
        }
        if !self.captured {
            return;
        }
        if mods.ctrl && mods.alt {
            self.release();
            return;
        }
        for (sym, on) in [(0xffe1, mods.shift), (0xffe3, mods.ctrl), (0xffe9, mods.alt), (0xffeb, mods.mac_cmd)] {
            if self.pressed.contains(&sym) != on {
                self.key(sym, on);
            }
        }
        let events = ui.input(|i| i.events.clone());
        for event in events {
            match event {
                Input::Key { key, physical_key, pressed, repeat: false, .. } => {
                    if let Some(sym) = keysym(physical_key.unwrap_or(key)) {
                        self.key(sym, pressed);
                    }
                }
                Input::PointerMoved(p) => self.point(visible.clamp(p), rect, size, self.pointer.2),
                Input::PointerButton { pos, button, pressed, .. } => {
                    let mask = match button {
                        egui::PointerButton::Primary => 1,
                        egui::PointerButton::Middle => 2,
                        egui::PointerButton::Secondary => 4,
                        _ => 0,
                    };
                    let buttons = if pressed { self.pointer.2 | mask } else { self.pointer.2 & !mask };
                    self.point(visible.clamp(pos), rect, size, buttons);
                }
                Input::MouseWheel { delta, .. } if delta.y != 0. => {
                    let (x, y, b) = self.pointer;
                    self.send(Control::Pointer(x, y, b | if delta.y > 0. { 8 } else { 16 }));
                    self.send(Control::Pointer(x, y, b));
                }
                _ => {}
            }
        }
    }
    fn key(&mut self, sym: u32, down: bool) -> bool {
        if self.pressed.contains(&sym) == down {
            return true;
        }
        if !self.dispatch(Control::Key(sym, down)) {
            return false;
        }
        if down {
            self.pressed.insert(sym);
        } else {
            self.pressed.remove(&sym);
        }
        true
    }
    fn point(&mut self, p: egui::Pos2, rect: egui::Rect, size: egui::Vec2, buttons: u8) {
        let (x, y) = guest_position(p, rect, size);
        if self.dispatch(Control::Pointer(x, y, buttons)) {
            self.pointer = (x, y, buttons);
        }
    }
}
// Use the image rectangle, excluding letterboxing. Clamp drags that end outside the guest.
fn guest_position(p: egui::Pos2, rect: egui::Rect, size: egui::Vec2) -> (u16, u16) {
    let relative = (p - rect.min) / rect.size() * size;
    (relative.x.clamp(0., size.x - 1.) as u16, relative.y.clamp(0., size.y - 1.) as u16)
}

#[test]
fn scaled_pointer_matches_visible_guest() {
    let rect = egui::Rect::from_min_size(egui::pos2(44., 89.), egui::vec2(912., 570.));
    let size = egui::vec2(1280., 800.);
    assert_eq!(guest_position(rect.min, rect, size), (0, 0));
    assert_eq!(guest_position(rect.center(), rect, size), (640, 400));
    assert_eq!(guest_position(rect.max, rect, size), (1279, 799));
    assert_eq!(guest_position(egui::pos2(13., 690.), rect, size), (0, 799));
}

#[test]
fn actual_pixels_translate_from_the_panned_viewport() {
    let area = egui::Rect::from_min_size(egui::pos2(0., 80.), egui::vec2(640., 320.));
    let size = egui::vec2(1920., 1080.);
    let mut view = View::default();
    view.set_size(true);
    let rect = view.rect(area, size, 2., egui::vec2(-40., 20.));
    assert_eq!(guest_position(area.center(), rect, size), (1040, 500));
    assert_eq!(guest_position(area.min, rect, size), (400, 180));
}

fn control(ui: &mut Ui, name: &'static str, icon: &'static str, enabled: bool) -> bool {
    Button::new(name).icon(IconId::new(icon)).variant(Variant::GHOST).enabled(enabled).show(ui).clicked()
}

fn keysym(key: Key) -> Option<u32> {
    use Key::*;
    Some(match key {
        Escape => 0xff1b,
        Backspace => 0xff08,
        Tab => 0xff09,
        Enter | NumpadEnter => 0xff0d,
        Space => 32,
        Home => 0xff50,
        ArrowLeft => 0xff51,
        ArrowUp => 0xff52,
        ArrowRight => 0xff53,
        ArrowDown => 0xff54,
        PageUp => 0xff55,
        PageDown => 0xff56,
        End => 0xff57,
        Insert => 0xff63,
        Delete => 0xffff,
        Minus => 45,
        Equals => 61,
        OpenBracket => 91,
        CloseBracket => 93,
        Backslash => 92,
        Semicolon => 59,
        Quote => 39,
        Backtick => 96,
        Comma => 44,
        Period => 46,
        Slash => 47,
        _ => {
            let name = key.name();
            if let Some(n) = name.strip_prefix('F').and_then(|s| s.parse::<u32>().ok()) {
                return Some(0xffbd + n);
            }
            if name.len() != 1 {
                return None;
            }
            name.as_bytes()[0].to_ascii_lowercase() as u32
        }
    })
}

#[test]
fn boot_keys() {
    assert_eq!(keysym(Key::F12), Some(0xffc9));
    assert_eq!(keysym(Key::A), Some(97));
    assert_eq!(keysym(Key::Enter), Some(0xff0d));
}
