//! Polished PiraChest Home dashboard matching original layout:
//! - Featured Hero Billboard (wide backdrop + left vertical cover + eyebrow + CTA + slide dots)
//! - Horizontal cover-art carousels (`Trending Games`, `Recent Games`, `Continue`, `Music`)
//! - Compact local stats bar (cached ROM count — zero 871k-row SQLite scan per frame!)

use crate::pages::pc_games::{open_external_url, poster_card};
use crate::style;
use crate::widgets::{self, fmt_duration};
use crate::{t, tw, App, Page};
use eframe::egui::{self, Align, Color32, CornerRadius, Margin, RichText, Stroke, Ui};
use pirachest_core::music::{Track, TrackSort};

impl App {
    pub(crate) fn ui_home(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let theme = self.theme.clone();
        let lang = self.lang.clone();
        let text = style::fill(&theme, "primary_text");
        let muted = style::fill(&theme, "muted");
        let accent = style::c32(theme.rgba("accent"));

        // Auto-kick the live PC Games feed once on startup (disk-cached -> instant on warm launch)
        if !self.pc_games.initialized {
            self.kick_repacks_fetch(1, String::new(), false);
        }

        // Welcome header
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(t(&lang, "home.dashboard_welcome")).size(24.0).strong().color(text));
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        t(&lang, "app.name"),
                        pirachest_core::version::version_label()
                    ))
                    .size(12.0)
                    .color(muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                style::pill(ui, &theme, pirachest_core::version::channel());
            });
        });
        ui.add_space(12.0);

        let mut navigate: Option<Page> = None;
        let mut play: Option<(Track, Vec<Track>, usize)> = None;
        let mut remove_continue: Option<String> = None;
        let mut open_game_idx: Option<usize> = None;
        let mut start_sync = false;

        // 1. Featured Hero Billboard (matching original screenshot 2!)
        let feed = self.pc_games.items.clone();
        if !feed.is_empty() {
            let hero_count = feed.len().min(6);
            let hidx = self.pc_games.hero_index % hero_count;
            let hero = &feed[hidx];
            let hero_w = ui.available_width().min(1240.0);
            let hero_h = 236.0;

            let bg_tid = hero
                .hero_url
                .as_deref()
                .or(hero.cover_url.as_deref())
                .and_then(|u| self.artwork.request(&ctx, u, 920, 430));
            let cover_tid = hero
                .cover_url
                .as_deref()
                .and_then(|u| self.artwork.request(&ctx, u, 240, 360));

            let (hero_rect, _) = ui.allocate_exact_size(egui::vec2(hero_w, hero_h), egui::Sense::hover());
            let painter = ui.painter();
            let base_bg = style::fill(&theme, "card_bg");
            painter.rect_filled(hero_rect, CornerRadius::same(16), base_bg);

            // Backdrop art (or embedded stable banner)
            if let Some(tid) = bg_tid.or_else(|| self.banner.as_ref().map(|b| b.id())) {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(
                    tid,
                    hero_rect,
                    uv,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 195),
                );
            }

            // Smooth tinted gradient scrim (strong left -> clear right, subtle bottom fade)
            let scrim_l = Color32::from_rgba_unmultiplied(
                (base_bg.r() as u16 / 2 + accent.r() as u16 / 5) as u8,
                (base_bg.g() as u16 / 2 + accent.g() as u16 / 10) as u8,
                (base_bg.b() as u16 / 2 + accent.b() as u16 / 4) as u8,
                238,
            );
            let scrim_r = Color32::from_rgba_unmultiplied(12, 12, 20, 96);
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(hero_rect.left_top(), scrim_l);
            mesh.colored_vertex(hero_rect.right_top(), scrim_r);
            mesh.colored_vertex(hero_rect.right_bottom(), Color32::from_rgba_unmultiplied(12, 12, 20, 190));
            mesh.colored_vertex(hero_rect.left_bottom(), scrim_l);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));
            painter.rect_stroke(
                hero_rect,
                CornerRadius::same(16),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
                egui::StrokeKind::Inside,
            );

            // Overlay hero content inside the hero rect
            let mut hero_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(hero_rect.shrink2(egui::vec2(20.0, 18.0)))
                    .layout(egui::Layout::left_to_right(Align::Center)),
            );
            // Left vertical poster inset
            let p_size = egui::vec2(132.0, 196.0);
            let (p_rect, _) = hero_ui.allocate_exact_size(p_size, egui::Sense::hover());
            hero_ui.painter().rect_filled(p_rect, CornerRadius::same(10), Color32::from_rgb(20, 20, 28));
            if let Some(tid) = cover_tid {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                hero_ui.painter().image(tid, p_rect, uv, Color32::WHITE);
            }
            hero_ui.add_space(22.0);
            hero_ui.vertical(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("POPULAR THIS WEEK")
                        .size(11.0)
                        .strong()
                        .color(Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(&hero.clean_title)
                        .size(28.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(4.0);
                let mut meta = vec![hero.source.clone()];
                if !hero.date_gmt.is_empty() {
                    meta.push(hero.date_gmt.clone());
                }
                if let Some(ms) = &hero.metascore {
                    meta.push(format!("Metascore {ms}"));
                }
                ui.label(
                    RichText::new(meta.join("  ·  "))
                        .size(13.0)
                        .color(Color32::from_rgba_unmultiplied(255, 255, 255, 205)),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui.add(widgets::accent_button(&theme, "Browse PC Games")).clicked() {
                        navigate = Some(Page::PcGames);
                    }
                    if ui.add(widgets::secondary_button(&theme, "Open Repack")).clicked() {
                        open_external_url(&hero.page_url);
                    }
                    ui.add_space(16.0);
                    // Slide dots
                    for i in 0..hero_count {
                        let active = i == hidx;
                        let target_w = if active { 22.0 } else { 8.0 };
                        let anim_w = ui.ctx().animate_value_with_time(
                            ui.scope_id().with(("hero_dot", i)),
                            target_w,
                            0.18,
                        );
                        let (dr, dresp) = ui.allocate_exact_size(egui::vec2(anim_w, 8.0), egui::Sense::click());
                        ui.painter().rect_filled(
                            dr,
                            CornerRadius::same(4),
                            if active {
                                Color32::WHITE
                            } else {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 95)
                            },
                        );
                        if dresp.clicked() {
                            self.pc_games.hero_index = i;
                        }
                    }
                });
            });
            ui.add_space(20.0);
        } else if let Some(banner) = &self.banner {
            let width = ui.available_width().min(1240.0);
            let height = (width / 4.2).clamp(110.0, 220.0);
            ui.add(
                egui::Image::new(egui::load::SizedTexture::new(banner.id(), egui::vec2(width, height)))
                    .corner_radius(14),
            );
            ui.add_space(16.0);
        }

        // 2. Trending Games Carousel (matches original screenshot 2!)
        if !feed.is_empty() {
            section_header(ui, &theme, "Trending Games", Some("View All"), &mut navigate, Some(Page::PcGames));
            ui.add_space(6.0);
            egui::ScrollArea::horizontal()
                .id_salt("home_trending_games")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        for (idx, g) in feed.iter().take(14).enumerate() {
                            let tid = g
                                .cover_url
                                .as_deref()
                                .and_then(|u| self.artwork.request(&ctx, u, 240, 360));
                            let resp = poster_card(
                                ui,
                                &theme,
                                &g.clean_title,
                                g.metascore.as_deref(),
                                &g.date_gmt,
                                tid,
                                156.0,
                                232.0,
                                false,
                                ("home_trend", idx),
                            );
                            if resp.clicked() {
                                open_game_idx = Some(idx);
                            }
                        }
                    });
                });
            ui.add_space(18.0);
        }

        // 3. Recent Games Carousel
        if feed.len() > 14 {
            section_header(ui, &theme, "Recent Games", Some("View All"), &mut navigate, Some(Page::PcGames));
            ui.add_space(6.0);
            egui::ScrollArea::horizontal()
                .id_salt("home_recent_games")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        for (offset, g) in feed.iter().skip(14).take(14).enumerate() {
                            let idx = 14 + offset;
                            let tid = g
                                .cover_url
                                .as_deref()
                                .and_then(|u| self.artwork.request(&ctx, u, 240, 360));
                            let resp = poster_card(
                                ui,
                                &theme,
                                &g.clean_title,
                                g.metascore.as_deref(),
                                &g.date_gmt,
                                tid,
                                156.0,
                                232.0,
                                false,
                                ("home_recent", idx),
                            );
                            if resp.clicked() {
                                open_game_idx = Some(idx);
                            }
                        }
                    });
                });
            ui.add_space(18.0);
        }

        // 4. Local stats strip (cached total_roms — zero SQLite scan per frame!)
        let roms = self.cached_total_roms;
        let stats = self.downloads.stats();
        let continue_items = self.continue_store.items(None);
        let recent: Vec<Track> = {
            let mut list: Vec<Track> = self.music.sorted(TrackSort::Added).into_iter().cloned().collect();
            list.reverse();
            list.truncate(10);
            list
        };
        ui.horizontal_wrapped(|ui| {
            widgets::stat_tile(ui, &theme, &t(&lang, "nav.minerva"), &roms.to_string());
            widgets::stat_tile(ui, &theme, "PC Games", &feed.len().to_string());
            widgets::stat_tile(ui, &theme, &t(&lang, "nav.music"), &self.music.tracks.len().to_string());
            widgets::stat_tile(ui, &theme, &t(&lang, "download.stats_active"), &stats.active.to_string());
        });
        ui.add_space(14.0);

        // 5. Continue Watching row
        if self.store.settings.home_show_continue && !continue_items.is_empty() {
            section_header(ui, &theme, &t(&lang, "home.dashboard_continue_title"), None, &mut navigate, None);
            ui.add_space(4.0);
            egui::ScrollArea::horizontal().id_salt("home_continue").max_height(150.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let limit = self.store.settings.home_continue_limit.max(1) as usize;
                    for item in continue_items.iter().take(limit) {
                        style::card(&theme).show(ui, |ui| {
                            ui.set_width(230.0);
                            ui.label(RichText::new(&item.title).strong().color(text));
                            if !item.subtitle.is_empty() {
                                ui.label(RichText::new(&item.subtitle).size(12.0).color(muted));
                            }
                            let fraction = if item.duration_ms > 0 {
                                (item.position_ms as f32 / item.duration_ms as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            widgets::progress_bar(ui, &theme, fraction, 200.0, 6.0, accent);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} / {}",
                                        fmt_duration(item.position_ms as f64 / 1000.0),
                                        fmt_duration(item.duration_ms as f64 / 1000.0)
                                    ))
                                    .size(11.0)
                                    .color(muted),
                                );
                                if ui.add(widgets::secondary_button(&theme, &t(&lang, "download.remove"))).clicked() {
                                    remove_continue = Some(item.id.clone());
                                }
                            });
                        });
                    }
                });
            });
            ui.add_space(12.0);
        }

        // 6. Recently added music
        if self.store.settings.home_show_new_music && !recent.is_empty() {
            section_header(ui, &theme, &t(&lang, "home.dashboard_recently_added_title"), Some(&t(&lang, "nav.music")), &mut navigate, Some(Page::Music));
            ui.add_space(4.0);
            egui::ScrollArea::horizontal().id_salt("home_music").max_height(140.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let queue: Vec<Track> = recent.clone();
                    for (index, track) in recent.iter().enumerate() {
                        style::card(&theme).show(ui, |ui| {
                            ui.set_width(200.0);
                            ui.label(RichText::new(&track.title).strong().color(text));
                            ui.label(RichText::new(track.display_artist()).size(12.0).color(muted));
                            ui.label(RichText::new(fmt_duration(track.duration_secs)).size(11.0).color(muted));
                            if ui.add(widgets::accent_button(&theme, &t(&lang, "music.play"))).clicked() {
                                play = Some((track.clone(), queue.clone(), index));
                            }
                        });
                    }
                });
            });
            ui.add_space(12.0);
        }

        // 7. Quick Actions (Minerva Sync + Downloads)
        if stats.total > 0 {
            style::card(&theme).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tw(
                            &lang,
                            "home.dashboard_active_downloads",
                            Some("{count} downloads active"),
                            &[("count", stats.active.to_string())],
                        ))
                        .strong()
                        .color(text),
                    );
                    if ui.add(widgets::secondary_button(&theme, &t(&lang, "nav.downloads"))).clicked() {
                        navigate = Some(Page::Downloads);
                    }
                });
            });
        } else if roms == 0 {
            style::card(&theme).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Minerva ROM index not synced yet.").color(muted));
                    if ui.add(widgets::accent_button(&theme, &t(&lang, "home.sync_database"))).clicked() {
                        start_sync = true;
                    }
                });
            });
        }

        let _ = Margin::ZERO;
        if let Some(gi) = open_game_idx {
            self.pc_games.selected = Some(gi);
            self.navigate(Page::PcGames);
        }
        if let Some(page) = navigate {
            self.navigate(page);
        }
        if let Some((track, queue, idx)) = play {
            self.play_track(track, queue, idx);
        }
        if let Some(id) = remove_continue {
            self.continue_store.remove(&id);
            self.toast_info("Removed from Continue");
        }
        if start_sync {
            self.start_sync(false);
        }
    }
}

fn section_header(
    ui: &mut Ui,
    theme: &pirachest_core::theme::ResolvedTheme,
    title: &str,
    cta: Option<&str>,
    navigate: &mut Option<Page>,
    target: Option<Page>,
) {
    let text = style::fill(theme, "primary_text");
    let muted = style::fill(theme, "muted");
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(18.0).strong().color(text));
        if let (Some(label), Some(page)) = (cta, target) {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new(format!("{label}  →")).size(12.5).color(muted)).frame(false))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *navigate = Some(page);
                }
            });
        }
    });
}
