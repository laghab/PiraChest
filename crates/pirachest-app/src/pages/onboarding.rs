//! Exact 5-step first-run OnboardingWizard ported from upstream `src/gui/stuff/onboarding.py`:
//!   1. Language (`en`, `ar`, `es`, `ru`, `de`) with live greeting & live retranslation
//!   2. Theme (Dark / Light + all 20 built-in presets with live swatch preview)
//!   3. Choose Your Features (all 8 upstream toggles)
//!   4. Where should downloads go? (folder picker, writable check, free space, subfolders preview)
//!   5. A few preferences (startup, tray, notify, external client, SFX & Ambiance volume sliders)

use crate::style;
use crate::{t, App};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Ui};
use pirachest_core::config::{free_space_bytes, Paths, DOWNLOAD_DIR_SUBFOLDERS};
use pirachest_core::settings::Settings;
use pirachest_core::theme::{self, ResolvedTheme, ThemePreset};
use pirachest_core::util::format_size;

pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("ar", "العربية"),
    ("es", "Español"),
    ("ru", "Русский"),
    ("de", "Deutsch"),
];

pub const FEATURES: &[(&str, &str, &str)] = &[
    ("minerva_enabled", "nav.minerva", "onboarding.feature_minerva_desc"),
    ("pc_games_enabled", "nav.pc_games", "onboarding.feature_pc_games_desc"),
    ("youtube_enabled", "nav.youtube", "onboarding.feature_youtube_desc"),
    ("tv_enabled", "nav.tv", "onboarding.feature_tv_desc"),
    ("tbhb_enabled", "nav.tbhb", "onboarding.feature_tbhb_desc"),
    ("music_enabled", "nav.music", "onboarding.feature_music_desc"),
    ("books_enabled", "nav.books", "onboarding.feature_books_desc"),
    ("sailseek_enabled", "nav.sailseek", "onboarding.feature_sailseek_desc"),
];

const PAGE_TITLES: &[(&str, &str, &str)] = &[
    ("onboarding.language_title", "onboarding.language_subtitle", "onboarding.language_continue"),
    ("onboarding.theme_title", "onboarding.theme_subtitle", "onboarding.theme_continue"),
    ("onboarding.features_title", "onboarding.features_subtitle", "onboarding.features_continue"),
    ("onboarding.downloads_title", "onboarding.downloads_subtitle", "onboarding.next"),
    ("onboarding.prefs_title", "onboarding.prefs_subtitle", "onboarding.finish"),
];

pub struct OnboardingWizard {
    pub active: bool,
    pub step: usize,
    pub language: String,
    pub theme_choice: String,
    pub features: [bool; 8],
    pub download_root: Option<String>,
    pub download_subfolders: bool,
    pub download_error: Option<String>,
    pub pref_startup: bool,
    pub pref_tray: bool,
    pub pref_notify: bool,
    pub pref_external: bool,
    pub sfx_volume: i64,
    pub ambiance_volume: i64,
}

impl Default for OnboardingWizard {
    fn default() -> Self {
        Self {
            active: false,
            step: 0,
            language: "en".into(),
            theme_choice: "dark".into(),
            features: [false; 8],
            download_root: None,
            download_subfolders: true,
            download_error: None,
            pref_startup: false,
            pref_tray: false,
            pref_notify: true,
            pref_external: false,
            sfx_volume: 25,
            ambiance_volume: 45,
        }
    }
}

