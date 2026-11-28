//! Keychron mouse onboard-profile control over HID.
//!
//! Protocol captured from launcher.keychron.com (vendor usage page 0xFFC1):
//!   short channel: output report 0xB5 (20 bytes) -> input report 0xB6
//!   long  channel: output report 0xB3 (63 bytes) -> input report 0xB4
//!   switch slot : B5  0e <slot> 03
//!   read active : B3  06 00   -> B4  06 <slot> 00 00 00 <dpi LE16> ...
//!   device info : B5  02 01   -> B6  02 04 00 <vid LE16> <pid LE16> ...

use anyhow::{anyhow, bail, Result};
use hidapi::{HidApi, HidDevice};
use std::time::{Duration, Instant};

pub const VID: u16 = 0x3434;
const USAGE_PAGE: u16 = 0xFFC1;
const SHORT: (u8, usize) = (0xB5, 20);
const LONG: (u8, usize) = (0xB3, 63);

#[derive(Debug, Clone, serde::Serialize)]
pub struct MouseState {
    /// Product ID of the receiver / interface we talk through.
    pub link_pid: u16,
    /// "VID<<16 | PID" of the mouse itself, as the Launcher keys profiles.
    pub mouse_vpid: Option<u32>,
    pub active_slot: u8,
    pub dpi: u16,
}

fn open() -> Result<(HidDevice, u16)> {
    let api = HidApi::new()?;
    let info = api
        .device_list()
        .find(|d| d.vendor_id() == VID && d.usage_page() == USAGE_PAGE)
        .ok_or_else(|| anyhow!("Keychron mouse not found"))?;
    let pid = info.product_id();
    Ok((info.open_device(&api)?, pid))
}

fn send(dev: &HidDevice, (report, len): (u8, usize), payload: &[u8]) -> Result<()> {
    let mut buf = vec![0u8; len + 1];
    buf[0] = report;
    buf[1..1 + payload.len()].copy_from_slice(payload);
    dev.write(&buf)?;
    Ok(())
}

fn read_reply(dev: &HidDevice, report: u8, cmd: u8) -> Result<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_millis(800);
    let mut buf = [0u8; 128];
    while Instant::now() < deadline {
        let n = dev.read_timeout(&mut buf, 100)?;
        if n >= 2 && buf[0] == report && buf[1] == cmd {
            return Ok(buf[1..n].to_vec());
        }
    }
    bail!("no reply from mouse (report {report:#x}, cmd {cmd:#x})")
}

fn read_state(dev: &HidDevice, link_pid: u16) -> Result<MouseState> {
    send(dev, SHORT, &[0x02, 0x01])?;
    let info = read_reply(dev, 0xB6, 0x02).ok();
    let mouse_vpid = info.filter(|r| r.len() >= 7).map(|r| {
        let vid = u16::from_le_bytes([r[3], r[4]]) as u32;
        let pid = u16::from_le_bytes([r[5], r[6]]) as u32;
        (vid << 16) | pid
    });

    send(dev, LONG, &[0x06, 0x00])?;
    let r = read_reply(dev, 0xB4, 0x06)?;
    if r.len() < 7 {
        bail!("short profile reply");
    }
    Ok(MouseState {
        link_pid,
        mouse_vpid,
        active_slot: r[1],
        dpi: u16::from_le_bytes([r[5], r[6]]),
    })
}

pub fn state() -> Result<MouseState> {
    let (dev, pid) = open()?;
    read_state(&dev, pid)
}

pub fn set_slot(slot: u8) -> Result<()> {
    let (dev, _) = open()?;
    send(&dev, SHORT, &[0x0E, slot, 0x03])
}

#[cfg(test)]
mod live_tests {
    // Run with: cargo test live_ -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_mouse_state() {
        println!("{:?}", super::state().expect("state"));
    }
}
