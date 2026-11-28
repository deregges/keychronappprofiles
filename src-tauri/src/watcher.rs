//! Background thread: polls the foreground app and switches each known mouse.

use crate::{hid, tray, winapi, AppState};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const POLL: Duration = Duration::from_millis(400);
const HOTPLUG_CHECK: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Status {
    pub foreground: Option<String>,
    /// Device key -> slot this app last applied.
    pub applied: BTreeMap<String, u8>,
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
        let mut last_sent: HashMap<String, u8> = HashMap::new();
        let mut retry_at: Option<Instant> = None;
        let mut paths = vec![];
        let mut next_hotplug = Instant::now();

        loop {
            thread::sleep(POLL);
            let state = app.state::<AppState>();

            // Re-identify mice when interfaces appear or disappear.
            let mut devices_changed = false;
            if Instant::now() >= next_hotplug {
                next_hotplug = Instant::now() + HOTPLUG_CHECK;
                let now = hid::interface_paths();
                if now != paths {
                    paths = now;
                    let found = crate::rediscover(&app);
                    eprintln!(
                        "[watcher] {} interface(s), mice: {:?}, switchable: {}",
                        paths.len(),
                        found.iter().map(crate::device_name).collect::<Vec<_>>(),
                        state.switchable().len()
                    );
                    devices_changed = true;
                }
            }

            let gen = state.generation.load(Ordering::Relaxed);
            let cfg = state.config.lock().unwrap().clone();
            if !cfg.enabled {
                last_exe.clear();
                continue;
            }
            // Some shell windows (taskbar, tray flyouts) can't be queried; leave profiles alone.
            let Some(fg) = winapi::foreground_app() else { continue };
            if fg.exe.eq_ignore_ascii_case(&own_exe) {
                continue; // don't react to our own settings window
            }

            let retry_due = retry_at.is_some_and(|t| Instant::now() >= t);
            if fg.exe == last_exe && gen == last_gen && !retry_due && !devices_changed {
                continue;
            }
            if gen != last_gen || devices_changed {
                last_sent.clear();
            }
            last_exe = fg.exe.clone();
            last_gen = gen;
            retry_at = None;

            let mut status = state.status.lock().unwrap().clone();
            status.foreground = Some(fg.exe.clone());
            status.error = None;
            let mut failed = false;
            for dev in state.switchable() {
                let key = dev.key();
                let Some(target) = cfg.target_for(&key, &fg.exe) else { continue };
                if last_sent.get(&key) == Some(&target) {
                    continue;
                }
                eprintln!("[watcher] {} -> {} slot {target}", fg.exe, crate::device_name(&dev));
                match hid::set_slot(&dev, target) {
                    Ok(()) => {
                        last_sent.insert(key.clone(), target);
                        status.applied.insert(key, target);
                    }
                    Err(e) => {
                        eprintln!("[watcher] switching {} failed: {e:#}", crate::device_name(&dev));
                        status.error = Some(format!("{}: {e}", crate::device_name(&dev)));
                        failed = true;
                    }
                }
            }
            if failed {
                retry_at = Some(Instant::now() + RETRY);
                paths.clear(); // re-identify on the next hot-plug check
            }

            let mut cur = state.status.lock().unwrap();
            if *cur != status {
                *cur = status.clone();
                drop(cur);
                tray::refresh(&app);
                let _ = app.emit("status", status);
            }
        }
    });
}
