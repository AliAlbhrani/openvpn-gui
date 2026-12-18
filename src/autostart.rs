use std::path::{Path, PathBuf};

use crate::consts::APP_ID;

pub fn set(dir: &Path, enabled: bool, exec: &Path) -> std::io::Result<()> {
    let file = dir.join(format!("{APP_ID}.desktop"));
    if !enabled {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        };
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        file,
        format!(
            "[Desktop Entry]\nType=Application\nName=OpenVPN 3\nExec=\"{}\" --hidden\nX-GNOME-Autostart-enabled=true\n",
            exec.display()
        ),
    )
}

pub fn default_dir() -> PathBuf {
    gtk::glib::user_config_dir().join("autostart")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(d: &Path) -> PathBuf {
        d.join(format!("{APP_ID}.desktop"))
    }

    #[test]
    fn enable_writes_entry() {
        let d = tempfile::tempdir().unwrap();
        set(d.path(), true, Path::new("/home/u/.local/bin/openvpn-gui")).unwrap();
        let s = std::fs::read_to_string(entry(d.path())).unwrap();
        assert!(s.contains("Exec=\"/home/u/.local/bin/openvpn-gui\" --hidden"), "{s}");
        assert!(s.contains("Type=Application"));
    }

    #[test]
    fn disable_removes_entry() {
        let d = tempfile::tempdir().unwrap();
        let p = Path::new("/x/openvpn-gui");
        set(d.path(), true, p).unwrap();
        set(d.path(), false, p).unwrap();
        assert!(!entry(d.path()).exists());
    }

    #[test]
    fn disable_when_absent_is_ok() {
        let d = tempfile::tempdir().unwrap();
        assert!(set(d.path(), false, Path::new("/x/openvpn-gui")).is_ok());
    }
}
