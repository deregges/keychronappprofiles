use serde::{Deserialize, Serialize};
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Master switch for automatic switching.
    pub enabled: bool,
    /// Slot for apps without a rule; `None` leaves the profile as it is.
    pub default_slot: Option<u8>,
    pub rules: Vec<Rule>,
    /// Check GitHub Releases for updates on startup.
    pub auto_update: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: true, default_slot: Some(0), rules: vec![], auto_update: true }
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

    /// Slot to apply for this executable, or `None` to leave the profile unchanged.
    pub fn target_for(&self, exe: &str) -> Option<u8> {
        self.rules
            .iter()
            .find(|r| r.exe.eq_ignore_ascii_case(exe))
            .map(|r| r.slot)
            .or(self.default_slot)
    }
}
