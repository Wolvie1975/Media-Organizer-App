//! App settings: `~/.config/mediaorg/app.toml` (service address, token, theme).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub server: String,
    pub token: String,
    pub theme: ThemeChoice,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            server: "http://localhost:8740".into(),
            token: String::new(),
            theme: ThemeChoice::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
}

/// `$MEDIAORG_APP_CONFIG` (for development and testing), else
/// `~/.config/mediaorg/app.toml`.
fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MEDIAORG_APP_CONFIG") {
        return Some(PathBuf::from(p));
    }
    directories::ProjectDirs::from("", "", "mediaorg").map(|d| d.config_dir().join("app.toml"))
}

/// The saved config, or `None` on first launch.
pub fn load() -> Option<AppConfig> {
    let text = std::fs::read_to_string(path()?).ok()?;
    toml::from_str(&text).ok()
}

pub fn save(cfg: &AppConfig) -> Result<(), String> {
    let p = path().ok_or("no config folder on this system")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    let text = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| format!("writing {}: {e}", p.display()))?;
    // The token grants access to the library catalog; keep it private.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
