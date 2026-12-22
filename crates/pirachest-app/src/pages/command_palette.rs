//! Global Ctrl+K Command Palette: instant fuzzy jump across pages, PC Games, Music, and Minerva ROMs.

use crate::style;
use crate::{t, App, Page};
use eframe::egui::{self, Align2, Color32, CornerRadius, Margin, RichText, Stroke};
use pirachest_core::command::fuzzy_score;

#[derive(Default)]
pub struct CommandPalette {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    pub focus_pending: bool,
}

enum PaletteAction {
    Navigate(Page),
    OpenPcGame(usize),
    SearchMinerva(String),
    RunOnboarding,
    RefreshPcGames,
}

struct PaletteEntry {
    title: String,
    subtitle: String,
    score: i32,
    action: PaletteAction,
}

impl App {
    pub(crate) fn toggle_command_palette(&mut self) {
        self.palette.open = !self.palette.open;
        if self.palette.open {
            self.palette.query.clear();
            self.palette.selected = 0;
            self.palette.focus_pending = true;
        }
    }

    pub(crate) fn ui_command_palette(&mut self, ctx: &egui::Context) {
        if !self.palette.open {
            return;
        }
        let anim = ctx.animate_bool(egui::Id::unique("pirachest_palette_anim"), self.palette.open);
        if anim < 0.99 {
            ctx.request_repaint();
        }
        let theme = self.theme.clone();
        let lang = self.lang.clone();
        let bg = style::fill(&theme, "dialog_bg");
        let border = style::over(style::c32(theme.rgba("dialog_border")), bg);
        let text = style::fill(&theme, "primary_text");
        let muted = style::fill(&theme, "muted");
        let accent = style::c32(theme.rgba("accent"));
        let screen = ctx.content_rect();

        // Scrim click closes palette
        let scrim = egui::Area::new(egui::Id::unique("pirachest_palette_scrim"))
            .fixed_pos(screen.min)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, (140.0 * anim) as u8),
                );
                resp
            })
            .inner;
        if scrim.clicked() {
            self.palette.open = false;
            return;
        }

        // Gather candidates
        let q = self.palette.query.trim().to_string();
        let mut entries: Vec<PaletteEntry> = Vec::new();

        for (page, label_key, desc) in [
            (Page::Home, "nav.home", "Dashboard & featured carousels"),
            (Page::PcGames, "nav.pc_games", "Live repack catalog with Steam covers"),
            (Page::Minerva, "nav.minerva", "Search 870k+ ROM index"),
            (Page::Music, "nav.music", "Local audio library & playback"),
            (Page::Sailseek, "nav.sailseek", "Federated local search"),
            (Page::Downloads, "nav.downloads", "HTTP(S) download queue"),
            (Page::Settings, "nav.settings", "Themes, languages, folders"),
            (Page::About, "nav.about", "Version & port status"),
        ] {
            let label = t(&lang, label_key);
            if let Some(sc) = fuzzy_score(&q, &format!("{label} {desc}")) {
                entries.push(PaletteEntry {
                    title: label,
                    subtitle: desc.to_string(),
                    score: sc + 20,
                    action: PaletteAction::Navigate(page),
                });
            }
        }

        if let Some(sc) = fuzzy_score(&q, "Run Setup Wizard onboarding") {
            entries.push(PaletteEntry {
                title: "Run Setup Wizard".to_string(),
                subtitle: "Re-open the 5-step first-run onboarding".to_string(),
                score: sc,
                action: PaletteAction::RunOnboarding,
            });
        }
        if let Some(sc) = fuzzy_score(&q, "Refresh PC Games feed repacks") {
            entries.push(PaletteEntry {
                title: "Refresh PC Games Feed".to_string(),
                subtitle: "Force-refresh FitGirl + Steam cover feed".to_string(),
                score: sc,
                action: PaletteAction::RefreshPcGames,
            });
        }

        for (idx, g) in self.pc_games.items.iter().enumerate() {
            if let Some(sc) = fuzzy_score(&q, &g.clean_title) {
                entries.push(PaletteEntry {
                    title: g.clean_title.clone(),
                    subtitle: format!("PC Game · {}", g.date_gmt),
                    score: sc + 15,
                    action: PaletteAction::OpenPcGame(idx),
                });
            }
        }

        if !q.is_empty() {
            entries.push(PaletteEntry {
                title: format!("Search Minerva ROMs for \"{q}\""),
                subtitle: "Jump directly to Minerva index".to_string(),
                score: 120,
                action: PaletteAction::SearchMinerva(q.clone()),
            });
        }

        entries.sort_by(|a, b| b.score.cmp(&a.score));
        entries.truncate(10);

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.palette.open = false;
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) && !entries.is_empty() {
            self.palette.selected = (self.palette.selected + 1) % entries.len();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !entries.is_empty() {
            self.palette.selected = (self.palette.selected + entries.len() - 1) % entries.len();
        }
        let mut chosen: Option<usize> = None;
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !entries.is_empty() {
            chosen = Some(self.palette.selected.min(entries.len() - 1));
        }

        let panel_w = 560.0_f32.min(screen.width() - 48.0);
        egui::Area::new(egui::Id::unique("pirachest_palette_panel"))
            .anchor(Align2::CENTER_TOP, [0.0, 96.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.2, border))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(panel_w);
                        let te = ui.add(
                            egui::TextEdit::singleline(&mut self.palette.query)
                                .hint_text("Jump to page, game, or ROM search...")
                                .font(egui::FontId::proportional(15.5))
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(10, 9)),
                        );
                        if self.palette.focus_pending {
                            te.request_focus();
                            self.palette.focus_pending = false;
                        }
                        if te.changed() {
                            self.palette.selected = 0;
                        }
                        ui.add_space(8.0);
                        for (idx, e) in entries.iter().enumerate() {
                            let sel = idx == self.palette.selected.min(entries.len().saturating_sub(1));
                            let row_bg = if sel {
                                style::fill(&theme, "nav_selected_bg")
                            } else {
                                Color32::TRANSPARENT
                            };
                            let resp = egui::Frame::new()
                                .fill(row_bg)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_min_width(panel_w - 20.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&e.title)
                                                .size(13.5)
                                                .strong()
                                                .color(if sel { accent } else { text }),
                                        );
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(&e.subtitle).size(11.5).color(muted));
                                        });
                                    });
                                })
                                .response;
                            if ui
                                .interact(resp.rect, ui.scope_id().with(("pal_row", idx)), egui::Sense::click())
                                .clicked()
                            {
                                chosen = Some(idx);
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("↑↓ navigate · Enter open · Esc close")
                                .size(11.0)
                                .color(muted),
                        );
                    });
            });

        if let Some(idx) = chosen {
            if let Some(entry) = entries.into_iter().nth(idx) {
                self.palette.open = false;
                match entry.action {
                    PaletteAction::Navigate(p) => self.navigate(p),
                    PaletteAction::OpenPcGame(gi) => {
                        self.pc_games.selected = Some(gi);
                        self.navigate(Page::PcGames);
                    }
                    PaletteAction::SearchMinerva(query) => {
                        self.minerva.query = query;
                        self.minerva.page = 0;
                        self.navigate(Page::Minerva);
                    }
                    PaletteAction::RunOnboarding => self.open_onboarding(),
                    PaletteAction::RefreshPcGames => {
                        self.kick_repacks_fetch(1, String::new(), true);
                        self.navigate(Page::PcGames);
                    }
                }
            }
        }
    }
}
