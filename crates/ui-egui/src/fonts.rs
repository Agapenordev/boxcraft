//! Desktop UI font stack: optional build-time `craft-fonts` faces plus native on-demand system
//! font fallback so CJK and other non-Latin scripts in machine names, paths and UI text draw
//! instead of missing-glyph boxes.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
use std::sync::OnceLock;

#[cfg(not(target_arch = "wasm32"))]
use craft_ui::fonts::SystemCandidates;
use craft_ui::fonts::{EmbeddedFace, I18nScripts, UiFonts};
use egui::Context;

/// The optional `craft-fonts` faces embedded at build time (`CRAFT_FONTS_DIR`); empty when unset.
pub(crate) static CRAFT_FONTS: &[EmbeddedFace] = include!(concat!(env!("OUT_DIR"), "/craft_fonts.rs"));

/// Best-effort OS locale tag for choosing regional Han forms (`zh-CN`, `zh-TW`, `ja`, `ko`).
#[cfg(not(target_arch = "wasm32"))]
fn os_locale() -> Option<String> {
    static LOCALE: OnceLock<Option<String>> = OnceLock::new();
    LOCALE
        .get_or_init(|| {
            #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
            if let Ok(value) = std::env::var("LANGUAGE")
                && let Some(tag) = value.split(':').map(str::trim).find(|tag| !tag.is_empty())
            {
                return Some(tag.to_owned());
            }
            for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
                if let Ok(value) = std::env::var(key) {
                    let trimmed = value.trim();
                    if !trimmed.is_empty() && !matches!(trimmed, "C" | "POSIX") {
                        return Some(trimmed.to_owned());
                    }
                }
            }
            let tag = craft_i18n::Region::system().time;
            (!tag.trim().is_empty()).then_some(tag)
        })
        .clone()
}

#[cfg(target_arch = "wasm32")]
fn os_locale() -> Option<String> {
    None
}

/// Builds the UI font configuration with embedded `faces` and optional `locale` hint.
pub(crate) fn ui_fonts_with(faces: &[EmbeddedFace], locale: Option<&str>) -> UiFonts<'static> {
    let mut fonts = UiFonts::new(&I18nScripts).craft_faces(faces).ui_language("en");
    if let Some(locale) = locale {
        fonts = fonts.os_locale(locale);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        fonts = fonts.on_demand(Arc::new(SystemCandidates));
    }
    fonts
}

/// Installs BoxCraft's UI font stack on `ctx`, replacing the shell's bare default stack so both
/// embedded `craft-fonts` faces and native on-demand system font fallback are active.
pub(crate) fn install(ctx: &Context) {
    let locale = os_locale();
    let _ = ui_fonts_with(CRAFT_FONTS, locale.as_deref()).install(ctx);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use craft_ui::contract::Show as _;
    use craft_ui::display::Text;
    use craft_ui::fonts::{FontCandidates, MAX_SCRIPT_READS, SystemCandidates};

    fn installed_cjk_available() -> bool {
        let candidates = SystemCandidates;
        if candidates.pending() {
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            candidates.wake_when_ready(craft_host::Wake::new(move || {
                let _ = send.try_send(());
            }));
            receive.recv_timeout(std::time::Duration::from_secs(30)).expect("native CJK font discovery must finish");
        }
        candidates
            .files("Hani", Some(craft_i18n::Han::Simplified))
            .into_iter()
            .filter_map(|path| {
                let size = std::fs::metadata(&path).ok()?.len();
                (size <= 128 * 1024 * 1024).then(|| std::fs::read(path).ok()).flatten()
            })
            .take(MAX_SCRIPT_READS)
            .any(|bytes| candidates.covers(&bytes, '中').is_some() && candidates.covers(&bytes, '文').is_some())
    }

    #[test]
    fn desktop_font_stack_renders_cjk_via_embedded_or_system_fallback() {
        let has_embedded_cjk = CRAFT_FONTS
            .iter()
            .any(|face| face.scripts.iter().any(|s| matches!(*s, "Hans" | "Hant" | "Jpan" | "Kore" | "Hani")));
        let has_system_cjk = installed_cjk_available();
        assert!(
            has_embedded_cjk || has_system_cjk || std::env::var_os("BOXCRAFT_REQUIRE_CJK_TEST_FONT").is_none(),
            "an embedded or installed CJK font is required for this native smoke test"
        );

        let ctx = Context::default();
        let _ = ui_fonts_with(CRAFT_FONTS, Some("zh-CN")).install(&ctx);
        for _ in 0..10 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let _ = Text::new("BoxCraft · 中文测试").show(ui);
            });
            output.textures_delta.clear();
        }
        let family = egui::FontId::proportional(14.0);
        assert!(ctx.fonts_mut(|fonts| fonts.has_glyph(&family, 'B')));
        if has_embedded_cjk || has_system_cjk {
            assert!(ctx.fonts_mut(|fonts| fonts.has_glyph(&family, '中')));
            assert!(ctx.fonts_mut(|fonts| fonts.has_glyph(&family, '文')));
        }
    }

    #[test]
    fn embedded_craft_fonts_render_non_latin_without_system_candidates() {
        use craft_ui::fonts::NoCandidates;
        if CRAFT_FONTS.is_empty() {
            return;
        }
        assert!(
            !CRAFT_FONTS.iter().any(|face| face.is_cjk() && face.role != Some("ui")),
            "Embed::for_ui must never embed un-subsetted CJK document faces"
        );
        let ctx = Context::default();
        let _ = UiFonts::new(&I18nScripts)
            .craft_faces(CRAFT_FONTS)
            .ui_language("en")
            .os_locale("zh-CN")
            .on_demand(Arc::new(NoCandidates))
            .install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = Text::new("B ع ש ก अ ა").show(ui);
        });
        output.textures_delta.clear();
        let family = egui::FontId::proportional(14.0);
        assert!(ctx.fonts_mut(|fonts| fonts.has_glyph(&family, 'B')));
        for (script, ch) in [("Arab", 'ع'), ("Hebr", 'ש'), ("Thai", 'ก'), ("Deva", 'अ'), ("Geor", 'ა')] {
            if CRAFT_FONTS.iter().any(|face| face.scripts.contains(&script)) {
                assert!(
                    ctx.fonts_mut(|fonts| fonts.has_glyph(&family, ch)),
                    "embedded craft-fonts should cover {script} glyph '{ch}'"
                );
            }
        }
    }
}
