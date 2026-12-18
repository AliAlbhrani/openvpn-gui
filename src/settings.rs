use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowMode {
    #[default]
    Normal,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub window_mode: WindowMode,
    pub font_scale: u32,
    pub start_on_login: bool,
    pub tray_note_shown: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { window_mode: WindowMode::Normal, font_scale: 100, start_on_login: false, tray_note_shown: false }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        let mut s: Settings = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default();
        s.font_scale = s.font_scale.clamp(80, 150);
        s
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }
}

pub fn default_path() -> PathBuf {
    gtk::glib::user_config_dir().join("openvpn-gui").join("settings.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(&d.path().join("x.toml")), Settings::default());
    }

    #[test]
    fn corrupt_file_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.toml");
        std::fs::write(&p, "not = [toml").unwrap();
        assert_eq!(Settings::load(&p), Settings::default());
    }

    #[test]
    fn roundtrip() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("nested/dir/s.toml");
        let s = Settings { window_mode: WindowMode::Fullscreen, font_scale: 130, start_on_login: true, tray_note_shown: true };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn font_scale_clamped() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.toml");
        std::fs::write(&p, "font_scale = 400").unwrap();
        assert_eq!(Settings::load(&p).font_scale, 150);
        std::fs::write(&p, "font_scale = 10").unwrap();
        assert_eq!(Settings::load(&p).font_scale, 80);
    }
}
