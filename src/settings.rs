//! The settings of the plugin, kept in its data folder.

use std::path::Path;

use serde::{Deserialize, Serialize};

const FILE: &str = "settings.json";

/// The sizes of history offered.
pub const HISTORIES: [usize; 4] = [1_000, 5_000, 10_000, 50_000];
/// The sizes of text offered.
pub const SIZES: [u16; 9] = [10, 11, 12, 13, 14, 15, 16, 18, 20];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The shell to start (empty: the user's).
    pub shell: String,
    /// The family of the font (empty: the editor's).
    pub font: String,
    /// The size of the text (0: the usual one).
    pub font_size: u16,
    /// How many lines of history a terminal keeps.
    pub history: usize,
    /// Says when a long command ends out of view.
    pub notify: bool,
    /// Asks before a script that looks dangerous is run from the script
    /// editor.
    pub scratch_guard: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            shell: String::new(),
            font: String::new(),
            font_size: 0,
            history: crate::session::SCROLLBACK,
            notify: true,
            scratch_guard: true,
        }
    }
}

impl Settings {
    /// The settings kept in `dir`, the usual ones when there are none.
    pub fn load(dir: &Path) -> Self {
        let mut settings: Settings = std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        // A file edited by hand stays within reason.
        settings.history = settings.history.clamp(100, 200_000);
        if settings.font_size != 0 {
            settings.font_size = settings.font_size.clamp(8, 32);
        }
        settings
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(dir.join(FILE), text)
    }

    pub fn shell(&self) -> Option<&str> {
        Some(self.shell.trim()).filter(|s| !s.is_empty())
    }

    pub fn font(&self) -> Option<String> {
        Some(self.font.trim().to_string()).filter(|s| !s.is_empty())
    }

    pub fn font_size(&self) -> Option<u16> {
        Some(self.font_size).filter(|s| *s > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_kept_and_a_bad_file_gives_the_usual_ones() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()), Settings::default());
        let mine = Settings {
            shell: " /bin/zsh ".into(),
            font: "Fira Code".into(),
            font_size: 15,
            history: 10_000,
            notify: false,
            scratch_guard: false,
        };
        mine.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()), mine);
        assert_eq!(mine.shell(), Some("/bin/zsh"));
        std::fs::write(
            dir.path().join(FILE),
            r#"{"history": 9999999, "font_size": 99}"#,
        )
        .unwrap();
        let clamped = Settings::load(dir.path());
        assert_eq!((clamped.history, clamped.font_size), (200_000, 32));
        assert!(clamped.notify && clamped.shell().is_none() && clamped.font().is_none());
        std::fs::write(dir.path().join(FILE), "not json").unwrap();
        assert_eq!(Settings::load(dir.path()), Settings::default());
    }
}
