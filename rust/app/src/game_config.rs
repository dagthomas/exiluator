//! Reads the game's own configuration file (`main/src/host-files/GameConfig.ts`).

use std::path::PathBuf;

use crate::bus::Bus;
use crate::ipc_port;
use crate::keys;

#[derive(Default)]
pub struct GameConfig {
    wanted_path: Option<String>,
    /// The game's "show advanced item descriptions" key, when the file names one.
    pub show_mods_key: Option<String>,
}

fn default_path() -> Option<PathBuf> {
    let path = dirs::document_dir()?
        .join("My Games")
        .join("Path of Exile 2")
        .join("poe2_production_Config.ini");
    path.is_file().then_some(path)
}

impl GameConfig {
    /// Reads the file at `file_path`, or at the default location when it is empty. Does
    /// nothing when asked for the same path again.
    pub fn read_config(&mut self, file_path: &str, bus: &Bus) {
        if self.wanted_path.as_deref() == Some(file_path) {
            return;
        }
        self.wanted_path = Some(file_path.to_owned());

        let path = if file_path.is_empty() {
            match default_path() {
                Some(path) => path,
                None => {
                    bus.log(
                        "error [GameConfig] Failed to find game configuration file in the default location.",
                    );
                    return;
                }
            }
        } else {
            PathBuf::from(file_path)
        };

        match std::fs::read_to_string(&path) {
            Ok(contents) => {
                let value = ini_value(&contents, "ACTION_KEYS", "show_advanced_item_descriptions");
                self.show_mods_key = value.and_then(|value| parse_config_hotkey(&value, bus));
            }
            Err(_) => {
                bus.log("error [GameConfig] Failed to read game configuration file.");
            }
        }
    }
}

/// The value of `key` in `[section]` of an INI file.
fn ini_value(contents: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in contents.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_section = name.trim() == section;
        } else if in_section
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim().to_owned());
        }
    }
    None
}

/// Turns the game's `<key code> [<modifier number>]` into a shortcut such as `Alt + D`.
fn parse_config_hotkey(cfg_key: &str, bus: &Bus) -> Option<String> {
    if cfg_key.is_empty() {
        return None;
    }
    let mut parts = cfg_key.split(' ');
    let key_main = parts.next().unwrap_or_default();
    let key_mod = parts.next().filter(|part| !part.is_empty());

    let Some(key) = key_main.parse::<u16>().ok().and_then(keys::name_of) else {
        bus.log(&format!(
            "error [GameConfig] Failed to read key: {cfg_key}."
        ));
        return None;
    };
    let (ctrl, shift, alt) = match key_mod {
        None => (false, false, false),
        Some("1") => (false, true, false),
        Some("2") => (true, false, false),
        Some("3") => (false, false, true),
        Some(_) => {
            bus.log(&format!(
                "error [GameConfig] Failed to read modifier key: {cfg_key}."
            ));
            return None;
        }
    };
    ipc_port::hotkey_to_string(vec![key.to_owned()], Some(ctrl), Some(shift), Some(alt)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_key_from_its_section() {
        let ini = "\u{feff}[DISPLAY]\nvsync=true\n[ACTION_KEYS]\nshow_advanced_item_descriptions=18\nother=1\n";
        assert_eq!(
            ini_value(ini, "ACTION_KEYS", "show_advanced_item_descriptions").as_deref(),
            Some("18")
        );
        assert_eq!(ini_value(ini, "DISPLAY", "other"), None);
    }

    #[test]
    fn parses_hotkeys() {
        let bus = Bus::default();
        assert_eq!(parse_config_hotkey("18", &bus).as_deref(), Some("Alt"));
        assert_eq!(
            parse_config_hotkey("68 2", &bus).as_deref(),
            Some("Ctrl + D")
        );
        assert_eq!(parse_config_hotkey("68 9", &bus), None);
        assert_eq!(parse_config_hotkey("9999", &bus), None);
    }
}
