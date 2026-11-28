//! Keychron mouse onboard-profile control over HID.
//!
//! Protocol captured from launcher.keychron.com (vendor usage page 0xFFC1):
//!   short channel: output report 0xB5 (20 bytes) -> input report 0xB6
//!   long  channel: output report 0xB3 (63 bytes) -> input report 0xB4
//!   switch slot : B5  0e <slot> <enabled>   enabled = profiles visible in the Launcher;
//!                 the mouse ignores a switch to a slot >= enabled
//!   read active : B3  06 00   -> B4  06 <slot> 00 00 00 <dpi LE16 ×5> .. .. .. .. <battery %> ... [43]=<rate code>
//!   set polling : B5  41 00 00 <rate code> 01 02 03 04 05 01   (seen in Launcher traffic; not sent here)
//!   device info : B5  02 01   -> B6  02 04 00 <vid LE16> <pid LE16> ...
//!
//! Every matching interface is asked for its device info first. Commands only
//! go to devices identified that way, so other Keychron hardware is never sent
//! bytes meant for a mouse.

use anyhow::{anyhow, bail, Result};
use hidapi::{HidApi, HidDevice};
use serde::Serialize;
use std::ffi::CString;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const VID: u16 = 0x3434;
const USAGE_PAGE: u16 = 0xFFC1;
/// Onboard slots per mouse. The protocol has no known query for this; every mouse
/// seen in Launcher data so far has 5.
pub const ASSUMED_SLOTS: u8 = 5;
const SHORT: (u8, usize) = (0xB5, 20);
const LONG: (u8, usize) = (0xB3, 63);

/// One HidApi for the whole process; also serializes all HID traffic.
static API: Mutex<Option<HidApi>> = Mutex::new(None);

fn with_api<T>(f: impl FnOnce(&mut HidApi) -> Result<T>) -> Result<T> {
    let mut guard = API.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(HidApi::new()?);
    }
    f(guard.as_mut().unwrap())
}

/// A mouse reachable through one HID interface (its receiver or its cable).
#[derive(Debug, Clone, Serialize)]
pub struct Device {
    /// `VID<<16 | PID` of the mouse itself, the key the Launcher stores profiles under.
    pub vpid: u32,
    /// Product ID of the interface we talk through (receiver or mouse).
    pub link_pid: u16,
    /// True when connected by cable (the interface is the mouse itself).
    pub wired: bool,
    pub product: String,
    #[serde(skip)]
    path: CString,
}

impl Device {
    /// The Launcher's key for this mouse: `VID<<16 | PID` in decimal.
    pub fn key(&self) -> String {
        self.vpid.to_string()
    }

    /// The mouse's own product ID (not the receiver's).
    pub fn pid(&self) -> u16 {
        (self.vpid & 0xFFFF) as u16
    }

