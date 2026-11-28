mod browser;
mod config;
mod hid;
mod tray;
mod watcher;
mod winapi;

use browser::LauncherProfile;
use config::Config;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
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
    /// Bumped whenever the config changes so the watcher re-applies.
    pub generation: AtomicU64,
}

impl AppState {
    /// Connected mice the Launcher has profiles for. Only these are ever switched.
    pub fn switchable(&self) -> Vec<hid::Device> {
        let launcher = self.launcher.lock().unwrap();
        self.devices.lock().unwrap().iter().filter(|d| launcher.contains_key(&d.key())).cloned().collect()
    }

    pub fn profile(&self, device: &str, slot: u8) -> Option<LauncherProfile> {
        self.launcher.lock().unwrap().get(device)?.iter().find(|p| p.index == slot).cloned()
    }
}

/// Over a receiver the HID product string names the receiver, not the mouse.
pub fn device_name(d: &hid::Device) -> String {
    if d.wired {
        format!("{} (cable)", d.product)
    } else {
        format!("Mouse {:04X} via {}", d.vpid & 0xFFFF, d.product)
    }
}

#[derive(Serialize)]
struct Source {
    browser: String,
    path: String,
}

#[derive(Serialize)]
struct DeviceView {
    key: String,
    name: String,
    connected: bool,
    wired: bool,
    active_slot: Option<u8>,
    dpi: Option<u16>,
    /// Empty when the Launcher has never seen this device.
    profiles: Vec<LauncherProfile>,
}

type CmdResult<T> = Result<T, String>;
fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn refresh_launcher(app: &AppHandle) -> anyhow::Result<Source> {
    let src = browser::load()?;
    *app.state::<AppState>().launcher.lock().unwrap() = src.devices;
    Ok(Source { browser: src.browser, path: src.path })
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
fn load_profiles(app: AppHandle) -> CmdResult<Source> {
    let src = refresh_launcher(&app).map_err(err)?;
    app.state::<AppState>().generation.fetch_add(1, Ordering::Relaxed);
    tray::refresh(&app);
    Ok(src)
}

/// All mice the Launcher knows plus any connected ones, with live slot/DPI where reachable.
#[tauri::command]
async fn get_devices(app: AppHandle) -> CmdResult<Vec<DeviceView>> {
    let connected = rediscover(&app);
    let state = app.state::<AppState>();
    let launcher = state.launcher.lock().unwrap().clone();
    let keys: BTreeSet<String> = launcher.keys().cloned().chain(connected.iter().map(|d| d.key())).collect();
    Ok(keys
        .into_iter()
        .map(|key| {
            let dev = connected.iter().find(|d| d.key() == key);
            let live = dev.and_then(|d| hid::state(d).ok());
            DeviceView {
                name: dev
                    .map(device_name)
                    .unwrap_or_else(|| format!("Mouse {:04X}", key.parse::<u32>().unwrap_or(0) & 0xFFFF)),
                connected: dev.is_some(),
                wired: dev.is_some_and(|d| d.wired),
                active_slot: live.as_ref().map(|s| s.active_slot),
                dpi: live.map(|s| s.dpi),
                profiles: launcher.get(&key).cloned().unwrap_or_default(),
                key,
            }
        })
        .collect())
}

#[tauri::command]
fn apply_slot(app: AppHandle, state: tauri::State<AppState>, device: String, slot: u8) -> CmdResult<()> {
    let find = || state.switchable().into_iter().find(|d| d.key() == device);
    let dev = match find() {
        Some(d) => d,
        None => {
            rediscover(&app);
            find().ok_or("That mouse isn't connected, or the Launcher has no profiles for it.")?
        }
    };
    hid::set_slot(&dev, slot).map_err(err)?;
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
                generation: AtomicU64::new(0),
            });
            tray::build(app.handle())?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                match refresh_launcher(&handle) {
                    Ok(src) => eprintln!(
                        "[launcher] {} devices from {}",
                        handle.state::<AppState>().launcher.lock().unwrap().len(),
                        src.browser
                    ),
                    Err(e) => eprintln!("[launcher] {e:#}"),
                }
                handle.state::<AppState>().generation.fetch_add(1, Ordering::Relaxed);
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
            get_devices,
            apply_slot,
            running_apps
        ])
        .run(tauri::generate_context!())
        .expect("error while running app");
}
