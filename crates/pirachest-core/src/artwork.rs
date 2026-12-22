//! Two-stage async-friendly disk artwork cache:
//! - URL-deduplicated `.raw` downloads under `data/cache/artwork/`
//! - Pre-resized `.nvrm` raw RGBA cache (12-byte header + RGBA bytes) for zero-decode warm loads
//! - Safe atomic writes and bounded download size

use crate::config::Paths;
use crate::util::fnv1a64;
use image::imageops::FilterType;
use std::path::{Path, PathBuf};
use std::time::Duration;

const NVRM_MAGIC: &[u8; 4] = b"NVRM";
const NVRM_HEADER_LEN: usize = 12;
const MAX_DOWNLOAD_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ArtworkPixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn artwork_dir(paths: &Paths) -> PathBuf {
    let d = paths.cache_dir().join("artwork");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn cache_key(url: &str, max_w: u32, max_h: u32) -> String {
    format!("{:016x}_{max_w}x{max_h}", fnv1a64(url.as_bytes()))
}

fn encode_nvrm(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(NVRM_HEADER_LEN + rgba.len());
    out.extend_from_slice(NVRM_MAGIC);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(rgba);
    out
}

fn decode_nvrm(bytes: &[u8]) -> Option<ArtworkPixels> {
    if bytes.len() < NVRM_HEADER_LEN || &bytes[0..4] != NVRM_MAGIC {
        return None;
    }
    let width = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let height = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if width == 0 || height == 0 || bytes.len() != NVRM_HEADER_LEN + expected {
        return None;
    }
    Some(ArtworkPixels {
        width,
        height,
        rgba: bytes[NVRM_HEADER_LEN..].to_vec(),
    })
}

fn write_atomic(path: &Path, data: &[u8]) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, data).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Fetches (or loads from warm `.nvrm` cache) and resizes an image URL to fit `max_w × max_h`.
pub fn fetch_artwork(
    client: &reqwest::blocking::Client,
    dir: &Path,
    url: &str,
    max_w: u32,
    max_h: u32,
) -> Option<ArtworkPixels> {
    let clean = url.trim();
    if clean.is_empty() || (!clean.starts_with("http://") && !clean.starts_with("https://")) {
        return None;
    }
    let hash = fnv1a64(clean.as_bytes());
    let nvrm_path = dir.join(format!("{hash:016x}_{max_w}x{max_h}.nvrm"));

    // 1. Warm pre-resized RGBA hit (zero CPU decode)
    if let Ok(bytes) = std::fs::read(&nvrm_path) {
        if let Some(px) = decode_nvrm(&bytes) {
            return Some(px);
        }
    }

    // 2. Deduplicated raw source hit or HTTP fetch
    let raw_path = dir.join(format!("{hash:016x}.raw"));
    let encoded = if let Ok(bytes) = std::fs::read(&raw_path) {
        bytes
    } else {
        let resp = client
            .get(clean)
            .timeout(Duration::from_secs(12))
            .send()
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body = resp.bytes().ok()?;
        if body.is_empty() || body.len() > MAX_DOWNLOAD_BYTES {
            return None;
        }
        write_atomic(&raw_path, &body);
        body.to_vec()
    };

    // 3. Decode, resize, save `.nvrm` atomically
    let img = image::load_from_memory(&encoded).ok()?;
    let resized = if img.width() > max_w || img.height() > max_h {
        img.resize(max_w, max_h, FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    let raw = rgba.into_raw();
    write_atomic(&nvrm_path, &encode_nvrm(width, height, &raw));
    Some(ArtworkPixels { width, height, rgba: raw })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvrm_roundtrip() {
        let px = vec![1u8, 2, 3, 255, 4, 5, 6, 255];
        let enc = encode_nvrm(2, 1, &px);
        let dec = decode_nvrm(&enc).expect("valid nvrm");
        assert_eq!(dec.width, 2);
        assert_eq!(dec.height, 1);
        assert_eq!(dec.rgba, px);
    }
}