impl OnboardingWizard {
    pub fn from_settings(s: &Settings, presets: &[ThemePreset]) -> Self {
        let language = if LANGUAGES.iter().any(|(code, _)| *code == s.language) {
            s.language.clone()
        } else {
            "en".to_string()
        };
        let theme_choice = match s.theme_preset.as_deref() {
            Some(id) if presets.iter().any(|p| p.id == id) => id.to_string(),
            _ => {
                if s.theme_mode.eq_ignore_ascii_case("light") {
                    "light".to_string()
                } else {
                    "dark".to_string()
                }
            }
        };
        Self {
            active: true,
            step: 0,
            language,
            theme_choice,
            features: [
                s.minerva_enabled,
                s.pc_games_enabled,
                s.youtube_enabled,
                s.tv_enabled,
                s.tbhb_enabled,
                s.music_enabled,
                s.books_enabled,
                s.sailseek_enabled,
            ],
            download_root: None,
            download_subfolders: true,
            download_error: None,
            pref_startup: s.launch_at_startup,
            pref_tray: s.close_to_tray,
            pref_notify: s.notify_on_download_complete,
            pref_external: s.external_torrent_client,
            sfx_volume: s.sfx_volume.clamp(0, 100),
            ambiance_volume: s.ambiance_volume.clamp(0, 100),
        }
    }

    pub fn apply_to_settings(&self, s: &mut Settings, paths: &Paths) {
        s.language = self.language.clone();
        s.onboarding_completed = true;
        if self.theme_choice == "dark" {
            s.theme_mode = "Dark".to_string();
            s.theme_preset = None;
        } else if self.theme_choice == "light" {
            s.theme_mode = "Light".to_string();
            s.theme_preset = None;
        } else {
            s.theme_preset = Some(self.theme_choice.clone());
        }

        s.minerva_enabled = self.features[0];
        s.pc_games_enabled = self.features[1];
        s.youtube_enabled = self.features[2];
        s.tv_enabled = self.features[3];
        s.tbhb_enabled = self.features[4];
        s.music_enabled = self.features[5];
        s.books_enabled = self.features[6];
        s.sailseek_enabled = self.features[7];

        let root = self
            .download_root
            .clone()
            .unwrap_or_else(|| s.download_dir.clone());
        if self.download_root.is_some() || !self.download_subfolders {
            let changes = paths.download_dir_changes(&root, self.download_subfolders);
            for (attr, val) in changes {
                s.set_json(&attr, &serde_json::Value::String(val));
            }
        }

        s.launch_at_startup = self.pref_startup;
        s.close_to_tray = self.pref_tray;
        s.notify_on_download_complete = self.pref_notify;
        s.external_torrent_client = self.pref_external;
        s.sfx_volume = self.sfx_volume.clamp(0, 100);
        s.ambiance_volume = self.ambiance_volume.clamp(0, 100);
    }
}

fn check_dir_writable(path: &str) -> Result<(), String> {
    let p = std::path::Path::new(path);
    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    let probe = p.join(".pirachest_write_probe");
    std::fs::write(&probe, b"ok").map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(probe);
    Ok(())
}

impl App {
    pub(crate) fn open_onboarding(&mut self) {
        self.onboarding = OnboardingWizard::from_settings(&self.store.settings, &self.presets);
    }

