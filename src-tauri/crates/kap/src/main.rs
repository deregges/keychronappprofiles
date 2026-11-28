//! kap: switch a Keychron mouse's onboard profile from the command line.
//! Talks to the mouse directly; doesn't use the Keychron Launcher's browser data
//! or the app's rules, so profiles are numbered slots.

use anyhow::{bail, Context, Result};
use keychron_hid::{self as hid, Device};
use std::process::ExitCode;

const USAGE: &str = "\
kap: switch Keychron mouse profiles

Usage:
  kap devices                     List connected Keychron mice
  kap profiles [-d DEVICE]        List a mouse's profile slots
  kap switch SLOT [-d DEVICE] [-n N]
                                  Switch a mouse to profile slot SLOT (1-based)

DEVICE is only needed with more than one mouse. It can be the number from
`kap devices`, the mouse's product ID (D06F), VID:PID (3434:D06F), or its key
(875876463).

Options:
  -d, --device DEVICE   Mouse to use
  -n, --enabled N       Profiles in use, as in the Keychron Launcher (up to the last
                        one not hidden; default 5). Sent with every switch; the mouse
                        refuses slots beyond it.
  -h, --help            Show this help
  -V, --version         Show the version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.is::<Usage>() => {
            eprintln!("{e}\nRun `kap --help` for usage.");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug)]
struct Usage(String);
impl std::fmt::Display for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "error: {}", self.0)
    }
}
impl std::error::Error for Usage {}

fn usage(msg: impl Into<String>) -> anyhow::Error {
    Usage(msg.into()).into()
}

fn run(args: &[String]) -> Result<()> {
    let mut positional = vec![];
    let mut device: Option<String> = None;
    let mut enabled: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("kap {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-d" | "--device" => device = Some(it.next().ok_or_else(|| usage("--device needs a value"))?.clone()),
            s if s.starts_with("--device=") => device = Some(s["--device=".len()..].to_string()),
            "-n" | "--enabled" => enabled = Some(it.next().ok_or_else(|| usage("--enabled needs a value"))?.clone()),
            s if s.starts_with("--enabled=") => enabled = Some(s["--enabled=".len()..].to_string()),
            s if s.starts_with('-') => return Err(usage(format!("unknown option {s}"))),
            _ => positional.push(a.as_str()),
        }
    }

    match positional.as_slice() {
        ["devices" | "list"] => devices(),
        ["profiles"] => profiles(device.as_deref()),
        ["switch", slot] => switch(slot, device.as_deref(), enabled.as_deref()),
        ["switch"] => Err(usage("switch needs a SLOT")),
        [] => {
            println!("{USAGE}");
            Ok(())
        }
        [cmd, ..] => Err(usage(format!("unknown command or extra arguments: {cmd}"))),
    }
}

fn discover() -> Result<Vec<Device>> {
    let found = hid::discover().context("couldn't access HID devices")?;
    if found.is_empty() {
        bail!("no Keychron mouse found (connect it by cable or receiver and wake it up)");
    }
    Ok(found)
}

fn pick(found: Vec<Device>, sel: Option<&str>) -> Result<Device> {
    let Some(sel) = sel else {
        if found.len() == 1 {
            return Ok(found.into_iter().next().unwrap());
        }
        return Err(usage(format!("{} mice connected; choose one with --device (see `kap devices`)", found.len())));
    };
    let s = sel.trim().to_ascii_lowercase();
    let by_index = s.parse::<usize>().ok().filter(|n| (1..=found.len()).contains(n)).map(|n| n - 1);
    let matches = |d: &Device| {
        let pid = format!("{:04x}", d.pid());
        s == pid || s == format!("{:04x}:{pid}", hid::VID) || s == d.key()
    };
    match by_index {
        Some(i) => Ok(found.into_iter().nth(i).unwrap()),
        None => found
            .into_iter()
            .find(matches)
            .ok_or_else(|| usage(format!("no connected mouse matches '{sel}' (see `kap devices`)"))),
    }
}

fn link(d: &Device) -> String {
    if d.wired { "cable".into() } else { format!("receiver ({})", d.product) }
}

fn battery(s: &hid::SlotState) -> String {
    s.battery.map(|b| format!("{b}%")).unwrap_or_else(|| "?".into())
}

fn devices() -> Result<()> {
    let found = discover()?;
    println!("{:>2}  {:<10} {:<10} {:<7} {:>6}  {:<9} {:>4}  LINK", "#", "DEVICE", "KEY", "ACTIVE", "DPI", "POLL", "BATT");
    for (i, d) in found.iter().enumerate() {
        let (active, dpi, poll, batt) = match hid::state(d) {
            Ok(s) => (format!("slot {}", s.active_slot + 1), s.dpi.to_string(), hid::polling_label(&s), battery(&s)),
            Err(_) => ("?".into(), "?".into(), "?".into(), "?".into()),
        };
        println!(
            "{:>2}  {:04X}:{:04X}  {:<10} {:<7} {:>6}  {:<9} {:>4}  {}",
            i + 1, hid::VID, d.pid(), d.key(), active, dpi, poll, batt, link(d)
        );
    }
    Ok(())
}

fn profiles(sel: Option<&str>) -> Result<()> {
    let d = pick(discover()?, sel)?;
    let state = hid::state(&d).context("couldn't read the active profile")?;
    println!("{:04X}:{:04X} via {}, battery {}", hid::VID, d.pid(), link(&d), battery(&state));
    for slot in 0..hid::ASSUMED_SLOTS {
        if slot == state.active_slot {
            println!("* slot {}  active, {} DPI, {}", slot + 1, state.dpi, hid::polling_label(&state));
        } else {
            println!("  slot {}", slot + 1);
        }
    }
    Ok(())
}

fn switch(slot: &str, sel: Option<&str>, enabled: Option<&str>) -> Result<()> {
    let max = hid::ASSUMED_SLOTS;
    let n: u8 = slot.parse().map_err(|_| usage(format!("SLOT must be a number from 1 to {max}")))?;
    if !(1..=max).contains(&n) {
        return Err(usage(format!("SLOT must be a number from 1 to {max}")));
    }
    let enabled: u8 = match enabled {
        None => max,
        Some(v) => v
            .parse()
            .ok()
            .filter(|e| (1..=max).contains(e))
            .ok_or_else(|| usage(format!("--enabled must be a number from 1 to {max}")))?,
    };
    if n > enabled {
        return Err(usage(format!("slot {n} is beyond --enabled {enabled}")));
    }
    let d = pick(discover()?, sel)?;
    let s = hid::set_slot(&d, n - 1, enabled)?;
    println!("{:04X}:{:04X} now on slot {n} ({} DPI, {})", hid::VID, d.pid(), s.dpi, hid::polling_label(&s));
    Ok(())
}
