mod browser;
mod browser_locate;
mod config;
mod tray;
mod watcher;
mod winapi;

pub(crate) use keychron_hid as hid;

use browser::LauncherProfile;
use config::Config;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WindowEvent};

pub struct AppState {
    pub config: Mutex<Config>,
    pub config_path: PathBuf,
    pub status: Mutex<watcher::Status>,
    /// Launcher profiles per device key, read from browser storage.
    pub launcher: Mutex<BTreeMap<String, Vec<LauncherProfile>>>,
    /// Mice currently connected and identified over HID.
    pub devices: Mutex<Vec<hid::Device>>,
    /// Where the Launcher data came from in the last search.
    pub sources: Mutex<Sources>,
    /// Last battery reading per device key, for the tray.
    pub battery: Mutex<BTreeMap<String, u8>>,
    /// Bumped whenever the config changes so the watcher re-applies.
    pub generation: AtomicU64,
}

impl AppState {
    /// Connected mice that identified themselves over the profile protocol. The Launcher's
    /// data only supplies names; switching doesn't depend on finding it.
    pub fn switchable(&self) -> Vec<hid::Device> {
        self.devices.lock().unwrap().clone()
    }

    /// Remembers a mouse's battery level from any state read. True when it changed.
    pub fn record_battery(&self, device: &str, s: &hid::SlotState) -> bool {
        let Some(pct) = s.battery else { return false };
        self.battery.lock().unwrap().insert(device.to_string(), pct) != Some(pct)
    }

    /// How many profiles the mouse should treat as enabled, as the Launcher sends it with
    /// every switch: up to the last profile not hidden. Without Launcher data, all slots.
    pub fn enabled_count(&self, device: &str) -> u8 {
        self.launcher
            .lock()
            .unwrap()
            .get(device)
            .and_then(|ps| ps.iter().filter(|p| !p.hidden).map(|p| p.index + 1).max())
            .unwrap_or(hid::ASSUMED_SLOTS)
    }

    pub fn profile(&self, device: &str, slot: u8) -> Option<LauncherProfile> {
        self.launcher.lock().unwrap().get(device)?.iter().find(|p| p.index == slot).cloned()
    }

    fn locations_path(&self) -> PathBuf {
        self.config_path.with_file_name("launcher-locations.json")
    }

    /// Browser storage folders that had Launcher data before; read first next time.
    fn remembered(&self) -> Vec<PathBuf> {
        fs::read_to_string(self.locations_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<PathBuf>>(&s).ok())
            .unwrap_or_default()
    }
}

fn placeholder_profiles() -> Vec<LauncherProfile> {
    (0..hid::ASSUMED_SLOTS)
        .map(|i| LauncherProfile { name: format!("Slot {}", i + 1), index: i, color: String::new(), icon: String::new(), hidden: false })
        .collect()
}

#[derive(Serialize, Clone, Default)]
pub struct Sources {
    sources: Vec<browser::SourceInfo>,
    searched: usize,
}

#[derive(Serialize)]
struct DeviceView {
    key: String,
    name: String,
    connected: bool,
    wired: bool,
    active_slot: Option<u8>,
    dpi: Option<u16>,
    /// e.g. "8000 Hz"; the raw code if the rate isn't known.
    polling: Option<String>,
    battery: Option<u8>,
    profiles: Vec<LauncherProfile>,
    /// False when the Launcher's names weren't found and slots are shown as "Slot N".
    named: bool,
}

type CmdResult<T> = Result<T, String>;
fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Reads Launcher data from browser storage and remembers where it was found.
/// `full` searches the whole machine; otherwise only known locations are read.
fn refresh_launcher(app: &AppHandle, full: bool) -> Sources {
    let state = app.state::<AppState>();
    let folders: Vec<PathBuf> = state.config.lock().unwrap().browser_dirs.iter().map(PathBuf::from).collect();
    let remembered = state.remembered();
    let data = browser::load(&folders, &remembered, full);
    // Remember every location with data (the full search also re-learns moved ones).
    let mut found: Vec<PathBuf> = data.sources.iter().map(|s| PathBuf::from(&s.path)).collect();
    if !full {
        for r in remembered {
            if !found.contains(&r) {
                found.push(r);
            }
        }
    }
    if let Ok(json) = serde_json::to_string_pretty(&found) {
        let _ = fs::write(state.locations_path(), json);
    }
    let changed = {
        let mut cur = state.launcher.lock().unwrap();
        let changed = *cur != data.devices;
        *cur = data.devices;
        changed
    };
    let sources = Sources { sources: data.sources, searched: data.searched };
    *state.sources.lock().unwrap() = sources.clone();
    // Hidden profiles change how many slots the mouse accepts, so re-apply when this changed.
    if changed {
        state.generation.fetch_add(1, Ordering::Relaxed);
    }
    let _ = app.emit("launcher-changed", sources.clone());
    sources
}

