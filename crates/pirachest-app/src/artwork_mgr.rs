//! Non-blocking background artwork loader + bounded egui TextureHandle LRU cache.

use eframe::egui;
use pirachest_core::artwork::{artwork_dir, cache_key, fetch_artwork, ArtworkPixels};
use pirachest_core::config::Paths;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

const MAX_TEXTURES: usize = 128;

struct LoadedArt {
    key: String,
    pixels: ArtworkPixels,
}

pub struct ArtworkManager {
    dir: PathBuf,
    client: reqwest::blocking::Client,
    tx: Sender<LoadedArt>,
    rx: Receiver<LoadedArt>,
    textures: HashMap<String, egui::TextureHandle>,
    order: VecDeque<String>,
    inflight: HashSet<String>,
    failed: HashSet<String>,
}

impl ArtworkManager {
    pub fn new(paths: &Paths) -> Self {
        let (tx, rx) = mpsc::channel();
        let client = pirachest_core::repacks::build_http_client();
        Self {
            dir: artwork_dir(paths),
            client,
            tx,
            rx,
            textures: HashMap::new(),
            order: VecDeque::new(),
            inflight: HashSet::new(),
            failed: HashSet::new(),
        }
    }

    /// Uploads any finished background decodes into GPU textures. Returns `true` if new art arrived.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let mut updated = false;
        while let Ok(item) = self.rx.try_recv() {
            self.inflight.remove(&item.key);
            if item.pixels.width == 0 || item.pixels.height == 0 {
                self.failed.insert(item.key);
                continue;
            }
            let size = [item.pixels.width as usize, item.pixels.height as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, &item.pixels.rgba);
            let handle = ctx.load_texture(item.key.clone(), color, egui::TextureOptions::LINEAR);
            self.insert_lru(item.key, handle);
            updated = true;
        }
        updated
    }

    fn insert_lru(&mut self, key: String, tex: egui::TextureHandle) {
        if let Some(pos) = self.order.iter().position(|k| k == &key) {
            self.order.remove(pos);
        }
        while self.order.len() >= MAX_TEXTURES {
            if let Some(old) = self.order.pop_front() {
                self.textures.remove(&old);
            }
        }
        self.order.push_back(key.clone());
        self.textures.insert(key, tex);
    }

    /// Gets a cached texture or schedules an async background fetch+decode+resize.
    pub fn request(&mut self, ctx: &egui::Context, url: &str, max_w: u32, max_h: u32) -> Option<egui::TextureId> {
        let clean = url.trim();
        if clean.is_empty() {
            return None;
        }
        let key = cache_key(clean, max_w, max_h);
        if let Some(tex) = self.textures.get(&key) {
            return Some(tex.id());
        }
        if self.inflight.contains(&key) || self.failed.contains(&key) {
            return None;
        }
        self.inflight.insert(key.clone());
        let tx = self.tx.clone();
        let dir = self.dir.clone();
        let client = self.client.clone();
        let url_owned = clean.to_string();
        let ctx_c = ctx.clone();
        std::thread::spawn(move || {
            let res = fetch_artwork(&client, &dir, &url_owned, max_w, max_h).unwrap_or(ArtworkPixels {
                width: 0,
                height: 0,
                rgba: Vec::new(),
            });
            let _ = tx.send(LoadedArt { key, pixels: res });
            ctx_c.request_repaint();
        });
        None
    }

    pub fn has_inflight(&self) -> bool {
        !self.inflight.is_empty()
    }
}