    pub(crate) fn ui_onboarding_overlay(&mut self, ctx: &egui::Context) {
        if !self.onboarding.active {
            return;
        }
        let step = self.onboarding.step.min(PAGE_TITLES.len() - 1);
        let lang = self.onboarding.language.clone();
        let theme = self.theme.clone();
        let bg = style::fill(&theme, "dialog_bg");
        let page_bg = style::fill(&theme, "page_bg");
        let border = style::over(style::c32(theme.rgba("dialog_border")), bg);
        let text = style::fill(&theme, "primary_text");
        let muted = style::fill(&theme, "muted");
        let accent = style::c32(theme.rgba("accent"));
        let on_accent = style::fill(&theme, "on_accent");
        let card_bg = Color32::from_rgb(
            ((bg.r() as u16 * 9 + text.r() as u16) / 10) as u8,
            ((bg.g() as u16 * 9 + text.g() as u16) / 10) as u8,
            ((bg.b() as u16 * 9 + text.b() as u16) / 10) as u8,
        );

        let screen = ctx.content_rect();
        // Backdrop scrim
        egui::Area::new(egui::Id::unique("pirachest_onboarding_scrim"))
            .fixed_pos(screen.min)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 180),
                );
            });

        let mut finish_now = false;
        let mut live_theme_change = false;
        let mut live_lang_change: Option<String> = None;

        let card_w = (screen.width() - 80.0).clamp(560.0, 820.0);
        let card_h = (screen.height() - 80.0).clamp(440.0, 640.0);

        egui::Area::new(egui::Id::unique("pirachest_onboarding_dialog"))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(18))
                    .inner_margin(Margin::symmetric(28, 22))
                    .show(ui, |ui| {
                        ui.set_width(card_w - 56.0);
                        ui.set_min_height(card_h - 44.0);

                        // Progress bars (5 steps)
                        let (title_key, sub_key, next_key) = PAGE_TITLES[step];
                        ui.horizontal(|ui| {
                            let seg_w = ((card_w - 130.0) / 5.0).max(40.0);
                            for i in 0..5 {
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(seg_w, 4.0), egui::Sense::hover());
                                let fill = if i <= step {
                                    accent
                                } else {
                                    Color32::from_rgba_unmultiplied(text.r(), text.g(), text.b(), 36)
                                };
                                ui.painter().rect_filled(rect, CornerRadius::same(2), fill);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{} / 5", step + 1))
                                        .size(12.0)
                                        .color(muted),
                                );
                            });
                        });
                        ui.add_space(12.0);

                        // Header
                        ui.label(RichText::new(t(&lang, title_key)).size(25.0).strong().color(text));
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new(t(&lang, sub_key)).size(14.0).color(muted)).wrap());
                        ui.add_space(16.0);

                        // Scrollable step body
                        egui::ScrollArea::vertical()
                            .id_salt(("onboarding_step_scroll", step))
                            .max_height(card_h - 210.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| match step {
                                0 => {
                                    // Step 1: Language + Greeting
                                    ui.label(
                                        RichText::new(t(&lang, "onboarding.language_greeting"))
                                            .size(18.0)
                                            .strong()
                                            .color(accent),
                                    );
                                    ui.add_space(12.0);
                                    let col_w = ((ui.available_width() - 12.0) / 2.0).max(160.0);
                                    egui::Grid::new("onb_lang_grid")
                                        .num_columns(2)
                                        .spacing([12.0, 10.0])
                                        .show(ui, |ui| {
                                            for (idx, (code, name)) in LANGUAGES.iter().enumerate() {
                                                let selected = self.onboarding.language == *code;
                                                if choice_card(ui, name, selected, col_w, card_bg, accent, text, border) {
                                                    self.onboarding.language = (*code).to_string();
                                                    live_lang_change = Some((*code).to_string());
                                                }
                                                if idx % 2 == 1 {
                                                    ui.end_row();
                                                }
                                            }
                                        });
                                }
                                1 => {
                                    // Step 2: Theme (Dark / Light + all 20 built-in presets)
                                    let col_w = ((ui.available_width() - 20.0) / 3.0).max(135.0);
                                    let mut opts: Vec<(String, String, [Color32; 3])> = vec![
                                        (
                                            "dark".into(),
                                            "Dark".into(),
                                            [
                                                Color32::from_rgb(20, 20, 24),
                                                Color32::from_rgb(235, 235, 240),
                                                accent,
                                            ],
                                        ),
                                        (
                                            "light".into(),
                                            "Light".into(),
                                            [
                                                Color32::from_rgb(245, 245, 248),
                                                Color32::from_rgb(25, 25, 30),
                                                accent,
                                            ],
                                        ),
                                    ];
                                    for p in &self.presets {
                                        let preview = ResolvedTheme::compute(&self.presets, Some(&p.id), p.base_dark, None);
                                        opts.push((
                                            p.id.clone(),
                                            p.label.clone(),
                                            [
                                                style::fill(&preview, "page_bg"),
                                                style::fill(&preview, "primary_text"),
                                                style::c32(preview.rgba("accent")),
                                            ],
                                        ));
                                    }
                                    egui::Grid::new("onb_theme_grid")
                                        .num_columns(3)
                                        .spacing([10.0, 10.0])
                                        .show(ui, |ui| {
                                            for (idx, (id, label, swatch)) in opts.iter().enumerate() {
                                                let selected = self.onboarding.theme_choice == *id;
                                                if theme_swatch_card(ui, label, *swatch, selected, col_w, card_bg, accent, text, border) {
                                                    self.onboarding.theme_choice = id.clone();
                                                    live_theme_change = true;
                                                }
                                                if idx % 3 == 2 {
                                                    ui.end_row();
                                                }
                                            }
                                        });
                                    let _ = page_bg;
                                }
                                2 => {
                                    // Step 3: Features (all 8 upstream toggles)
                                    let col_w = ((ui.available_width() - 12.0) / 2.0).max(200.0);
                                    egui::Grid::new("onb_features_grid")
                                        .num_columns(2)
                                        .spacing([12.0, 10.0])
                                        .show(ui, |ui| {
                                            for (idx, (_, title_k, desc_k)) in FEATURES.iter().enumerate() {
                                                let checked = &mut self.onboarding.features[idx];
                                                toggle_card(
                                                    ui,
                                                    &t(&lang, title_k),
                                                    &t(&lang, desc_k),
                                                    checked,
                                                    col_w,
                                                    card_bg,
                                                    accent,
                                                    text,
                                                    muted,
                                                );
                                                if idx % 2 == 1 {
                                                    ui.end_row();
                                                }
                                            }
                                        });
                                }
                                3 => {
                                    // Step 4: Downloads folder + free space + subfolders preview
                                    let root = self
                                        .onboarding
                                        .download_root
                                        .clone()
                                        .unwrap_or_else(|| self.store.settings.download_dir.clone());
                                    ui.horizontal(|ui| {
                                        egui::Frame::new()
                                            .fill(card_bg)
                                            .corner_radius(CornerRadius::same(10))
                                            .inner_margin(Margin::symmetric(12, 9))
                                            .show(ui, |ui| {
                                                ui.set_min_width((ui.available_width() - 120.0).max(160.0));
                                                ui.label(RichText::new(&root).size(13.0).color(text));
                                            });
                                        if ui
                                            .add(egui::Button::new(t(&lang, "onboarding.downloads_browse")).min_size(egui::vec2(96.0, 36.0)))
                                            .clicked()
                                        {
                                            if let Some(picked) = rfd::FileDialog::new().set_directory(&root).pick_folder() {
                                                let norm = pirachest_core::config::normalize_path(&picked);
                                                match check_dir_writable(&norm) {
                                                    Ok(()) => {
                                                        self.onboarding.download_root = Some(norm);
                                                        self.onboarding.download_error = None;
                                                    }
                                                    Err(e) => {
                                                        self.onboarding.download_error = Some(e);
                                                    }
                                                }
                                            }
                                        }
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        if let Some(err) = &self.onboarding.download_error {
                                            ui.label(
                                                RichText::new(format!("{} {err}", t(&lang, "onboarding.downloads_error")))
                                                    .size(12.5)
                                                    .color(style::fill(&theme, "state_error")),
                                            );
                                        } else if let Some(free) = free_space_bytes(std::path::Path::new(&root)) {
                                            ui.label(
                                                RichText::new(format!("{} {}", format_size(free as f64), t(&lang, "onboarding.downloads_free")))
                                                    .size(12.5)
                                                    .color(muted),
                                            );
                                        }
                                        if self.onboarding.download_root.is_some()
                                            && ui.small_button(t(&lang, "onboarding.downloads_reset")).clicked()
                                        {
                                            self.onboarding.download_root = None;
                                            self.onboarding.download_error = None;
                                        }
                                    });
                                    ui.add_space(12.0);
                                    toggle_card(
                                        ui,
                                        &t(&lang, "onboarding.downloads_subfolders"),
                                        &t(&lang, "onboarding.downloads_subfolders_desc"),
                                        &mut self.onboarding.download_subfolders,
                                        ui.available_width(),
                                        card_bg,
                                        accent,
                                        text,
                                        muted,
                                    );
                                    ui.add_space(14.0);
                                    ui.label(RichText::new(t(&lang, "onboarding.downloads_preview")).size(12.5).color(muted));
                                    ui.add_space(6.0);
                                    let changes = self.paths.download_dir_changes(&root, self.onboarding.download_subfolders);
                                    ui.horizontal_wrapped(|ui| {
                                        for (attr, path) in &changes {
                                            if attr == "download_dir" {
                                                continue;
                                            }
                                            if self.onboarding.download_subfolders
                                                || attr == DOWNLOAD_DIR_SUBFOLDERS[0].0
                                            {
                                                let name = std::path::Path::new(path)
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().into_owned())
                                                    .unwrap_or_else(|| path.clone());
                                                egui::Frame::new()
                                                    .fill(card_bg)
                                                    .corner_radius(CornerRadius::same(8))
                                                    .inner_margin(Margin::symmetric(10, 5))
                                                    .show(ui, |ui| {
                                                        ui.label(RichText::new(name).size(12.0).color(text));
                                                    });
                                            }
                                        }
                                    });
                                }
                                _ => {
                                    // Step 5: Preferences (4 toggles + SFX & Ambiance sliders)
                                    let col_w = ((ui.available_width() - 12.0) / 2.0).max(200.0);
                                    let prefs: [(&str, &mut bool); 4] = [
                                        ("startup", &mut self.onboarding.pref_startup),
                                        ("tray", &mut self.onboarding.pref_tray),
                                        ("notify", &mut self.onboarding.pref_notify),
                                        ("external", &mut self.onboarding.pref_external),
                                    ];
                                    egui::Grid::new("onb_prefs_grid")
                                        .num_columns(2)
                                        .spacing([12.0, 10.0])
                                        .show(ui, |ui| {
                                            for (idx, (pid, val)) in prefs.into_iter().enumerate() {
                                                toggle_card(
                                                    ui,
                                                    &t(&lang, &format!("onboarding.pref_{pid}")),
                                                    &t(&lang, &format!("onboarding.pref_{pid}_desc")),
                                                    val,
                                                    col_w,
                                                    card_bg,
                                                    accent,
                                                    text,
                                                    muted,
                                                );
                                                if idx % 2 == 1 {
                                                    ui.end_row();
                                                }
                                            }
                                        });
                                    ui.add_space(12.0);
                                    for (vid, val) in [
                                        ("sfx", &mut self.onboarding.sfx_volume),
                                        ("ambiance", &mut self.onboarding.ambiance_volume),
                                    ] {
                                        egui::Frame::new()
                                            .fill(card_bg)
                                            .corner_radius(CornerRadius::same(12))
                                            .inner_margin(Margin::symmetric(14, 10))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new(t(&lang, &format!("onboarding.pref_{vid}")))
                                                                .size(13.5)
                                                                .strong()
                                                                .color(text),
                                                        );
                                                        ui.label(
                                                            RichText::new(t(&lang, &format!("onboarding.pref_{vid}_desc")))
                                                                .size(12.0)
                                                                .color(muted),
                                                        );
                                                    });
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        let readout = if *val <= 0 {
                                                            t(&lang, "settings.volume_off")
                                                        } else {
                                                            format!("{val}%")
                                                        };
                                                        ui.label(RichText::new(readout).size(12.5).color(muted));
                                                        ui.add(egui::Slider::new(val, 0..=100).show_value(false));
                                                    });
                                                });
                                            });
                                        ui.add_space(8.0);
                                    }
                                }
                            });

                        ui.add_space(16.0);
                        // Footer buttons
                        ui.horizontal(|ui| {
                            if step > 0
                                && ui
                                    .add(egui::Button::new(t(&lang, "onboarding.back")).min_size(egui::vec2(96.0, 38.0)))
                                    .clicked()
                            {
                                self.onboarding.step -= 1;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let next_btn = egui::Button::new(
                                    RichText::new(t(&lang, next_key)).color(on_accent).strong(),
                                )
                                .fill(accent)
                                .corner_radius(CornerRadius::same(10))
                                .min_size(egui::vec2(128.0, 38.0));
                                if ui.add(next_btn).clicked() {
                                    if step < PAGE_TITLES.len() - 1 {
                                        self.onboarding.step += 1;
                                    } else {
                                        finish_now = true;
                                    }
                                }
                            });
                        });
                    });
            });

        if let Some(code) = live_lang_change {
            self.store.settings.language = code.clone();
            self.lang = pirachest_core::i18n::resolve_language(&code);
        }
        if live_theme_change {
            if self.onboarding.theme_choice == "dark" {
                self.store.settings.theme_mode = "Dark".to_string();
                self.store.settings.theme_preset = None;
            } else if self.onboarding.theme_choice == "light" {
                self.store.settings.theme_mode = "Light".to_string();
                self.store.settings.theme_preset = None;
            } else {
                self.store.settings.theme_preset = Some(self.onboarding.theme_choice.clone());
            }
            self.refresh_theme(ctx);
        }
        if finish_now {
            self.onboarding.apply_to_settings(&mut self.store.settings, &self.paths);
            self.lang = pirachest_core::i18n::resolve_language(&self.store.settings.language);
            let _ = self.store.save();
            self.refresh_theme(ctx);
            self.onboarding.active = false;
            self.toast_ok("Setup complete");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn choice_card(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    width: f32,
    card_bg: Color32,
    accent: Color32,
    text: Color32,
    border: Color32,
) -> bool {
    let stroke = if selected {
        Stroke::new(2.0, accent)
    } else {
        Stroke::new(1.0, border)
    };
    let resp = egui::Frame::new()
        .fill(card_bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_min_width(width - 32.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(15.0).strong().color(text));
                if selected {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("●").color(accent));
                    });
                }
            });
        })
        .response;
    ui.interact(resp.rect, ui.scope_id().with(("lang_card", label)), egui::Sense::click()).clicked()
}

