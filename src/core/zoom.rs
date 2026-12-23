#[cfg(not(test))]
use std::env;
#[cfg(not(test))]
use std::fs;
#[cfg(not(test))]
use std::path::PathBuf;
#[cfg(not(test))]
use std::process::{Command, Stdio};
#[cfg(not(test))]
use std::thread;

#[cfg(not(test))]
use crate::shared::path::binary_exists;

pub const MIN_ZOOM: i8 = -4;
pub const MAX_ZOOM: i8 = 6;
#[cfg(not(test))]
const DEFAULT_BASE_FONT_SIZE: f32 = 12.0;

pub fn clamp_zoom(level: i8) -> i8 {
    level.clamp(MIN_ZOOM, MAX_ZOOM)
}

pub fn zoom_percent(level: i8) -> u16 {
    (100 + i16::from(clamp_zoom(level)) * 10) as u16
}

/// Applies real terminal font zoom when running inside Alacritty (`alacritty msg config`) or
/// Kitty (`kitty @ set-font-size`), falling back gracefully to UI layout scaling on other terminals.
/// Returns a short label describing which zoom backend handled the change.
pub fn apply_terminal_zoom(level: i8) -> &'static str {
    let clamped = clamp_zoom(level);

    #[cfg(test)]
    {
        let _ = clamped;
        "UI scale"
    }

    #[cfg(not(test))]
    {
        if (env::var_os("ALACRITTY_SOCKET").is_some()
            || env::var_os("ALACRITTY_WINDOW_ID").is_some())
            && binary_exists("alacritty")
        {
            let win_id = env::var("ALACRITTY_WINDOW_ID").ok();
            let base = read_alacritty_base_font_size().unwrap_or(DEFAULT_BASE_FONT_SIZE);
            let target_size = (base + f32::from(clamped)).clamp(6.0, 36.0);
            thread::spawn(move || {
                let mut cmd = Command::new("alacritty");
                cmd.args(["msg", "config"]);
                if let Some(wid) = win_id {
                    cmd.args(["-w", &wid]);
                }
                if clamped == 0 {
                    cmd.arg("--reset");
                } else {
                    cmd.arg(format!("font.size={target_size:.1}"));
                }
                let _ = cmd
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            });
            return "Alacritty font";
        }

        if env::var_os("KITTY_WINDOW_ID").is_some() && binary_exists("kitty") {
            let arg = if clamped == 0 {
                "0".to_string()
            } else {
                let target = (DEFAULT_BASE_FONT_SIZE + f32::from(clamped)).clamp(6.0, 36.0);
                format!("{target:.1}")
            };
            thread::spawn(move || {
                let _ = Command::new("kitty")
                    .args(["@", "set-font-size", &arg])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            });
            return "Kitty font";
        }

        "UI scale"
    }
}

#[cfg(not(test))]
fn read_alacritty_base_font_size() -> Option<f32> {
    let home = env::var_os("HOME").map(PathBuf::from)?;
    let cfg_dir = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("alacritty");
    let raw = fs::read_to_string(cfg_dir.join("alacritty.toml")).ok()?;
    let mut in_font = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_font = t == "[font]";
            continue;
        }
        if in_font
            && let Some(rest) = t.strip_prefix("size")
            && let Some((_, val)) = rest.split_once('=')
        {
            let clean = val.split('#').next().unwrap_or("").trim();
            if let Ok(sz) = clean.parse::<f32>()
                && (6.0..=36.0).contains(&sz)
            {
                return Some(sz);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_zoom_level_and_computes_percentage() {
        assert_eq!(zoom_percent(0), 100);
        assert_eq!(zoom_percent(2), 120);
        assert_eq!(zoom_percent(-2), 80);
        assert_eq!(clamp_zoom(99), MAX_ZOOM);
        assert_eq!(clamp_zoom(-99), MIN_ZOOM);
    }
}
