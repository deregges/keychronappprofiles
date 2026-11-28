mod browser;
mod config;
mod hid;
mod tray;
mod watcher;
mod winapi;

use browser::LauncherProfile;
use config::Config;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WindowEvent};

pub struct AppState {
    pub config: Mutex<Config>,
    pub config_path: PathBuf,
    pub status: Mutex<watcher::Status>,
    /// Profiles of the connected mouse, as read from the Launcher's browser storage.
    pub profiles: Mutex<Vec<LauncherProfile>>,
    /// Bumped whenever the config changes so the watcher re-applies.
    pub generation: AtomicU64,
}

#[derive(Serialize)]
struct Profiles {
    browser: String,
    path: String,
    device: Option<String>,
    profiles: Vec<LauncherProfile>,
}

type CmdResult<T> = Result<T, String>;
fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Reads profiles from browser storage, picks the connected mouse's list and caches it.
fn refresh_profiles(app: &AppHandle) -> anyhow::Result<Profiles> {
    let src = browser::load()?;
    let vpid = hid::state().ok().and_then(|s| s.mouse_vpid).map(|v| v.to_string());
    let (device, profiles) = vpid
        .as_ref()
        .and_then(|k| src.devices.get(k).map(|p| (Some(k.clone()), p.clone())))
        .or_else(|| src.devices.iter().next().map(|(k, p)| (Some(k.clone()), p.clone())))
        .unwrap_or((None, vec![]));
    *app.state::<AppState>().profiles.lock().unwrap() = profiles.clone();
    Ok(Profiles { browser: src.browser, path: src.path, device, profiles })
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
    tray::show_slot(&app, state.status.lock().unwrap().applied_slot);
    Ok(())
}

#[tauri::command]
fn get_status(state: tauri::State<AppState>) -> watcher::Status {
    state.status.lock().unwrap().clone()
}

#[tauri::command]
fn load_profiles(app: AppHandle) -> CmdResult<Profiles> {
    let p = refresh_profiles(&app).map_err(err)?;
    tray::show_slot(&app, app.state::<AppState>().status.lock().unwrap().applied_slot);
    Ok(p)
}

#[tauri::command]
fn mouse_state() -> CmdResult<hid::MouseState> {
    hid::state().map_err(err)
}

#[tauri::command]
fn apply_slot(app: AppHandle, state: tauri::State<AppState>, slot: u8) -> CmdResult<()> {
    hid::set_slot(slot).map_err(err)?;
    let status = {
        let mut s = state.status.lock().unwrap();
        s.applied_slot = Some(slot);
        s.clone()
    };
    tray::show_slot(&app, Some(slot));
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
    tray::show_slot(app, state.status.lock().unwrap().applied_slot);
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
                profiles: Mutex::new(vec![]),
                generation: AtomicU64::new(0),
            });
            tray::build(app.handle())?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let _ = refresh_profiles(&handle);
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
            mouse_state,
            apply_slot,
            running_apps
        ])
        .run(tauri::generate_context!())
        .expect("error while running app");
}
