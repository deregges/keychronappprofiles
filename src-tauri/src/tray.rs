//! Tray icon: menu, plus tooltip, a colored dot for the active profile and a
//! battery gauge along the left edge.

use crate::{show_main, AppState};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

pub struct TrayPause(pub CheckMenuItem<Wry>);

const TRAY_ID: &str = "main";
const APP_NAME: &str = "Keychron App Profiles";

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let enabled = app.state::<AppState>().config.lock().unwrap().enabled;
    let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "Pause switching", true, !enabled, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &pause, &PredefinedMenuItem::separator(app)?, &quit])?;
    app.manage(TrayPause(pause.clone()));

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().expect("icon"))
        .tooltip(APP_NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "open" => show_main(app),
            "pause" => {
                let paused = pause.is_checked().unwrap_or(false);
                crate::set_enabled(app, !paused);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn parse_hex(c: &str) -> Option<[u8; 3]> {
    let h = c.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

const WHITE: [u8; 3] = [255, 255, 255];
const TRACK: [u8; 3] = [55, 65, 81];

/// Gauge color: green, amber at 30% and below, red at 15% and below.
pub fn battery_color(pct: u8) -> [u8; 3] {
    match pct {
        0..=15 => [239, 68, 68],
        16..=30 => [245, 158, 11],
        _ => [34, 197, 94],
    }
}

fn put(px: &mut [u8], w: u32, x: u32, y: u32, c: [u8; 3]) {
    let i = ((y * w + x) * 4) as usize;
    px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
}

/// Draws onto RGBA pixels: a vertical battery gauge along the left edge (filled from the
/// bottom, white outline for contrast on any taskbar) and a profile dot bottom-right.
/// Sizes are relative, so it works for the 16 px tray size and the large source icon alike.
pub fn compose(px: &mut [u8], w: u32, h: u32, dot: Option<[u8; 3]>, battery: Option<u8>) {
    let (wf, hf) = (w as f32, h as f32);
    if let Some(pct) = battery {
        let line = (wf * 0.03).round().max(1.0) as u32;
        let x0 = (wf * 0.02).round() as u32;
        let x1 = (x0 + (wf * 0.22).round().max(3.0) as u32).min(w - 1);
        let (y0, y1) = ((hf * 0.08).round() as u32, (hf * 0.92).round() as u32);
        let inner = (y1 - y0).saturating_sub(2 * line);
        let filled = ((inner as f32) * pct.min(100) as f32 / 100.0).round() as u32;
        let fill_from = y1 - line - filled.max(if pct > 0 { 1 } else { 0 });
        for y in y0..y1 {
            for x in x0..x1 {
                let edge = x < x0 + line || x >= x1 - line || y < y0 + line || y >= y1 - line;
                let c = if edge { WHITE } else if y >= fill_from { battery_color(pct) } else { TRACK };
                put(px, w, x, y, c);
            }
        }
    }
    if let Some(rgb) = dot {
        let r = wf * 0.24;
        let ring = (wf * 0.06).max(1.0);
        let (cx, cy) = (wf - r - ring, hf - r - ring);
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                if d <= r {
                    put(px, w, x, y, rgb);
                } else if d <= r + ring {
                    put(px, w, x, y, WHITE);
                }
            }
        }
    }
}

fn icon(base: &Image<'_>, dot: Option<[u8; 3]>, battery: Option<u8>) -> Image<'static> {
    let mut px = base.rgba().to_vec();
    compose(&mut px, base.width(), base.height(), dot, battery);
    Image::new_owned(px, base.width(), base.height())
}

/// Tooltip: per switchable mouse its applied profile and battery level. Icon: the first
/// mouse's profile color as a dot and its battery as a gauge.
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let Some(base) = app.default_window_icon() else { return };
    let state = app.state::<AppState>();
    let paused = !state.config.lock().unwrap().enabled;
    let applied = state.status.lock().unwrap().applied.clone();
    let battery = state.battery.lock().unwrap().clone();
    let devices = state.switchable();

    let mut lines = vec![if paused { format!("{APP_NAME} (paused)") } else { APP_NAME.to_string() }];
    let (mut first_dot, mut first_battery) = (None, None);
    for (i, d) in devices.iter().enumerate() {
        let key = d.key();
        let profile = applied.get(&key).map(|&slot| {
            let p = state.profile(&key, slot);
            let name = p.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| format!("slot {}", slot + 1));
            (name, p.and_then(|p| parse_hex(&p.color)).unwrap_or([160, 160, 160]))
        });
        let pct = battery.get(&key).copied();
        if devices.len() > 1 {
            let mut parts = vec![];
            if let Some((name, _)) = &profile {
                parts.push(name.clone());
            }
            if let Some(p) = pct {
                parts.push(format!("{p}%"));
            }
            if !parts.is_empty() {
                lines.push(format!("Mouse {:04X}: {}", d.pid(), parts.join(" · ")));
            }
        } else {
            if let Some((name, _)) = &profile {
                lines.push(name.clone());
            }
            if let Some(p) = pct {
                lines.push(format!("Battery: {p}%"));
            }
        }
        if i == 0 {
            first_dot = profile.map(|(_, c)| c);
            first_battery = pct;
        }
    }
    // Windows truncates tray tooltips at 127 characters.
    let tip: String = lines.join("\n").chars().take(127).collect();
    let _ = tray.set_tooltip(Some(tip));

    let dot = if paused { Some([140, 140, 140]) } else { first_dot };
    let _ = tray.set_icon(Some(icon(base, dot, first_battery)));
}

