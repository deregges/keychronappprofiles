//! Finds Chromium localStorage databases without knowing browser names.
//!
//! Every Chromium-based browser (and every custom `--user-data-dir`) has a
//! "user data" folder with a `Local State` file at its root and one folder per
//! browser profile containing `Local Storage\leveldb`. Opera keeps a single
//! profile directly in the user data folder. We look for that layout:
//!   1. under %LOCALAPPDATA% and %APPDATA% (a few levels deep, plus Store apps),
//!   2. in running browsers' `--user-data-dir` and next to portable executables,
//!   3. in folders the user added and locations remembered from earlier runs.

use std::collections::HashSet;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// Folder names never worth descending into while looking for user data folders.
const SKIP: &[&str] = &["temp", "cache", "caches", "crashpad", "crashdumps", "node_modules", ".git", "logs", "packages"];

#[derive(Debug, Clone)]
pub struct Location {
    /// e.g. "Brave · Default" or "Opera"
    pub label: String,
    /// The `Local Storage\leveldb` folder.
    pub dir: PathBuf,
    /// From a user-added folder or an earlier run: read even if the quick check finds nothing.
    pub trusted: bool,
}

fn is_user_data_dir(p: &Path) -> bool {
    p.join("Local State").is_file()
}

fn is_dir_no_link(p: &Path) -> bool {
    fs::symlink_metadata(p)
        .map(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
        .unwrap_or(false)
}

/// Collects user data folders under `root`, at most `depth` levels down.
fn scan(root: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if is_user_data_dir(root) {
        out.push(root.to_path_buf());
        return; // profiles live inside; nothing else to find below
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_lowercase();
        if SKIP.contains(&name.as_str()) || !is_dir_no_link(&p) {
            continue;
        }
        scan(&p, depth - 1, out);
    }
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_dir())
}

/// Default install locations of any Chromium derivative.
fn standard_user_data_dirs() -> Vec<PathBuf> {
    let mut out = vec![];
    // Browsers keep data at most at Vendor\Product\User Data, i.e. three levels down.
    if let Some(local) = env_dir("LOCALAPPDATA") {
        scan(&local, 3, &mut out);
        // Microsoft Store builds (e.g. Arc) keep data under Packages\<app>\LocalCache.
        if let Ok(pkgs) = fs::read_dir(local.join("Packages")) {
            for p in pkgs.flatten() {
                for sub in ["LocalCache\\Local", "LocalCache\\Roaming"] {
                    scan(&p.path().join(sub), 2, &mut out);
                }
            }
        }
    }
    if let Some(roaming) = env_dir("APPDATA") {
        scan(&roaming, 3, &mut out);
    }
    out
}

fn strip_quotes(s: &str) -> &str {
    s.trim().trim_matches('"')
}

/// User data folders of running browsers: explicit `--user-data-dir`, or
/// data stored next to a portable browser's executable.
fn running_user_data_dirs() -> Vec<PathBuf> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always).with_exe(UpdateKind::Always),
    );
    let mut out = vec![];
    let mut portable_roots = HashSet::new();
    for p in sys.processes().values() {
        let args: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        if args.iter().any(|a| a.starts_with("--type=")) {
            continue; // renderer/GPU/utility child; the browser process carries the flags
        }
        if let Some(dir) = args.iter().find_map(|a| a.strip_prefix("--user-data-dir=")) {
            let dir = PathBuf::from(strip_quotes(dir));
            if is_user_data_dir(&dir) {
                out.push(dir);
            }
        }
        // chrome_elf.dll ships next to every Chromium-based browser executable.
        if let Some(exe_dir) = p.exe().and_then(Path::parent) {
            if exe_dir.join("chrome_elf.dll").is_file() {
                portable_roots.insert(exe_dir.to_path_buf());
            }
        }
    }
    let program_files: Vec<PathBuf> =
        ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|v| env_dir(v)).collect();
    for exe_dir in portable_roots {
        // Regular installs keep data in %LOCALAPPDATA% (already scanned); look near portable ones.
        if program_files.iter().any(|pf| exe_dir.starts_with(pf)) {
            continue;
        }
        let root = exe_dir.ancestors().nth(2).unwrap_or(&exe_dir).to_path_buf();
        scan(&root, 3, &mut out);
    }
    out
}

