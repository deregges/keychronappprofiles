# Keychron App Profiles

A Windows tray app that switches your Keychron mouse's **onboard profile** based on the
foreground application. In-game: profile "cyberpunk2077". Back on the desktop: "main".

- Profile names and colors are read from the **Keychron Launcher's browser storage**, in any
  Chromium-based browser (see below). Rename or recolor them in the Launcher; this app picks
  the changes up on *Reload*. If they can't be found, slots show as "Slot 1–5" and switching
  still works.
- Attach apps to profiles in the UI; pick from running apps or browse for an `.exe`.
- Choose what happens for all other apps (a fallback profile, or leave unchanged).
- **Per device**, like the Launcher: each mouse has its own profiles, rules and fallback.
  With more than one mouse a switcher appears at the top. A mouse without settings here is
  left alone.
- Lives in the tray; closing the window keeps it running. *Pause switching* is in the tray menu.
- Run-at-startup toggle (starts minimized to tray) and auto-update from GitHub Releases.

## How it talks to the mouse

Captured from `launcher.keychron.com` (WebHID). Vendor interface on usage page `0xFFC1`:

| Purpose            | Out report | Payload          | Reply                                   |
|--------------------|-----------:|------------------|-----------------------------------------|
| Switch profile     | `0xB5`     | `0e <slot> <enabled>` | (`0xB6 e4 00 0e` ack)              |
| Read active profile| `0xB3`     | `06 00`          | `0xB4 06 <slot> 00 00 00 <dpi LE16 ×5> …`, battery % at byte 19, polling-rate code at byte 43 |
| Set polling rate   | `0xB5`     | `41 00 00 <code> 01 02 03 04 05 01` | (Launcher only; not sent by this app) |
| Device info        | `0xB5`     | `02 01`          | `0xB6 02 04 00 <vid LE16> <pid LE16> …` |

`<enabled>` is how many profiles are in use as the Launcher counts them (up to the last one
not hidden). The mouse silently ignores a switch to a slot at or beyond it, so the app sends
the Launcher's count (5 when it can't find the Launcher data) and reads every switch back.

Polling-rate codes are per profile: `00` 125 Hz, `01` 500 Hz, `02` 1000 Hz, `03` 2000 Hz,
`04` 4000 Hz, `05` 8000 Hz (all confirmed; there is no 250 Hz code). Other codes are shown raw. The battery
byte is the whole mouse's charge in percent (checked against the Launcher).
Short reports (`0xB5`) are 20 bytes, long reports (`0xB3`) 63 bytes. Tested via the
`3434:D028` receiver with a mouse reporting as `3434:D06F`.

**Which mouse gets the command.** Every Keychron interface on that usage page is first asked
for its device info. The reply names the mouse behind it (`VID<<16 | PID`, e.g. `875876463`
for `3434:D06F`), which is also the key the Launcher stores profiles under. Commands only go
to interfaces that answered that query, so other Keychron hardware never receives them. A
mouse reachable by cable and receiver at once is switched once, through the cable.

## Where profile names come from

The Launcher keeps them in `localStorage` of `https://launcher.keychron.com`, key `profiles`:
a JSON map from device key to that mouse's profile list. The app finds that database
without a list of browser names:

1. Any folder with a `Local State` file is a Chromium "user data" folder; its profile
   folders (`Default`, `Profile 1`, …, or the folder itself for Opera) hold
   `Local Storage\leveldb`. These are searched under `%LOCALAPPDATA%` and `%APPDATA%`
   (three levels deep) and in Microsoft Store apps' `LocalCache`.
2. Running browsers: `--user-data-dir=` from their command line, and folders near portable
   browsers (detected by `chrome_elf.dll` next to the executable).
3. Folders added under *Browser folders…*, and locations where data was found before
   (`launcher-locations.json` next to `config.json`).

Databases are only copied and opened if their files contain `launcher.keychron`. When the
Launcher was used in several browsers, each mouse's list comes from the most recently
written one. Startup reads the remembered locations first (milliseconds), then runs the full
search (about 2 s) in the background.

## Command line

`kap.exe` (attached to each GitHub Release) switches profiles by hand. It talks to the mouse
directly and doesn't use the browser data or the app's rules, so profiles are numbered slots.

```powershell
kap devices                    # connected mice: active slot, DPI, polling rate, battery, link
kap profiles [-d DEVICE]       # slots of one mouse, active one marked
kap switch 2 [-d DEVICE] [-n N]  # switch to slot 2 and read it back
```

`-n` is the number of profiles in use in the Launcher (up to the last one not hidden, default
5); the mouse refuses slots beyond it.

`-d` is only needed with more than one mouse: the number from `kap devices`, the product ID
(`D06F`), `3434:D06F`, or the key (`875876463`). Exit codes: 0 success, 1 failure, 2 usage error.
Works alongside the app; if the app's auto-switch is on, it re-applies its rules on the next
foreground change.

## Code layout

- `src-tauri/crates/keychron-hid` — the HID protocol (discovery, read and switch slots)
- `src-tauri/crates/kap` — the CLI
- `src-tauri/src` — the tray app: browser storage, rules, watcher, tray
- `src` — the UI; `dev/preview.html` previews it in a browser with a mocked backend

## Development

Requirements: Node 20+, Rust stable, WebView2 (preinstalled on Windows 11).

```powershell
npm install
npm run tauri dev
```

Live hardware tests (need the mouse connected and Launcher data in a browser):

```powershell
cd src-tauri; cargo test --workspace live_ -- --ignored --nocapture
```

## Releasing

1. One-time: add repository secrets
   - `TAURI_SIGNING_PRIVATE_KEY`: contents of the updater private key
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password (empty if none)
2. Bump `version` in `package.json` and `[workspace.package]` in `src-tauri/Cargo.toml`.
3. Commit, tag and push: `git tag v0.2.0; git push --tags`.

The `Release` workflow builds the NSIS installer, signs the update and publishes a GitHub
Release including `latest.json`, which installed copies poll for updates, plus `kap.exe`.

The updater only accepts builds signed with the matching private key. Keep it safe:
losing it means existing installs can no longer auto-update.
