use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::core::theme::ThemeId;
use crate::shared::icons::IconMode;

/// Persisted user configuration saved in `~/.config/nimodo/config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserConfig {
    pub theme: String,
    pub custom_theme_path: Option<PathBuf>,
    pub icon_mode: String,
    #[serde(default)]
    pub icon_theme_name: Option<String>,
    #[serde(default)]
    pub icon_theme_path: Option<PathBuf>,
    #[serde(default = "default_explorer_width")]
    pub explorer_width: u16,
    #[serde(default)]
    pub zoom_level: i8,
    #[serde(default)]
    pub terminal_zoom_level: i8,
    #[serde(default = "default_true")]
    pub error_lens: bool,
    #[serde(default = "default_true")]
    pub git_blame: bool,
    #[serde(default = "default_true")]
    pub lint_on_save: bool,
    #[serde(default)]
    pub format_on_save: bool,
    #[serde(default)]
    pub blockchain_mode: bool,
    #[serde(default)]
    pub installed_linters: Vec<String>,
}

fn default_true() -> bool {
    true
}

fn default_explorer_width() -> u16 {
    30
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            theme: "one-dark".to_string(),
            custom_theme_path: None,
            icon_mode: "nerd".to_string(),
            icon_theme_name: None,
            icon_theme_path: None,
            explorer_width: default_explorer_width(),
            zoom_level: 0,
            terminal_zoom_level: 0,
            error_lens: true,
            git_blame: true,
            lint_on_save: true,
            format_on_save: false,
            blockchain_mode: false,
            installed_linters: Vec::new(),
        }
    }
}

impl UserConfig {
    pub fn config_dir() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("nimodo")
    }

    pub fn legacy_config_dir() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("vcode")
    }

    pub fn extensions_dir() -> PathBuf {
        Self::config_dir().join("extensions")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.json")
    }

    pub fn tasks_db_path() -> PathBuf {
        Self::config_dir().join("tasks.db")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            return serde_json::from_str(&raw).unwrap_or_default();
        }
        // Seamless migration from legacy `~/.config/vcode/config.json` on first nimodo launch.
        let legacy = Self::legacy_config_dir().join("config.json");
        if let Ok(raw) = fs::read_to_string(&legacy) {
            return serde_json::from_str(&raw).unwrap_or_default();
        }
        Self::default()
    }

    pub fn save(&self) {
        #[cfg(test)]
        {
            let _ = self;
        }
        #[cfg(not(test))]
        {
            let dir = Self::config_dir();
            if fs::create_dir_all(&dir).is_err() {
                return;
            }
            if let Ok(json) = serde_json::to_string_pretty(self) {
                let _ = fs::write(Self::config_path(), json);
            }
        }
    }

    pub fn theme_id(&self) -> ThemeId {
        match self.theme.as_str() {
            "one-dark" => ThemeId::OneDarkPro,
            "one-dark-darker" => ThemeId::OneDarkProDarker,
            "tokyo-night" => ThemeId::TokyoNight,
            "dark-plus" => ThemeId::VsCodeDarkPlus,
            "catppuccin" => ThemeId::CatppuccinMocha,
            "dracula" => ThemeId::Dracula,
            "gruvbox" => ThemeId::GruvboxDark,
            _ => ThemeId::OneDarkPro,
        }
    }

    pub fn set_builtin_theme(&mut self, id: ThemeId) {
        self.theme = match id {
            ThemeId::OneDarkPro => "one-dark",
            ThemeId::OneDarkProDarker => "one-dark-darker",
            ThemeId::TokyoNight => "tokyo-night",
            ThemeId::VsCodeDarkPlus => "dark-plus",
            ThemeId::CatppuccinMocha => "catppuccin",
            ThemeId::Dracula => "dracula",
            ThemeId::GruvboxDark => "gruvbox",
        }
        .to_string();
        self.custom_theme_path = None;
        self.save();
    }

    pub fn icon_mode(&self) -> IconMode {
        match self.icon_mode.as_str() {
            "unicode" => IconMode::Unicode,
            "ascii" => IconMode::Ascii,
            _ => IconMode::Nerd,
        }
    }

    pub fn set_icon_mode(&mut self, mode: IconMode) {
        self.icon_mode = match mode {
            IconMode::Nerd => "nerd",
            IconMode::Unicode => "unicode",
            IconMode::Ascii => "ascii",
        }
        .to_string();
        self.save();
    }
}
