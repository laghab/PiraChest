//! Live PC Games / Repacks feed using public JSON APIs:
//! - FitGirl WordPress JSON API (`fitgirl-repacks.site/wp-json/wp/v2/posts`)
//! - Steam Store Search API (`store.steampowered.com/api/storesearch/`) for crisp 600x900
//!   vertical library covers, wide hero banners, and Metascores.
//! Both results are cached on disk under `data/cache/repacks/` so startup is instant.

use crate::config::Paths;
use crate::util::{now_secs, percent_encode_segment};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

const FITGIRL_API: &str = "https://fitgirl-repacks.site/wp-json/wp/v2/posts";
const STEAM_SEARCH_API: &str = "https://store.steampowered.com/api/storesearch/";
const FEED_TTL_SECS: i64 = 1800; // 30 minutes

static RE_TAIL_SEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s*[–—-]\s+v?\d.*$").unwrap());
static RE_BRACKET_TAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s*\[[^\]]*\]\s*$").unwrap());
static RE_PAREN_EDITION: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\s*[\(\[](?:denuvoless|multi\d+|dlcs?|bonus|fitgirl|repack|build\s+\d+|v\d).*?$").unwrap()
});
static RE_PLUS_TAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+\+.*$").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepackGame {
    pub slug: String,
    pub raw_title: String,
    pub clean_title: String,
    pub page_url: String,
    pub date_gmt: String,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    pub steam_app_id: Option<u64>,
    pub metascore: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct CachedFeed {
    fetched_at: i64,
    items: Vec<RepackGame>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SteamMeta {
    pub app_id: u64,
    pub name: String,
    pub metascore: Option<String>,
    pub cover_url: String,
    pub hero_url: String,
}

#[derive(Deserialize)]
struct WpPost {
    #[serde(default)]
    slug: String,
    #[serde(default)]
    link: String,
    #[serde(default)]
    date_gmt: String,
    #[serde(default)]
    title: WpRendered,
    #[serde(default)]
    jetpack_featured_media_url: String,
}

#[derive(Deserialize, Default)]
struct WpRendered {
    #[serde(default)]
    rendered: String,
}

#[derive(Deserialize)]
struct SteamSearchResp {
    #[serde(default)]
    items: Vec<SteamSearchItem>,
}

#[derive(Deserialize)]
struct SteamSearchItem {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    metascore: String,
    #[serde(default)]
    tiny_image: String,
}

pub fn repacks_cache_dir(paths: &Paths) -> PathBuf {
    let d = paths.cache_dir().join("repacks");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn decode_html_entities(s: &str) -> String {
    s.replace("&#8211;", "–")
        .replace("&#8212;", "—")
        .replace("&#8217;", "’")
        .replace("&#8216;", "‘")
        .replace("&#8220;", "“")
        .replace("&#8221;", "”")
        .replace("&#038;", "&")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

pub fn is_excluded_post_title(title: &str) -> bool {
    let low = title.trim().to_ascii_lowercase();
    low == "upcoming repacks"
        || low.starts_with("updates digest")
        || low.ends_with("repack updated")
        || low.contains("do not ask")
}

/// Cleans a FitGirl post title down to a searchable game title (for UI & Steam lookup).
pub fn clean_repack_title(raw: &str) -> String {
    let mut s = decode_html_entities(raw).trim().to_string();
    s = RE_BRACKET_TAIL.replace_all(&s, "").to_string();
    if let Some((head, _)) = s.split_once(" – ") {
        s = head.trim().to_string();
    } else if let Some((head, _)) = s.split_once(" — ") {
        s = head.trim().to_string();
    } else if let Some((head, _)) = s.split_once(" - ") {
        s = head.trim().to_string();
    }
    s = RE_PLUS_TAIL.replace_all(&s, "").to_string();
    s = RE_TAIL_SEP.replace_all(&s, "").to_string();
    s = RE_PAREN_EDITION.replace_all(&s, "").to_string();
    s.trim().trim_end_matches(':').trim().to_string()
}

pub fn build_http_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent("PiraChest-rs/1.1.3 (Desktop)")
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(6))
        .build()
        .unwrap_or_else(|_| reqwest::blocking::Client::new())
}

pub fn load_steam_cache(paths: &Paths) -> HashMap<String, SteamMeta> {
    let path = repacks_cache_dir(paths).join("steam_meta.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_steam_cache(paths: &Paths, map: &HashMap<String, SteamMeta>) {
    let path = repacks_cache_dir(paths).join("steam_meta.json");
    let tmp = path.with_extension("json.tmp");
    if let Ok(bytes) = serde_json::to_vec(map) {
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn load_cached_feed(paths: &Paths, page: u32, search: &str) -> Option<Vec<RepackGame>> {
    let key = if search.trim().is_empty() {
        format!("fitgirl_p{page}.json")
    } else {
        format!("fitgirl_q_{:016x}_p{page}.json", crate::util::fnv1a64(search.trim().to_ascii_lowercase().as_bytes()))
    };
    let path = repacks_cache_dir(paths).join(key);
    let data: CachedFeed = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    if now_secs() - data.fetched_at <= FEED_TTL_SECS {
        Some(data.items)
    } else {
        None
    }
}

fn save_cached_feed(paths: &Paths, page: u32, search: &str, items: &[RepackGame]) {
    let key = if search.trim().is_empty() {
        format!("fitgirl_p{page}.json")
    } else {
        format!("fitgirl_q_{:016x}_p{page}.json", crate::util::fnv1a64(search.trim().to_ascii_lowercase().as_bytes()))
    };
    let path = repacks_cache_dir(paths).join(key);
    let tmp = path.with_extension("json.tmp");
    let payload = CachedFeed { fetched_at: now_secs(), items: items.to_vec() };
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Fetches latest (or searched) FitGirl repacks via the public WordPress JSON API.
pub fn fetch_fitgirl_feed(
    client: &reqwest::blocking::Client,
    paths: &Paths,
    page: u32,
    search: &str,
    force_refresh: bool,
) -> Result<Vec<RepackGame>, String> {
    if !force_refresh {
        if let Some(cached) = load_cached_feed(paths, page, search) {
            return Ok(cached);
        }
    }
    let mut url = format!(
        "{FITGIRL_API}?per_page=36&page={page}&_fields=slug,link,title,date_gmt,jetpack_featured_media_url"
    );
    if !search.trim().is_empty() {
        url.push_str("&search=");
        url.push_str(&percent_encode_segment(search.trim()));
    }
    let resp = client.get(&url).send().map_err(|e| format!("FitGirl API: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("FitGirl HTTP {}", resp.status()));
    }
    let posts: Vec<WpPost> = resp.json().map_err(|e| format!("FitGirl JSON: {e}"))?;
    let steam_cache = load_steam_cache(paths);
    let mut games = Vec::new();
    for p in posts {
        let raw_title = decode_html_entities(&p.title.rendered);
        if is_excluded_post_title(&raw_title) || raw_title.trim().is_empty() {
            continue;
        }
        let clean = clean_repack_title(&raw_title);
        if clean.is_empty() {
            continue;
        }
        let wp_img = (!p.jetpack_featured_media_url.trim().is_empty())
            .then(|| p.jetpack_featured_media_url.trim().to_string());
        let sm = steam_cache.get(&clean.to_ascii_lowercase());
        games.push(RepackGame {
            slug: p.slug,
            raw_title,
            clean_title: clean,
            page_url: p.link,
            date_gmt: p.date_gmt.chars().take(10).collect(),
            cover_url: sm.map(|m| m.cover_url.clone()).or(wp_img),
            hero_url: sm.map(|m| m.hero_url.clone()),
            steam_app_id: sm.map(|m| m.app_id),
            metascore: sm.and_then(|m| m.metascore.clone()),
            source: "FitGirl".to_string(),
        });
    }
    save_cached_feed(paths, page, search, &games);
    Ok(games)
}

/// Looks up Steam Store cover/hero artwork + Metascore for a game title.
pub fn lookup_steam_meta(
    client: &reqwest::blocking::Client,
    title: &str,
) -> Option<SteamMeta> {
    let q = title.trim();
    if q.is_empty() {
        return None;
    }
    let url = format!(
        "{STEAM_SEARCH_API}?term={}&l=english&cc=US",
        percent_encode_segment(q)
    );
    let resp = client.get(&url).timeout(Duration::from_secs(7)).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let parsed: SteamSearchResp = resp.json().ok()?;
    let item = parsed.items.into_iter().next()?;
    let id = item.id;
    let metascore = (!item.metascore.trim().is_empty()).then(|| item.metascore.trim().to_string());
    let cover_url = format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900.jpg");
    let hero_url = if item.tiny_image.contains("capsule_231x87") {
        format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg")
    } else {
        format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg")
    };
    Some(SteamMeta {
        app_id: id,
        name: item.name,
        metascore,
        cover_url,
        hero_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_fitgirl_titles_and_filters_meta_posts() {
        assert!(is_excluded_post_title("Upcoming Repacks"));
        assert!(is_excluded_post_title("Updates Digest for December 2026"));
        assert!(is_excluded_post_title("Battlefield: Hardline Repack Updated"));
        assert!(!is_excluded_post_title("Battlefield: Hardline &#8211; v1.4 (Denuvoless)"));

        assert_eq!(
            clean_repack_title("Battlefield: Hardline &#8211; v12.12.04.15P/1.4.0.11 (Denuvoless)"),
            "Battlefield: Hardline"
        );
        assert_eq!(
            clean_repack_title("Grand Theft Auto V + Online [FitGirl Repack]"),
            "Grand Theft Auto V"
        );
    }
}
