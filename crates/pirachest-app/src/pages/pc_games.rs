//! Live PC Games / Repacks page backed by FitGirl WordPress JSON API + Steam Store enrichment.

use crate::style;
use crate::widgets;
use crate::{t, App};
use eframe::egui::{self, Align, Color32, CornerRadius, Margin, RichText, Stroke, Ui};
use pirachest_core::repacks::{
    build_http_client, fetch_fitgirl_feed, load_steam_cache, lookup_steam_meta, save_steam_cache,
    RepackGame, SteamMeta,
};
use std::sync::mpsc::{self, Receiver};

pub enum RepackEvent {
    Feed {
        page: u32,
        search: String,
        res: Result<Vec<RepackGame>, String>,
    },
    SteamBatch(Vec<(String, SteamMeta)>),
}

pub struct PcGamesPage {
    pub items: Vec<RepackGame>,
    pub search: String,
    pub active_search: String,
    pub page: u32,
    pub loading: bool,
    pub error: Option<String>,
    pub selected: Option<usize>,
    pub hero_index: usize,
    pub initialized: bool,
    pub rx: Option<Receiver<RepackEvent>>,
}

impl Default for PcGamesPage {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            search: String::new(),
            active_search: String::new(),
            page: 1,
            loading: false,
            error: None,
            selected: None,
            hero_index: 0,
            initialized: false,
            rx: None,
        }
    }
}

impl App {
    pub(crate) fn kick_repacks_fetch(&mut self, page: u32, search: String, force_refresh: bool) {
        self.pc_games.loading = true;
        self.pc_games.error = None;
        self.pc_games.page = page;
        self.pc_games.active_search = search.clone();
        self.pc_games.initialized = true;

        let (tx, rx) = mpsc::channel();
        self.pc_games.rx = Some(rx);
        let paths = self.paths.clone();

        std::thread::spawn(move || {
            let client = build_http_client();
            let res = fetch_fitgirl_feed(&client, &paths, page, &search, force_refresh);
            let games_for_enrich = res.as_ref().ok().cloned().unwrap_or_default();
            let _ = tx.send(RepackEvent::Feed {
                page,
                search,
                res,
            });

            // Enrich missing Steam covers/Metascores in the background (up to 16 per batch).
            if !games_for_enrich.is_empty() {
                let mut steam_cache = load_steam_cache(&paths);
                let mut batch = Vec::new();
                for g in games_for_enrich.into_iter().take(18) {
                    let key = g.clean_title.to_ascii_lowercase();
                    if steam_cache.contains_key(&key) {
                        continue;
                    }
                    if let Some(meta) = lookup_steam_meta(&client, &g.clean_title) {
                        steam_cache.insert(key.clone(), meta.clone());
                        batch.push((key, meta));
                    }
                }
                if !batch.is_empty() {
                    save_steam_cache(&paths, &steam_cache);
                    let _ = tx.send(RepackEvent::SteamBatch(batch));
                }
            }
        });
    }

    pub(crate) fn poll_repacks(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &self.pc_games.rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if !events.is_empty() {
            for ev in events {
                match ev {
                    RepackEvent::Feed { res, .. } => {
                        self.pc_games.loading = false;
                        match res {
                            Ok(items) => {
                                self.pc_games.items = items;
                                self.pc_games.error = None;
                            }
                            Err(e) => {
                                self.pc_games.error = Some(e);
                            }
                        }
                    }
                    RepackEvent::SteamBatch(batch) => {
                        for (key, meta) in batch {
                            for g in &mut self.pc_games.items {
                                if g.clean_title.to_ascii_lowercase() == key {
                                    g.cover_url = Some(meta.cover_url.clone());
                                    g.hero_url = Some(meta.hero_url.clone());
                                    g.steam_app_id = Some(meta.app_id);
                                    g.metascore = meta.metascore.clone();
                                }
                            }
                        }
                    }
                }
            }
            ctx.request_repaint();
        }
    }

