//! Reads the Keychron Launcher's profile list from Chromium-based browser storage
//! (localStorage of https://launcher.keychron.com). Where to look is decided by
//! [`crate::browser_locate`]. Browsers keep the LevelDB locked while running, so
//! matching databases are copied with shared read access before opening.

use crate::browser_locate::{self, Location};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const ORIGIN: &str = "https://launcher.keychron.com";
/// Cheap check before copying a database: the origin appears in its key prefix.
const MARKER: &[u8] = b"launcher.keychron";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LauncherProfile {
    pub name: String,
    pub index: u8,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub hidden: bool,
}

pub type DeviceProfiles = BTreeMap<String, Vec<LauncherProfile>>;

#[derive(Debug, Clone, Serialize, Default)]
pub struct SourceInfo {
    pub label: String,
    pub path: String,
    /// Device keys this source supplied after merging.
    pub devices: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct LauncherData {
    /// Device key ("VID<<16|PID" in decimal) -> profiles, merged across sources.
    pub devices: DeviceProfiles,
    pub sources: Vec<SourceInfo>,
    /// Number of browser profiles looked at.
    pub searched: usize,
}

fn newest_mtime(dir: &Path) -> SystemTime {
    fs::read_dir(dir)
        .ok()
        .and_then(|it| it.flatten().filter_map(|e| e.metadata().ok()?.modified().ok()).max())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn has_marker(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else { return false };
    entries.flatten().any(|e| {
        let p = e.path();
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        (ext == "log" || ext == "ldb")
            && fs::read(&p).is_ok_and(|bytes| bytes.windows(MARKER.len()).any(|w| w == MARKER))
    })
}

#[cfg(test)]
pub fn has_marker_pub(dir: &Path) -> bool {
    has_marker(dir)
}

fn copy_db(src: &Path) -> Result<tempfile::TempDir> {
    let tmp = tempfile::tempdir()?;
    for e in fs::read_dir(src)?.flatten() {
        let name = e.file_name();
        if name == "LOCK" || !e.path().is_file() {
            continue;
        }
        // std opens with FILE_SHARE_READ|WRITE|DELETE on Windows, so this works while the browser runs.
        let mut from = fs::File::open(e.path())?;
        let mut to = fs::File::create(tmp.path().join(&name))?;
        std::io::copy(&mut from, &mut to)?;
    }
    Ok(tmp)
}

fn decode_value(v: &[u8]) -> Option<String> {
    match v.split_first()? {
        // Chromium localStorage: 0x00 = UTF-16LE, 0x01 = Latin-1
        (0, rest) => {
            let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16(&units).ok()
        }
        (1, rest) => Some(rest.iter().map(|&b| b as char).collect()),
        _ => None,
    }
}

fn read_profiles(dir: &Path) -> Result<Option<DeviceProfiles>> {
    let tmp = copy_db(dir)?;
    let mut opt = rusty_leveldb::Options::default();
    opt.create_if_missing = false;
    let mut db = rusty_leveldb::DB::open(tmp.path(), opt).map_err(|e| anyhow!("{e:?}"))?;
    let key = [b"_", ORIGIN.as_bytes(), b"\x00\x01profiles"].concat();
    let Some(raw) = db.get(&key) else { return Ok(None) };
    let text = decode_value(&raw).ok_or_else(|| anyhow!("unknown value encoding"))?;
    let mut devices: DeviceProfiles = serde_json::from_str(&text)?;
    // The Launcher allows blank names; show those the way it numbers them.
    for p in devices.values_mut().flatten() {
        if p.name.trim().is_empty() {
            p.name = format!("Profile {}", p.index + 1);
        }
    }
    Ok(Some(devices))
}

/// Does this folder (anything a user might pick) contain Launcher data?
pub fn folder_has_data(folder: &Path) -> bool {
    !read_all(browser_locate::locations_in(folder)).devices.is_empty()
}

/// Reads Launcher data and merges it. `full` searches the whole machine; otherwise only
/// the user-added and remembered locations are read.
pub fn load(user_folders: &[PathBuf], remembered: &[PathBuf], full: bool) -> LauncherData {
    read_all(browser_locate::candidates(user_folders, remembered, full))
}

fn read_all(candidates: Vec<Location>) -> LauncherData {
    let searched = candidates.len();

    let mut found: Vec<(Location, SystemTime, DeviceProfiles)> = vec![];
    for loc in candidates {
        if !loc.trusted && !has_marker(&loc.dir) {
            continue;
        }
        if let Ok(Some(devices)) = read_profiles(&loc.dir) {
            let mtime = newest_mtime(&loc.dir);
            found.push((loc, mtime, devices));
        }
    }
    // Newest source first: for each device, the browser the Launcher was used in last wins.
    found.sort_by(|a, b| b.1.cmp(&a.1));

    let mut data = LauncherData { searched, ..Default::default() };
    for (loc, _, devices) in found {
        let mut supplied = vec![];
        for (key, profiles) in devices {
            if !data.devices.contains_key(&key) {
                data.devices.insert(key.clone(), profiles);
                supplied.push(key);
            }
        }
        data.sources.push(SourceInfo { label: loc.label, path: loc.dir.display().to_string(), devices: supplied });
    }
    data
}

#[cfg(test)]
mod live_tests {
    // Run with: cargo test live_ -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_browser_profiles() {
        let t = std::time::Instant::now();
        let data = super::load(&[], &[], true);
        println!("searched {} browser profiles in {:?}", data.searched, t.elapsed());
        for s in &data.sources {
            println!("source {} @ {} -> {:?}", s.label, s.path, s.devices);
        }
        for (dev, ps) in &data.devices {
            println!("device {dev}: {:?}", ps.iter().map(|p| (p.index, &p.name, p.hidden)).collect::<Vec<_>>());
        }
    }
}
