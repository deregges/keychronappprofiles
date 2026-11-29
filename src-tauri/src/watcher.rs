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
/// Attempts per foreground change; a refused switch (e.g. hidden slot) won't succeed on its own.
const MAX_RETRIES: u32 = 3;
/// How often the battery level is read for the tray (one small read per mouse).
const BATTERY_POLL: Duration = Duration::from_secs(60);

/// Reads every connected mouse's battery; updates the tray and window when a level changed.
fn poll_battery(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut changed = false;
    for dev in state.switchable() {
        if let Ok(s) = hid::state(&dev) {
            changed |= state.record_battery(&dev.key(), &s);
        }
    }
    if changed {
        tray::refresh(app);
        let _ = app.emit("battery", state.battery.lock().unwrap().clone());
    }
}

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
        let mut retries = 0u32;
        let mut paths = vec![];
        let mut next_hotplug = Instant::now();
        let mut next_battery = Instant::now();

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
                        found.iter().map(hid::Device::name).collect::<Vec<_>>(),
                        state.switchable().len()
                    );
                    devices_changed = true;
                }
            }

            // Battery for the tray, also while switching is paused. A newly connected mouse
            // gets read right away.
            if devices_changed || Instant::now() >= next_battery {
                next_battery = Instant::now() + BATTERY_POLL;
                poll_battery(&app);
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
            if !retry_due {
                retries = 0; // a new foreground app or config change gets fresh attempts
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
                eprintln!("[watcher] {} -> {} slot {target}", fg.exe, dev.name());
                match hid::set_slot(&dev, target, state.enabled_count(&key)) {
                    Ok(s) => {
                        state.record_battery(&key, &s);
                        last_sent.insert(key.clone(), target);
                        status.applied.insert(key, target);
                    }
                    Err(e) => {
                        eprintln!("[watcher] switching {} failed: {e:#}", dev.name());
                        status.error = Some(format!("{}: {e}", dev.name()));
                        status.applied.remove(&key); // don't claim a slot the mouse didn't take
                        failed = true;
                    }
                }
            }
            if failed && retries < MAX_RETRIES {
                retries += 1;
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