#[tauri::command]
fn get_sources(state: tauri::State<AppState>) -> Sources {
    state.sources.lock().unwrap().clone()
}

pub(crate) fn rediscover(app: &AppHandle) -> Vec<hid::Device> {
    let found = hid::discover().unwrap_or_default();
    *app.state::<AppState>().devices.lock().unwrap() = found.clone();
    found
}

#[tauri::command]
fn get_config(state: tauri::State<AppState>) -> Config {
    state.config.lock().unwrap().clone()
}

#[tauri::command]
fn save_config(app: AppHandle, state: tauri::State<AppState>, config: Config) -> CmdResult<()> {
    config.save(&state.config_path).map_err(err)?;
    let enabled = config.enabled;
    *state.config.lock().unwrap() = config;
    state.generation.fetch_add(1, Ordering::Relaxed);
    if let Some(p) = app.try_state::<tray::TrayPause>() {
        let _ = p.0.set_checked(!enabled);
    }
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
fn get_status(state: tauri::State<AppState>) -> watcher::Status {
    state.status.lock().unwrap().clone()
}

#[tauri::command]
async fn load_profiles(app: AppHandle) -> Sources {
    let src = refresh_launcher(&app, true);
    tray::refresh(&app);
    src
}

/// Adds a browser folder picked by the user, if it holds Launcher data.
#[tauri::command]
async fn add_browser_dir(app: AppHandle, path: String) -> CmdResult<Config> {
    if !browser::folder_has_data(std::path::Path::new(&path)) {
        return Err("No Keychron Launcher data in that folder. Pick the browser's user data folder (the one with \"Local State\" in it), or a profile folder inside it.".into());
    }
    let state = app.state::<AppState>();
    let cfg = {
        let mut c = state.config.lock().unwrap();
        if !c.browser_dirs.iter().any(|d| d.eq_ignore_ascii_case(&path)) {
            c.browser_dirs.push(path);
        }
        c.clone()
    };
    cfg.save(&state.config_path).map_err(err)?;
    Ok(cfg)
}

#[tauri::command]
fn remove_browser_dir(app: AppHandle, path: String) -> CmdResult<Config> {
    let state = app.state::<AppState>();
    let cfg = {
        let mut c = state.config.lock().unwrap();
        c.browser_dirs.retain(|d| d != &path);
        c.clone()
    };
    cfg.save(&state.config_path).map_err(err)?;
    // Forget it as a remembered location too, or it would keep being read.
    let kept: Vec<PathBuf> = state.remembered().into_iter().filter(|p| !p.starts_with(&path)).collect();
    let _ = fs::write(state.locations_path(), serde_json::to_string_pretty(&kept).unwrap_or_default());
    Ok(cfg)
}

/// All mice the Launcher knows plus any connected ones, with live slot/DPI where reachable.
#[tauri::command]
async fn get_devices(app: AppHandle) -> CmdResult<Vec<DeviceView>> {
    let connected = rediscover(&app);
    let state = app.state::<AppState>();
    let launcher = state.launcher.lock().unwrap().clone();
    let keys: BTreeSet<String> = launcher.keys().cloned().chain(connected.iter().map(|d| d.key())).collect();
    let views: Vec<DeviceView> = keys
        .into_iter()
        .map(|key| {
            let dev = connected.iter().find(|d| d.key() == key);
            let live = dev.and_then(|d| hid::state(d).ok());
            if let Some(s) = &live {
                state.record_battery(&key, s);
            }
            let named = launcher.get(&key).is_some_and(|p| !p.is_empty());
            DeviceView {
                named,
                name: dev
                    .map(hid::Device::name)
                    .unwrap_or_else(|| format!("Mouse {:04X}", key.parse::<u32>().unwrap_or(0) & 0xFFFF)),
                connected: dev.is_some(),
                wired: dev.is_some_and(|d| d.wired),
                active_slot: live.as_ref().map(|s| s.active_slot),
                dpi: live.as_ref().map(|s| s.dpi),
                polling: live.as_ref().map(hid::polling_label),
                battery: live.as_ref().and_then(|s| s.battery),
                profiles: launcher.get(&key).filter(|p| !p.is_empty()).cloned().unwrap_or_else(placeholder_profiles),
                key,
            }
        })
        .collect();
    tray::refresh(&app);
    Ok(views)
}

#[derive(Serialize)]
struct LiveState {
    active_slot: u8,
    dpi: u16,
    polling: String,
    battery: Option<u8>,
}

/// Re-reads one connected mouse (after a switch, its DPI and polling rate change too).
#[tauri::command]
async fn get_device_state(app: AppHandle, state: tauri::State<'_, AppState>, device: String) -> CmdResult<LiveState> {
    let dev = state.switchable().into_iter().find(|d| d.key() == device).ok_or("That mouse isn't connected.")?;
    let s = hid::state(&dev).map_err(err)?;
    if state.record_battery(&device, &s) {
        tray::refresh(&app);
    }
    Ok(LiveState { active_slot: s.active_slot, dpi: s.dpi, polling: hid::polling_label(&s), battery: s.battery })
}

#[tauri::command]
fn apply_slot(app: AppHandle, state: tauri::State<AppState>, device: String, slot: u8) -> CmdResult<()> {
    let find = || state.switchable().into_iter().find(|d| d.key() == device);
    let dev = match find() {
        Some(d) => d,
        None => {
            rediscover(&app);
            find().ok_or("That mouse isn't connected.")?
        }
    };
    let s = hid::set_slot(&dev, slot, state.enabled_count(&device)).map_err(err)?;
    state.record_battery(&device, &s);
    let status = {
        let mut s = state.status.lock().unwrap();
        s.applied.insert(device, slot);
        s.clone()
    };
    tray::refresh(&app);
    let _ = app.emit("status", status);
    Ok(())
}

#[tauri::command]
fn running_apps() -> Vec<winapi::AppInfo> {
    winapi::running_apps()
}

pub(crate) fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub(crate) fn set_enabled(app: &AppHandle, enabled: bool) {
    let state = app.state::<AppState>();
    let cfg = {
        let mut c = state.config.lock().unwrap();
        c.enabled = enabled;
        c.clone()
    };
    let _ = cfg.save(&state.config_path);
    state.generation.fetch_add(1, Ordering::Relaxed);
    tray::refresh(app);
    let _ = app.emit("config-changed", cfg);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let config_path = app.path().app_config_dir()?.join("config.json");
            let config = Config::load(&config_path);
            app.manage(AppState {
                config: Mutex::new(config),
                config_path,
                status: Mutex::new(Default::default()),
                launcher: Mutex::new(BTreeMap::new()),
                devices: Mutex::new(vec![]),
                sources: Mutex::new(Sources::default()),
                battery: Mutex::new(BTreeMap::new()),
                generation: AtomicU64::new(0),
            });
            tray::build(app.handle())?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                // Known locations first so names show up immediately, then the full search.
                for full in [false, true] {
                    let t = std::time::Instant::now();
                    let src = refresh_launcher(&handle, full);
                    eprintln!(
                        "[launcher] full={full}: searched {} browser profiles in {:?}; found in: {:?}",
                        src.searched,
                        t.elapsed(),
                        src.sources.iter().map(|s| &s.label).collect::<Vec<_>>()
                    );
                    tray::refresh(&handle);
                }
            });
            watcher::spawn(app.handle().clone());
            if !std::env::args().any(|a| a == "--minimized") {
                show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the app running in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            get_status,
            load_profiles,
            get_sources,
            add_browser_dir,
            remove_browser_dir,
            get_devices,
            get_device_state,
            apply_slot,
            running_apps
        ])
        .run(tauri::generate_context!())
        .expect("error while running app");
}