    /// Over a receiver the HID product string names the receiver, not the mouse.
    pub fn name(&self) -> String {
        if self.wired {
            format!("{} (cable)", self.product)
        } else {
            format!("Mouse {:04X} via {}", self.pid(), self.product)
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SlotState {
    pub active_slot: u8,
    pub dpi: u16,
    /// Raw polling-rate code of the active profile.
    pub polling_code: u8,
    /// Polling rate in Hz, when the code is known.
    pub polling_hz: Option<u32>,
    /// Battery charge in percent (for the whole mouse, not the profile).
    pub battery: Option<u8>,
}

/// Positions in the profile reply, counting from the command byte.
const BATTERY_AT: usize = 19;
const POLLING_AT: usize = 43;

/// Polling-rate codes, all confirmed against the Launcher (there is no 250 Hz code).
pub fn polling_hz(code: u8) -> Option<u32> {
    match code {
        0x00 => Some(125),
        0x01 => Some(500),
        0x02 => Some(1000),
        0x03 => Some(2000),
        0x04 => Some(4000),
        0x05 => Some(8000),
        _ => None,
    }
}

/// "8000 Hz", or the raw code when it isn't known yet.
pub fn polling_label(s: &SlotState) -> String {
    match s.polling_hz {
        Some(hz) => format!("{hz} Hz"),
        None => format!("code {:#04x}", s.polling_code),
    }
}

fn send(dev: &HidDevice, (report, len): (u8, usize), payload: &[u8]) -> Result<()> {
    let mut buf = vec![0u8; len + 1];
    buf[0] = report;
    buf[1..1 + payload.len()].copy_from_slice(payload);
    dev.write(&buf)?;
    Ok(())
}

fn read_reply(dev: &HidDevice, report: u8, cmd: u8, timeout: Duration) -> Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 128];
    while Instant::now() < deadline {
        let n = dev.read_timeout(&mut buf, 50)?;
        if n >= 2 && buf[0] == report && buf[1] == cmd {
            return Ok(buf[1..n].to_vec());
        }
    }
    bail!("no reply (report {report:#x}, cmd {cmd:#x})")
}

/// Asks an interface which mouse is behind it.
fn identify(dev: &HidDevice) -> Result<u32> {
    send(dev, SHORT, &[0x02, 0x01])?;
    let r = read_reply(dev, 0xB6, 0x02, Duration::from_millis(500))?;
    if r.len() < 7 || r[1] != 0x04 {
        bail!("unexpected device info reply");
    }
    let vid = u16::from_le_bytes([r[3], r[4]]);
    let pid = u16::from_le_bytes([r[5], r[6]]);
    if vid != VID {
        bail!("device info names vendor {vid:#06x}");
    }
    Ok(((vid as u32) << 16) | pid as u32)
}

/// Finds every Keychron mouse that answers the device-info query.
/// A mouse reachable twice (cable and receiver) is listed once, preferring the cable.
pub fn discover() -> Result<Vec<Device>> {
    with_api(|api| {
        api.refresh_devices()?;
        let mut found: Vec<Device> = vec![];
        let infos: Vec<_> = api
            .device_list()
            .filter(|d| d.vendor_id() == VID && d.usage_page() == USAGE_PAGE)
            .cloned()
            .collect();
        for info in infos {
            let Ok(dev) = api.open_path(info.path()) else { continue };
            let Ok(vpid) = identify(&dev) else { continue };
            let wired = (vpid & 0xFFFF) as u16 == info.product_id();
            let device = Device {
                vpid,
                link_pid: info.product_id(),
                wired,
                product: info.product_string().unwrap_or("Keychron mouse").trim().to_string(),
                path: info.path().to_owned(),
            };
            match found.iter_mut().find(|d| d.vpid == vpid) {
                Some(existing) if wired && !existing.wired => *existing = device,
                Some(_) => {}
                None => found.push(device),
            }
        }
        Ok(found)
    })
}

/// Paths of all candidate interfaces. Cheap (no device I/O); used to notice plug/unplug.
pub fn interface_paths() -> Vec<CString> {
    with_api(|api| {
        api.refresh_devices()?;
        let mut v: Vec<CString> = api
            .device_list()
            .filter(|d| d.vendor_id() == VID && d.usage_page() == USAGE_PAGE)
            .map(|d| d.path().to_owned())
            .collect();
        v.sort();
        Ok(v)
    })
    .unwrap_or_default()
}

fn open(api: &HidApi, d: &Device) -> Result<HidDevice> {
    api.open_path(&d.path).map_err(|e| anyhow!("{} not reachable: {e}", d.product))
}

pub fn state(d: &Device) -> Result<SlotState> {
    with_api(|api| {
        let dev = open(api, d)?;
        send(&dev, LONG, &[0x06, 0x00])?;
        let r = read_reply(&dev, 0xB4, 0x06, Duration::from_millis(800))?;
        if r.len() <= POLLING_AT {
            bail!("short profile reply");
        }
        let polling_code = r[POLLING_AT];
        Ok(SlotState {
            active_slot: r[1],
            dpi: u16::from_le_bytes([r[5], r[6]]),
            polling_code,
            polling_hz: polling_hz(polling_code),
            // Confirmed against the Launcher (66%); anything above 100 isn't a percentage.
            battery: Some(r[BATTERY_AT]).filter(|&b| b <= 100),
        })
    })
}

/// Switches to `slot` (0-based) and reads it back.
///
/// `enabled` is how many profiles are in use, as the Launcher counts them (up to the last
/// one not hidden). The mouse silently stays put when `slot >= enabled`, so a wrong count
/// would make switches fail without any error; reading back turns that into one.
pub fn set_slot(d: &Device, slot: u8, enabled: u8) -> Result<SlotState> {
    if slot >= enabled {
        bail!("slot {} is beyond the {enabled} profile(s) enabled in the Keychron Launcher", slot + 1);
    }
    with_api(|api| {
        let dev = open(api, d)?;
        send(&dev, SHORT, &[0x0E, slot, enabled])
    })?;
    // The switch shows up in the very next read; allow a little longer for a busy mouse.
    let deadline = Instant::now() + Duration::from_millis(600);
    loop {
        let s = state(d)?;
        if s.active_slot == slot {
            return Ok(s);
        }
        if Instant::now() >= deadline {
            bail!("the mouse stayed on slot {} instead of switching to slot {}", s.active_slot + 1, slot + 1);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod live_tests {
    // Run with: cargo test live_ -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_mouse_state() {
        for d in super::discover().expect("discover") {
            println!("{d:?} -> {:?}", super::state(&d));
        }
    }
}