    pub(crate) fn ui_pc_games(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let theme = self.theme.clone();
        let lang = self.lang.clone();
        let text = style::fill(&theme, "primary_text");
        let muted = style::fill(&theme, "muted");
        let accent = style::c32(theme.rgba("accent"));

        if !self.pc_games.initialized {
            self.kick_repacks_fetch(1, String::new(), false);
        }

        style::heading(
            ui,
            &theme,
            &t(&lang, "nav.pc_games"),
            "Live repack catalog from FitGirl JSON API, enriched with Steam 600×900 cover art and Metascores (cached locally for instant reloads).",
        );

        // Search & actions bar
        let mut trigger_search = false;
        let mut trigger_refresh = false;
        ui.horizontal(|ui| {
            let te = ui.add(
                egui::TextEdit::singleline(&mut self.pc_games.search)
                    .hint_text("Search PC games...")
                    .desired_width(320.0),
            );
            if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger_search = true;
            }
            if ui.add(widgets::accent_button(&theme, "Search")).clicked() {
                trigger_search = true;
            }
            if ui.add(widgets::secondary_button(&theme, "Refresh")).clicked() {
                trigger_refresh = true;
            }
            if self.pc_games.loading {
                ui.add(egui::Spinner::new().size(15.0));
                ui.label(RichText::new("Loading feed...").size(12.0).color(muted));
            }
        });
        if trigger_search {
            let q = self.pc_games.search.trim().to_string();
            self.kick_repacks_fetch(1, q, false);
        } else if trigger_refresh {
            let q = self.pc_games.active_search.clone();
            self.kick_repacks_fetch(self.pc_games.page, q, true);
        }

        ui.add_space(10.0);

        if let Some(err) = &self.pc_games.error {
            style::card(&theme).show(ui, |ui| {
                ui.label(
                    RichText::new(format!("Could not load feed: {err}"))
                        .color(style::fill(&theme, "state_error")),
                );
            });
            ui.add_space(8.0);
        }

        // Responsive poster grid
        let items = self.pc_games.items.clone();
        let card_w = 166.0;
        let cover_h = 244.0;
        let avail_w = ui.available_width();
        let cols = ((avail_w + 14.0) / (card_w + 14.0)).floor().max(2.0) as usize;

        if items.is_empty() && !self.pc_games.loading {
            style::card(&theme).show(ui, |ui| {
                ui.label(RichText::new("No games matched this query.").color(muted));
            });
        } else {
            let mut open_url: Option<String> = None;
            egui::Grid::new("pc_games_poster_grid")
                .num_columns(cols)
                .spacing([14.0, 18.0])
                .show(ui, |ui| {
                    for (idx, game) in items.iter().enumerate() {
                        let tex_id = game
                            .cover_url
                            .as_deref()
                            .and_then(|u| self.artwork.request(&ctx, u, 240, 360));
                        let selected = self.pc_games.selected == Some(idx);
                        let resp = poster_card(
                            ui,
                            &theme,
                            &game.clean_title,
                            game.metascore.as_deref(),
                            &game.date_gmt,
                            tex_id,
                            card_w,
                            cover_h,
                            selected,
                            ("pc_game", idx),
                        );
                        if resp.clicked() {
                            self.pc_games.selected = Some(idx);
                        }
                        if resp.double_clicked() {
                            open_url = Some(game.page_url.clone());
                        }
                        if (idx + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
            if let Some(url) = open_url {
                open_external_url(&url);
            }
        }

        ui.add_space(16.0);
        // Pagination
        ui.horizontal(|ui| {
            let prev_ok = self.pc_games.page > 1 && !self.pc_games.loading;
            if ui
                .add_enabled(prev_ok, widgets::secondary_button(&theme, "Previous"))
                .clicked()
            {
                let next_p = self.pc_games.page - 1;
                let q = self.pc_games.active_search.clone();
                self.kick_repacks_fetch(next_p, q, false);
            }
            ui.label(RichText::new(format!("Page {}", self.pc_games.page)).color(muted));
            let next_ok = !self.pc_games.items.is_empty() && !self.pc_games.loading;
            if ui
                .add_enabled(next_ok, widgets::secondary_button(&theme, "Next"))
                .clicked()
            {
                let next_p = self.pc_games.page + 1;
                let q = self.pc_games.active_search.clone();
                self.kick_repacks_fetch(next_p, q, false);
            }
        });

        // Selected game detail panel
        if let Some(sel_idx) = self.pc_games.selected {
            if let Some(game) = items.get(sel_idx) {
                ui.add_space(14.0);
                style::card(&theme).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let hero_tex = game
                            .hero_url
                            .as_deref()
                            .or(game.cover_url.as_deref())
                            .and_then(|u| self.artwork.request(&ctx, u, 460, 215));
                        if let Some(tid) = hero_tex {
                            ui.add(
                                egui::Image::new(egui::load::SizedTexture::new(tid, egui::vec2(260.0, 122.0)))
                                    .corner_radius(10),
                            );
                        }
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&game.clean_title).size(19.0).strong().color(text));
                            ui.label(RichText::new(&game.raw_title).size(12.0).color(muted));
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                style::pill(ui, &theme, &game.source);
                                if !game.date_gmt.is_empty() {
                                    style::pill(ui, &theme, &game.date_gmt);
                                }
                                if let Some(ms) = &game.metascore {
                                    style::pill(ui, &theme, &format!("Metascore {ms}"));
                                }
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if ui.add(widgets::accent_button(&theme, "Open Repack Page")).clicked() {
                                    open_external_url(&game.page_url);
                                }
                                if let Some(app_id) = game.steam_app_id {
                                    if ui.add(widgets::secondary_button(&theme, "View on Steam")).clicked() {
                                        open_external_url(&format!("https://store.steampowered.com/app/{app_id}/"));
                                    }
                                }
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if ui.add(widgets::secondary_button(&theme, "Close")).clicked() {
                                        self.pc_games.selected = None;
                                    }
                                });
                            });
                        });
                    });
                });
            }
        }
        let _ = accent;
    }
}