/// Turns any folder the user picks (user data, browser profile or leveldb folder) into user data folders.
pub fn resolve_user_folder(p: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    if p.ends_with(r"Local Storage\leveldb") {
        if let Some(profile) = p.parent().and_then(Path::parent) {
            out.push(profile.parent().filter(|ud| is_user_data_dir(ud)).unwrap_or(profile).to_path_buf());
        }
        return out;
    }
    if p.join(r"Local Storage\leveldb").is_dir() && !is_user_data_dir(p) {
        // A single browser profile folder.
        out.push(p.parent().filter(|ud| is_user_data_dir(ud)).map(Path::to_path_buf).unwrap_or_else(|| p.to_path_buf()));
        return out;
    }
    scan(p, 3, &mut out);
    out
}

fn pretty_browser_name(user_data: &Path) -> String {
    let own = user_data.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let raw = if own.eq_ignore_ascii_case("User Data") {
        user_data.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or(own)
    } else {
        own
    };
    raw.trim_end_matches("-Browser").trim_end_matches(" Stable").trim().to_string()
}

/// Display names of browser profiles ("Default" -> "Person 1"), from Local State.
fn profile_names(user_data: &Path) -> serde_json::Value {
    fs::read_to_string(user_data.join("Local State"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.pointer("/profile/info_cache").cloned())
        .unwrap_or(serde_json::Value::Null)
}

/// All localStorage databases in one user data folder.
fn storage_dirs(user_data: &Path, trusted: bool, out: &mut Vec<Location>) {
    let browser = pretty_browser_name(user_data);
    let names = profile_names(user_data);
    let own = user_data.join(r"Local Storage\leveldb");
    if own.is_dir() {
        out.push(Location { label: browser.clone(), dir: own, trusted });
    }
    let Ok(entries) = fs::read_dir(user_data) else { return };
    for e in entries.flatten() {
        let dir = e.path().join(r"Local Storage\leveldb");
        if !dir.is_dir() {
            continue;
        }
        let folder = e.file_name().to_string_lossy().into_owned();
        let shown = names.get(&folder).and_then(|i| i.get("name")).and_then(|n| n.as_str()).unwrap_or(&folder);
        out.push(Location { label: format!("{browser} · {shown}"), dir, trusted });
    }
}

#[cfg(test)]
mod live_tests {
    #[test]
    #[ignore]
    fn live_locate_timing() {
        let t = std::time::Instant::now();
        let std_dirs = super::standard_user_data_dirs();
        println!("standard scan: {} user data dirs in {:?}", std_dirs.len(), t.elapsed());
        let t = std::time::Instant::now();
        let running = super::running_user_data_dirs();
        println!("running browsers: {:?} in {:?}", running, t.elapsed());
        let t = std::time::Instant::now();
        let c = super::candidates(&[], &[], true);
        println!("candidates: {} in {:?}", c.len(), t.elapsed());
        for loc in &c {
            let t = std::time::Instant::now();
            let size: u64 = std::fs::read_dir(&loc.dir).map(|it| it.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0);
            let hit = crate::browser::has_marker_pub(&loc.dir);
            println!("  {:>6} KB  marker={hit:<5} {:?}  {}", size / 1024, t.elapsed(), loc.label);
        }
    }
}

/// The localStorage databases inside one user-picked folder only.
pub fn locations_in(folder: &Path) -> Vec<Location> {
    let mut out = vec![];
    for ud in resolve_user_folder(folder) {
        storage_dirs(&ud, true, &mut out);
    }
    out
}

/// Every candidate localStorage database, de-duplicated. Without `full`, only the
/// remembered and user-added locations (fast; used right at startup).
pub fn candidates(user_folders: &[PathBuf], remembered: &[PathBuf], full: bool) -> Vec<Location> {
    let mut out = vec![];
    for dir in remembered.iter().filter(|d| d.is_dir()) {
        // Label it properly via its user data folder when we can.
        let ud = dir.parent().and_then(Path::parent).map(|profile| {
            profile.parent().filter(|ud| is_user_data_dir(ud)).unwrap_or(profile).to_path_buf()
        });
        match ud {
            Some(ud) => storage_dirs(&ud, true, &mut out),
            None => out.push(Location { label: dir.display().to_string(), dir: dir.clone(), trusted: true }),
        }
    }
    for f in user_folders {
        out.extend(locations_in(f));
    }
    if full {
        for ud in standard_user_data_dirs().into_iter().chain(running_user_data_dirs()) {
            storage_dirs(&ud, false, &mut out);
        }
    }

    // Trusted entries come first, so the first occurrence of a folder keeps its trust.
    let mut seen = HashSet::new();
    out.retain(|loc| seen.insert(fs::canonicalize(&loc.dir).unwrap_or(loc.dir.clone()).to_string_lossy().to_lowercase()));
    out
}
