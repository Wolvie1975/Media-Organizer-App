//! Bootstrap config (`/etc/mediaorg/config.toml`, read-only to the service)
//! and the service-writable settings file (`<data_dir>/settings.toml`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use mediaorg_api::Settings;
use serde::Deserialize;

pub const DEFAULT_CONFIG: &str = "/etc/mediaorg/config.toml";

#[derive(Debug, Clone, Deserialize)]
pub struct Bootstrap {
    pub api: ApiConfig,
    /// Catalog, settings, posters and reports. Default `/var/lib/mediaorg`.
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiConfig {
    #[serde(default = "default_listen")]
    pub listen: String,
    pub token: String,
}

fn default_data_dir() -> PathBuf {
    PathBuf::from("/var/lib/mediaorg")
}

fn default_listen() -> String {
    "127.0.0.1:8740".into()
}

impl Bootstrap {
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let b: Bootstrap =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        anyhow::ensure!(
            b.api.token.len() >= 16,
            "api.token in {} is missing or too short",
            path.display()
        );
        Ok(b)
    }

    pub fn catalog_path(&self) -> PathBuf {
        self.data_dir.join("catalog.db")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.toml")
    }
}

/// Load settings; a missing file gives defaults (written on first save).
pub fn load_settings(path: &Path) -> Result<Settings> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("parsing {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Write settings atomically (temporary file, then rename).
pub fn save_settings(path: &Path, settings: &Settings) -> Result<()> {
    let text = format!(
        "# Media Organizer service settings. Edited from the app's Settings screen.\n\n{}",
        toml::to_string_pretty(settings)?
    );
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}
