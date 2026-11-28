//! Background thread: polls the foreground app and switches the mouse profile.

use crate::{hid, winapi, AppState};
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const POLL: Duration = Duration::from_millis(400);
const RETRY: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Status {
    pub foreground: Option<String>,
    pub applied_slot: Option<u8>,
    pub error: Option<String>,
}

pub fn spawn(app: AppHandle) {
    thread::spawn(move || {
        let own_exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let mut last_exe = String::new();
        let mut last_gen = u64::MAX;
        let mut last_sent: Option<u8> = None;
        let mut retry_at: Option<Instant> = None;

        loop {
            thread::sleep(POLL);
            let state = app.state::<AppState>();
            let gen = state.generation.load(Ordering::Relaxed);
            let cfg = state.config.lock().unwrap().clone();
            if !cfg.enabled {
                last_exe.clear();
                continue;
            }
            // Some shell windows (taskbar, tray flyouts) can't be queried; leave the profile alone.
            let Some(fg) = winapi::foreground_app() else { continue };
            if fg.exe.eq_ignore_ascii_case(&own_exe) {
                continue; // don't react to our own settings window
            }

            let retry_due = retry_at.is_some_and(|t| Instant::now() >= t);
            if fg.exe == last_exe && gen == last_gen && !retry_due {
                continue;
            }
            if gen != last_gen {
                last_sent = None;
            }
            last_exe = fg.exe.clone();
            last_gen = gen;
            retry_at = None;

            let mut status = state.status.lock().unwrap().clone();
            status.foreground = Some(fg.exe.clone());
            eprintln!("[watcher] foreground {} -> target {:?} (last sent {:?})", fg.exe, cfg.target_for(&fg.exe), last_sent);
            if let Some(target) = cfg.target_for(&fg.exe) {
                if last_sent != Some(target) {
                    match hid::set_slot(target) {
                        Ok(()) => {
                            last_sent = Some(target);
                            status.applied_slot = Some(target);
                            status.error = None;
                            crate::tray::show_slot(&app, Some(target));
                        }
                        Err(e) => {
                            eprintln!("[watcher] switching to slot {target} failed: {e:#}");
                            status.error = Some(e.to_string());
                            retry_at = Some(Instant::now() + RETRY);
                        }
                    }
                }
            }
            let mut cur = state.status.lock().unwrap();
            if *cur != status {
                *cur = status.clone();
                drop(cur);
                let _ = app.emit("status", status);
            }
        }
    });
}
