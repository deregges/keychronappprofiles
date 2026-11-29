# Keychron App Profiles

A Windows tray app that switches your Keychron mouse's **onboard profile** to match the app
you're using: your gaming profile while the game is in front, your desktop profile everywhere
else. It uses the profiles you've already set up in the Keychron Launcher, so there's nothing
to configure twice.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/main-dark.png">
  <img alt="Main window: one card per onboard profile with the apps attached to it" src="docs/screenshots/main-light.png" width="820">
</picture>

- **Attach apps to profiles**: pick a running app or browse for an `.exe`.
- **A fallback for everything else**: one profile for all other apps, or leave the mouse alone.
- **Names and colors from the Keychron Launcher**, found in whichever Chromium browser you use it in.
- **Live status**: active profile, DPI, polling rate and battery.
- **Several mice**: each with its own rules, like in the Launcher.
- **Tray app**: runs at startup if you like, and updates itself from GitHub Releases.
- **Command line**: `kap.exe` lists mice and switches profiles by hand.

## Installation

1. Download **`Keychron.App.Profiles_<version>_x64-setup.exe`** from the
   [latest release](https://github.com/deregges/keychronappprofiles/releases/latest).
2. Run it. It installs for your user only; no administrator rights needed.

   The installer isn't code-signed, so Windows SmartScreen may say *"Windows protected your
   PC"*. Select **More info**, then **Run anyway**.
3. Optional but recommended: open the [Keychron Launcher](https://launcher.keychron.com) once
   in a Chromium-based browser (Chrome, Edge, Brave, Vivaldi, Opera, …) with your mouse
   connected. That's where the app reads your profile names and colors from. Without it,
   profiles are shown as "Slot 1" to "Slot 5", and switching works just the same.

**Updates** are offered in the app's footer (checked on startup, if enabled) and install with
one click. **Uninstall** from Windows Settings → Apps.

**Requirements:** Windows 10 or 11 and a Keychron mouse that works with the Keychron Launcher,
connected by receiver or cable. So far tested with one mouse (`3434:D06F`) on the Keychron
Ultra-Link 8K receiver; other models using the same protocol should work.

## Usage

### Attach apps to profiles

Each card is one onboard profile of your mouse, with the name and color from the Launcher.

- **+ Attach app** opens a list of apps with an open window. Pick one, or **Browse for .exe…**
  for an app that isn't running. An app belongs to one profile at a time; attaching it
  elsewhere moves it.
- **×** on an app removes it again.
- **Other apps** (bottom left) is the profile for every app without a rule. *Leave unchanged*
  makes the app only switch for attached apps.
- **Apply** switches the mouse to that profile right now.
- **Auto-switch** (top right) turns automatic switching on and off.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/picker-dark.png">
  <img alt="Attach app dialog listing running apps" src="docs/screenshots/picker-light.png" width="820">
</picture>

The status line shows the foreground app and the profile applied for it, and the pill at the
top shows what the mouse reports: active profile, DPI, polling rate and battery.

### Tray

Closing the window keeps the app running in the tray. Left-click the tray icon to open the
window. Right-click it for **Open**, **Pause switching** and **Quit**.

The icon shows a dot in the active profile's color and a battery gauge along its left edge
(amber at 30% and below, red at 15% and below). The tooltip names the active profile and the
battery level. The battery is read once a minute.

### Startup and updates

In the footer: **Run at startup** starts the app minimized to the tray when you sign in,
**Check on startup** looks for a new version each time it starts, and **Check for updates**
looks right away.

### Several mice

With more than one mouse (connected now, or known to the Launcher), a switcher appears at the
top. Each mouse has its own attached apps and fallback. A mouse you haven't set anything up
for is left alone.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/devices-dark.png">
  <img alt="Device switcher with three mice" src="docs/screenshots/devices-light.png" width="820">
</picture>

### Where profile names come from

The footer shows which browser the names were read from. Select it to see every place they
were found, search again, or add a folder yourself, for a portable browser or a custom
profile folder the search doesn't find.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/browsers-dark.png">
  <img alt="Browser folders dialog" src="docs/screenshots/browsers-light.png" width="820">
</picture>

Renamed or recolored a profile in the Launcher? Select **Reload**.

### Good to know

- The app **switches** profiles; it doesn't change them. DPI, buttons and polling rates are
  still edited in the Keychron Launcher.
- Profiles **hidden in the Launcher** can't be switched to; the mouse refuses them. Un-hide
  the profile in the Launcher, then select **Reload**.
- The app and the Launcher can run at the same time.
- Settings are stored in `%APPDATA%\dev.eckes.keychron-app-profiles\config.json`.

## Command line

`kap.exe` is attached to each [release](https://github.com/deregges/keychronappprofiles/releases/latest).
It talks to the mouse directly, without the browser data or the app's rules, so profiles are
numbered slots.

```console
> kap devices
 #  DEVICE     KEY        ACTIVE     DPI  POLL      BATT  LINK
 1  3434:D06F  875876463  slot 1   20000  8000 Hz    66%  receiver (Keychron Ultra-Link 8K)

> kap profiles
3434:D06F via receiver (Keychron Ultra-Link 8K), battery 66%
* slot 1  active, 20000 DPI, 8000 Hz
  slot 2
  slot 3
  slot 4
  slot 5

> kap switch 2 -n 4
3434:D06F now on slot 2 (8000 DPI, 500 Hz)
```

| Command | What it does |
|---|---|
| `kap devices` | Connected mice with active slot, DPI, polling rate, battery and connection |
| `kap profiles [-d DEVICE]` | A mouse's slots, the active one marked |
| `kap switch SLOT [-d DEVICE] [-n N]` | Switch to `SLOT` (1-based) and read it back |

- `-d` picks a mouse when more than one is connected: its number from `kap devices`, the
  product ID (`D06F`), `3434:D06F`, or the key (`875876463`).
- `-n` is how many profiles are in use in the Launcher (up to the last one not hidden;
  default 5). The mouse refuses slots beyond it.
- Exit codes: `0` success, `1` failure, `2` usage error.

If the app's auto-switch is on, it applies its rules again on the next foreground change.

## Troubleshooting

| Problem | Try |
|---|---|
| "No Keychron mouse found" | Move the mouse to wake it, check the receiver or cable, then **Reload**. |
| A profile never sticks | It's probably hidden in the Launcher. Un-hide it there, then **Reload**. |
| Profiles show as "Slot 1–5" | Open the Launcher once with the mouse connected, then **Reload**. If your browser keeps its data somewhere unusual, add it under **Browser folders…**. |
| The tray icon vanishes when hovered | The app was ended without **Quit** (e.g. Task Manager); Windows cleans up the leftover icon. |

## How it works

### Talking to the mouse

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
`04` 4000 Hz, `05` 8000 Hz (all confirmed; there is no 250 Hz code). Other codes are shown
raw. The battery byte is the whole mouse's charge in percent. Short reports (`0xB5`) are
20 bytes, long reports (`0xB3`) 63 bytes.

**Which mouse gets the command.** Every Keychron interface on that usage page is first asked
for its device info. The reply names the mouse behind it (`VID<<16 | PID`, e.g. `875876463`
for `3434:D06F`), which is also the key the Launcher stores profiles under. Commands only go
to interfaces that answered that query, so other Keychron hardware never receives them. A
mouse reachable by cable and receiver at once is switched once, through the cable.

### Finding the Launcher's profile names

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

## Development

Requirements: Node 20+, Rust stable, WebView2 (preinstalled on Windows 11).

```powershell
npm install
npm run tauri dev
```

The UI can also be previewed in a browser with a mocked backend: run `npm run dev` and open
`http://localhost:1420/dev/preview.html` (options are listed in `dev/mock.ts`). The
screenshots above are taken from it.

Live hardware tests (need the mouse connected and Launcher data in a browser):

```powershell
cd src-tauri; cargo test --workspace live_ -- --ignored --nocapture
```

Code layout:

- `src-tauri/crates/keychron-hid` — the HID protocol (discovery, read and switch slots)
- `src-tauri/crates/kap` — the CLI
- `src-tauri/src` — the tray app: browser storage, rules, watcher, tray
- `src` — the UI
- `tools` — protocol research: WebHID logger for the Launcher, Python helpers

### Releasing

1. One-time: add repository secrets
   - `TAURI_SIGNING_PRIVATE_KEY`: contents of the updater private key
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password (empty if none)
2. Bump `version` in `package.json` and `[workspace.package]` in `src-tauri/Cargo.toml`.
3. Commit, tag and push: `git tag v0.2.0; git push --tags`.

The `Release` workflow builds the NSIS installer, signs the update and publishes a GitHub
Release including `latest.json`, which installed copies poll for updates, plus `kap.exe`.

The updater only accepts builds signed with the matching private key. Keep it safe:
losing it means existing installs can no longer auto-update.
