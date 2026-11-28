use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    /// Executable file name, matched case-insensitively (e.g. "Cyberpunk2077.exe").
    pub exe: String,
    /// Onboard profile slot (0-based).
    pub slot: u8,
    /// Full path, for display only.
    #[serde(default)]
    pub path: Option<String>,
}

/// Settings for one mouse, keyed in [`Config::devices`] by the Launcher's device key.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeviceConfig {
    /// Slot for apps without a rule; `None` leaves the profile as it is.
    pub default_slot: Option<u8>,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Master switch for automatic switching.
    pub enabled: bool,
    /// Check GitHub Releases for updates on startup.
    pub auto_update: bool,
    /// Per-mouse rules. Devices without an entry are never switched.
    pub devices: BTreeMap<String, DeviceConfig>,
    /// Extra browser folders to read Launcher profiles from (custom/portable installs).
    pub browser_dirs: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: true, auto_update: true, devices: BTreeMap::new(), browser_dirs: vec![] }
    }
}

impl Config {
    pub fn load(path: &PathBuf) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &PathBuf) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    /// Slot to apply on `device` for this executable, or `None` to leave it unchanged.
    pub fn target_for(&self, device: &str, exe: &str) -> Option<u8> {
        let d = self.devices.get(device)?;
        d.rules
            .iter()
            .find(|r| r.exe.eq_ignore_ascii_case(exe))
            .map(|r| r.slot)
            .or(d.default_slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_per_device() {
        let mut c = Config::default();
        c.devices.insert(
            "1".into(),
            DeviceConfig { default_slot: Some(0), rules: vec![Rule { exe: "Game.exe".into(), slot: 2, path: None }] },
        );
        c.devices.insert("2".into(), DeviceConfig { default_slot: None, rules: vec![] });
        assert_eq!(c.target_for("1", "game.EXE"), Some(2));
        assert_eq!(c.target_for("1", "other.exe"), Some(0));
        assert_eq!(c.target_for("2", "game.exe"), None);
        assert_eq!(c.target_for("3", "game.exe"), None, "unconfigured devices are left alone");
    }
}
