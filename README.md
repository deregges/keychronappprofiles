# Keychron App Profiles

A Windows tray app that switches your Keychron mouse's **onboard profile** based on the
foreground application. In-game: profile "cyberpunk2077". Back on the desktop: "main".

- Profiles (names, colors, slots) are read from the **Keychron Launcher's browser storage**
  (Brave, Chrome or Edge, whichever was used most recently). Rename or recolor them in the
  Launcher; this app picks the changes up on *Reload*.
- Attach apps to profiles in the UI; pick from running apps or browse for an `.exe`.
- Choose what happens for all other apps (a fallback profile, or leave unchanged).
- Lives in the tray; closing the window keeps it running. *Pause switching* is in the tray menu.
- Run-at-startup toggle (starts minimized to tray) and auto-update from GitHub Releases.

## How it talks to the mouse

Captured from `launcher.keychron.com` (WebHID). Vendor interface on usage page `0xFFC1`:

| Purpose            | Out report | Payload          | Reply                                   |
|--------------------|-----------:|------------------|-----------------------------------------|
| Switch profile     | `0xB5`     | `0e <slot> 03`   | (`0xB6 e4 00 0e` ack)                   |
| Read active profile| `0xB3`     | `06 00`          | `0xB4 06 <slot> 00 00 00 <dpi LE16> …`  |
| Device info        | `0xB5`     | `02 01`          | `0xB6 02 04 00 <vid LE16> <pid LE16> …` |

Short reports (`0xB5`) are 20 bytes, long reports (`0xB3`) 63 bytes. Tested via the
`3434:D028` receiver with a mouse reporting as `3434:D06F`.

## Development

Requirements: Node 20+, Rust stable, WebView2 (preinstalled on Windows 11).

```powershell
npm install
npm run tauri dev
```

Live hardware tests (need the mouse connected and Launcher data in a browser):

```powershell
cd src-tauri; cargo test live_ -- --ignored --nocapture
```

## Releasing

1. One-time: add repository secrets
   - `TAURI_SIGNING_PRIVATE_KEY`: contents of the updater private key
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password (empty if none)
2. Bump `version` in `package.json` and `src-tauri/Cargo.toml`.
3. Commit, tag and push: `git tag v0.2.0; git push --tags`.

The `Release` workflow builds the NSIS installer, signs the update and publishes a GitHub
Release including `latest.json`, which installed copies poll for updates.

The updater only accepts builds signed with the matching private key. Keep it safe:
losing it means existing installs can no longer auto-update.