#[cfg(test)]
mod tests {
    /// Writes sample tray icons to target/tray-preview/ for a visual check:
    /// cargo test --lib render_tray_previews -- --ignored
    #[test]
    #[ignore]
    fn render_tray_previews() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/tray-preview");
        std::fs::create_dir_all(&out).unwrap();
        for size in [32u32, 128] {
            let src = std::fs::read(format!("{}/icons/{}.png", env!("CARGO_MANIFEST_DIR"), if size == 32 { "32x32" } else { "128x128" })).unwrap();
            let decoder = png::Decoder::new(std::io::Cursor::new(src));
            let mut reader = decoder.read_info().unwrap();
            let mut base = vec![0; reader.output_buffer_size()];
            let info = reader.next_frame(&mut base).unwrap();
            assert_eq!(info.color_type, png::ColorType::Rgba);
            for (name, dot, batt) in [
                ("full", Some([0xF5, 0x42, 0x42]), Some(100)),
                ("66", Some([0x0D, 0x99, 0xFF]), Some(66)),
                ("25", Some([0xFA, 0x83, 0x28]), Some(25)),
                ("10", Some([0x0D, 0x99, 0xFF]), Some(10)),
                ("no-battery", Some([0x0D, 0x99, 0xFF]), None),
            ] {
                let mut px = base[..info.buffer_size()].to_vec();
                super::compose(&mut px, info.width, info.height, dot, batt);
                let (mut pw, mut ph) = (info.width, info.height);
                // The 32 px icon is also shown at 16 px (100 % scaling): simulate a 2x box downscale.
                if size == 32 {
                    let mut half = vec![0u8; (16 * 16 * 4) as usize];
                    for y in 0..16u32 {
                        for x in 0..16u32 {
                            for c in 0..4 {
                                let s = |dx: u32, dy: u32| px[(((y * 2 + dy) * 32 + x * 2 + dx) * 4 + c) as usize] as u32;
                                half[((y * 16 + x) * 4 + c) as usize] = ((s(0, 0) + s(1, 0) + s(0, 1) + s(1, 1)) / 4) as u8;
                            }
                        }
                    }
                    px = half;
                    (pw, ph) = (16, 16);
                }
                // Enlarged (nearest neighbour) so small sizes are easy to inspect.
                let k = 256 / pw;
                let (bw, bh) = (pw * k, ph * k);
                let info = png::OutputInfo { width: pw, height: ph, ..info };
                let mut big = vec![0u8; (bw * bh * 4) as usize];
                for y in 0..bh {
                    for x in 0..bw {
                        let s = (((y / k) * info.width + x / k) * 4) as usize;
                        let d = ((y * bw + x) * 4) as usize;
                        big[d..d + 4].copy_from_slice(&px[s..s + 4]);
                    }
                }
                let file = std::fs::File::create(out.join(format!("{size}-{name}.png"))).unwrap();
                let mut enc = png::Encoder::new(file, bw, bh);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&big).unwrap();
            }
        }
    }
}