#[allow(clippy::too_many_arguments)]
fn theme_swatch_card(
    ui: &mut Ui,
    label: &str,
    swatches: [Color32; 3],
    selected: bool,
    width: f32,
    card_bg: Color32,
    accent: Color32,
    text: Color32,
    border: Color32,
) -> bool {
    let stroke = if selected {
        Stroke::new(2.0, accent)
    } else {
        Stroke::new(1.0, border)
    };
    let resp = egui::Frame::new()
        .fill(card_bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 9))
        .show(ui, |ui| {
            ui.set_min_width(width - 20.0);
            ui.horizontal(|ui| {
                for c in swatches {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 6.0, c);
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(label).size(12.5).strong().color(text));
        })
        .response;
    ui.interact(resp.rect, ui.scope_id().with(("theme_card", label)), egui::Sense::click()).clicked()
}

#[allow(clippy::too_many_arguments)]
fn toggle_card(
    ui: &mut Ui,
    title: &str,
    desc: &str,
    checked: &mut bool,
    width: f32,
    card_bg: Color32,
    accent: Color32,
    text: Color32,
    muted: Color32,
) {
    let stroke = if *checked {
        Stroke::new(1.5, accent)
    } else {
        Stroke::NONE
    };
    let resp = egui::Frame::new()
        .fill(card_bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_min_width(width - 28.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width((width - 80.0).max(100.0));
                    ui.label(RichText::new(title).size(13.5).strong().color(text));
                    ui.add(egui::Label::new(RichText::new(desc).size(12.0).color(muted)).wrap());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(checked, "");
                });
            });
        })
        .response;
    if ui.interact(resp.rect, ui.scope_id().with(("toggle_card", title)), egui::Sense::click()).clicked() {
        *checked = !*checked;
    }
    let _ = theme::auto_dark_from_mode;
}
