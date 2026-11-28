//! Reads the Keychron Launcher's profile list from Chromium-based browser storage
//! (localStorage of https://launcher.keychron.com). The browser keeps the LevelDB
//! locked while running, so the files are copied with shared read access first.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const ORIGIN: &str = "https://launcher.keychron.com";

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize)]
pub struct ProfileSource {
    pub browser: String,
    pub path: String,
    /// Device "VPID" (VID<<16|PID, decimal string) -> profiles.
    pub devices: BTreeMap<String, Vec<LauncherProfile>>,
}

fn candidate_roots() -> Vec<(String, PathBuf)> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    vec![
        ("Brave".into(), local.join(r"BraveSoftware\Brave-Browser\User Data")),
        ("Chrome".into(), local.join(r"Google\Chrome\User Data")),
        ("Edge".into(), local.join(r"Microsoft\Edge\User Data")),
    ]
}

/// All `Local Storage\leveldb` dirs, newest first.
fn leveldb_dirs() -> Vec<(String, PathBuf, SystemTime)> {
    let mut out = vec![];
    for (browser, root) in candidate_roots() {
        let Ok(entries) = fs::read_dir(&root) else { continue };
        for e in entries.flatten() {
            let dir = e.path().join(r"Local Storage\leveldb");
            if dir.is_dir() {
                let mtime = newest_mtime(&dir).unwrap_or(SystemTime::UNIX_EPOCH);
                let label = format!("{browser} ({})", e.file_name().to_string_lossy());
                out.push((label, dir, mtime));
            }
        }
    }
    out.sort_by(|a, b| b.2.cmp(&a.2));
    out
}

fn newest_mtime(dir: &Path) -> Option<SystemTime> {
    fs::read_dir(dir).ok()?.flatten().filter_map(|e| e.metadata().ok()?.modified().ok()).max()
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

fn read_profiles(dir: &Path) -> Result<Option<BTreeMap<String, Vec<LauncherProfile>>>> {
    let tmp = copy_db(dir)?;
    let mut opt = rusty_leveldb::Options::default();
    opt.create_if_missing = false;
    let mut db = rusty_leveldb::DB::open(tmp.path(), opt).map_err(|e| anyhow!("{e:?}"))?;
    let key = [b"_", ORIGIN.as_bytes(), b"\x00\x01profiles"].concat();
    let Some(raw) = db.get(&key) else { return Ok(None) };
    let text = decode_value(&raw).ok_or_else(|| anyhow!("unknown value encoding"))?;
    let mut devices: BTreeMap<String, Vec<LauncherProfile>> = serde_json::from_str(&text)?;
    // The Launcher allows blank names; show those the way it numbers them.
    for p in devices.values_mut().flatten() {
        if p.name.trim().is_empty() {
            p.name = format!("Profile {}", p.index + 1);
        }
    }
    Ok(Some(devices))
}

/// Finds the most recently used browser profile that has Keychron Launcher data.
pub fn load() -> Result<ProfileSource> {
    let mut errors = vec![];
    for (browser, dir, _) in leveldb_dirs() {
        match read_profiles(&dir) {
            Ok(Some(devices)) => {
                return Ok(ProfileSource { browser, path: dir.display().to_string(), devices })
            }
            Ok(None) => {}
            Err(e) => errors.push(format!("{browser}: {e}")),
        }
    }
    if errors.is_empty() {
        Err(anyhow!("No Keychron Launcher data found in Brave, Chrome or Edge. Open launcher.keychron.com once with the mouse connected."))
    } else {
        Err(anyhow!("No Keychron Launcher data found ({})", errors.join("; ")))
    }
}

#[cfg(test)]
mod live_tests {
    // Run with: cargo test live_ -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_browser_profiles() {
        let src = super::load().expect("load");
        println!("{} @ {}", src.browser, src.path);
        for (dev, ps) in &src.devices {
            println!("device {dev}: {:?}", ps.iter().map(|p| (p.index, &p.name, p.hidden)).collect::<Vec<_>>());
        }
    }
}