/// Reusable crisp vertical 2:3 game/media poster card with animated hover border & shimmer placeholder.
#[allow(clippy::too_many_arguments)]
pub fn poster_card(
    ui: &mut Ui,
    theme: &pirachest_core::theme::ResolvedTheme,
    title: &str,
    badge: Option<&str>,
    subtitle: &str,
    tex_id: Option<egui::TextureId>,
    w: f32,
    h: f32,
    selected: bool,
    id_salt: (&str, usize),
) -> egui::Response {
    let accent = style::c32(theme.rgba("accent"));
    let card_bg = style::fill(theme, "card_bg");
    let text = style::fill(theme, "primary_text");
    let muted = style::fill(theme, "muted");

    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h + 46.0), egui::Sense::click());
    let hovered = resp.hovered();
    let anim = ui
        .ctx()
        .animate_bool(ui.scope_id().with(id_salt), hovered || selected);
    if anim > 0.0 && anim < 1.0 {
        ui.ctx().request_repaint();
    }

    let lift = -3.0 * anim;
    let img_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.top() + 3.0 + lift),
        egui::vec2(w, h),
    );
    let painter = ui.painter();

    // Base rounded frame
    painter.rect_filled(img_rect, CornerRadius::same(11), card_bg);

    if let Some(tid) = tex_id {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(tid, img_rect, uv, Color32::WHITE);
    } else {
        // Soft pulsing shimmer placeholder while artwork loads
        let t_now = ui.input(|i| i.time);
        let pulse = ((t_now * 2.2 + id_salt.1 as f64 * 0.4).sin() * 0.5 + 0.5) as f32;
        let shimmer = Color32::from_rgba_unmultiplied(text.r(), text.g(), text.b(), (10.0 + pulse * 14.0) as u8);
        painter.rect_filled(img_rect, CornerRadius::same(11), shimmer);
    }

    // Metascore / badge pill on top-right corner
    if let Some(b) = badge.filter(|s| !s.trim().is_empty()) {
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(img_rect.right() - 38.0, img_rect.top() + 8.0),
            egui::vec2(30.0, 20.0),
        );
        painter.rect_filled(
            pill_rect,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(12, 12, 18, 210),
        );
        painter.text(
            pill_rect.center(),
            egui::Align2::CENTER_CENTER,
            b,
            egui::FontId::proportional(11.0),
            accent,
        );
    }

    // Smooth animated hover border (all 4 sides, never clipped!)
    let stroke_alpha = (anim * 230.0) as u8;
    if stroke_alpha > 4 {
        painter.rect_stroke(
            img_rect,
            CornerRadius::same(11),
            Stroke::new(
                2.0,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), stroke_alpha),
            ),
            egui::StrokeKind::Outside,
        );
    }

    // Title & subtitle below
    let title_pos = egui::pos2(rect.left() + 2.0, img_rect.bottom() + 7.0);
    let galley = painter.layout(
        title.to_string(),
        egui::FontId::proportional(12.8),
        text,
        w - 4.0,
    );
    let max_lines_galley = if galley.rows.len() > 2 {
        painter.layout(
            truncate_chars(title, 36),
            egui::FontId::proportional(12.8),
            text,
            w - 4.0,
        )
    } else {
        galley
    };
    painter.galley(title_pos, max_lines_galley, text);

    if !subtitle.is_empty() {
        painter.text(
            egui::pos2(rect.left() + 2.0, img_rect.bottom() + 30.0),
            egui::Align2::LEFT_TOP,
            subtitle,
            egui::FontId::proportional(11.0),
            muted,
        );
    }

    let _ = Margin::ZERO;
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn truncate_chars(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

pub fn open_external_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}
