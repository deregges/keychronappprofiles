//! Tray icon: menu, plus tooltip and a colored dot showing the active profile.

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

/// Base icon with a filled circle (and a light ring for contrast) in the bottom-right corner.
fn icon_with_dot(base: &Image<'_>, rgb: [u8; 3]) -> Image<'static> {
    let (w, h) = (base.width(), base.height());
    let mut px = base.rgba().to_vec();
    let r = w as f32 * 0.24;
    let ring = (w as f32 * 0.06).max(1.0);
    let (cx, cy) = (w as f32 - r - ring, h as f32 - r - ring);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let color = if d <= r {
                [rgb[0], rgb[1], rgb[2]]
            } else if d <= r + ring {
                [255, 255, 255]
            } else {
                continue;
            };
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
    Image::new_owned(px, w, h)
}

/// Shows each switchable mouse's applied profile in the tooltip (one line per mouse)
/// and the first mouse's profile color as a dot on the icon.
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let Some(base) = app.default_window_icon() else { return };
    let state = app.state::<AppState>();
    let paused = !state.config.lock().unwrap().enabled;
    let applied = state.status.lock().unwrap().applied.clone();
    let devices = state.switchable();

    let mut lines = vec![if paused { format!("{APP_NAME} (paused)") } else { APP_NAME.to_string() }];
    let mut first_color = None;
    for (i, d) in devices.iter().enumerate() {
        let Some(&slot) = applied.get(&d.key()) else { continue };
        let profile = state.profile(&d.key(), slot);
        let name = profile.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| format!("slot {}", slot + 1));
        lines.push(if devices.len() > 1 { format!("Mouse {:04X}: {name}", d.vpid & 0xFFFF) } else { name });
        if i == 0 {
            first_color = Some(profile.and_then(|p| parse_hex(&p.color)).unwrap_or([160, 160, 160]));
        }
    }
    // Windows truncates tray tooltips at 127 characters.
    let tip: String = lines.join("\n").chars().take(127).collect();
    let _ = tray.set_tooltip(Some(tip));

    let icon = match (paused, first_color) {
        (true, _) => icon_with_dot(base, [140, 140, 140]),
        (false, Some(rgb)) => icon_with_dot(base, rgb),
        (false, None) => base.clone().to_owned(),
    };
    let _ = tray.set_icon(Some(icon));
}
