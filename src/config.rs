//! Persisted settings. Stored OUTSIDE the source tree:
//! Windows: %LOCALAPPDATA%\REFLAY\config.json
//! Linux:   ~/.local/share/REFLAY/config.json
//! The API key lives only in that file. It is never logged, echoed in the
//! UI (password field), exported, or included in Debug output.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

use crate::stats::Mode;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Columns {
    pub star: bool,
    pub threat: bool,
    pub index: bool,
    pub fkdr: bool,
    pub finals: bool,
    pub wlr: bool,
    pub wins: bool,
    pub bblr: bool,
    pub beds: bool,
    pub kdr: bool,
    pub winstreak: bool,
    pub session: bool,
    pub network_level: bool,
}

impl Default for Columns {
    fn default() -> Self {
        Columns {
            star: true,
            threat: true,
            index: true,
            fkdr: true,
            finals: true,
            wlr: true,
            wins: true,
            bblr: true,
            beds: false,
            kdr: false,
            winstreak: true,
            session: true,
            network_level: false,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Hypixel API key. Local-only secret; redacted in Debug.
    pub api_key: String,
    pub own_ign: String,
    /// Empty = auto-detect from candidate paths.
    pub log_path: String,
    pub opacity: f32,
    pub mode: Mode,
    pub columns: Columns,
    pub sort_column: String,
    pub sort_descending: bool,
    /// Threat score (0-100) at/above which a row is highlighted.
    pub threat_threshold: f32,
    pub remove_final_dead: bool,
    pub clear_on_lobby: bool,
    pub mention_detection: bool,
    /// Lowercased player name -> tag text (e.g. "SNIPER", "FRIEND").
    pub custom_tags: HashMap<String, String>,
    /// Optional custom anti-sniper URL template. Empty = off.
    /// Placeholders: {{id}} dashed UUID, {{name}}, {{sources}}.
    pub antisniper_url: String,
    pub window_width: f32,
    pub window_height: f32,
    pub show_session_panel: bool,
    /// Keep the overlay above Minecraft. Default on (that's the point
    /// of an overlay); toggleable in the header/Settings. Missing in
    /// older config.json files -> serde default (true) applies.
    pub always_on_top: bool,
    /// Auto-hide when alt-tabbed away from Minecraft (and REFLAY
    /// itself); reappears when Minecraft is foreground again.
    /// Default on per user request; Settings checkbox turns it off.
    /// Missing in older config.json files -> serde default (true).
    pub hide_when_not_in_minecraft: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            api_key: String::new(),
            own_ign: "obfuscating".to_string(), // user IGN, editable in Settings
            log_path: String::new(),
            opacity: 0.88,
            mode: Mode::Overall,
            columns: Columns::default(),
            sort_column: "threat".to_string(),
            sort_descending: true,
            threat_threshold: 60.0,
            remove_final_dead: false,
            clear_on_lobby: true,
            mention_detection: true,
            custom_tags: HashMap::new(),
            antisniper_url: String::new(),
            window_width: 980.0,
            window_height: 520.0,
            show_session_panel: true,
            always_on_top: true,
            hide_when_not_in_minecraft: true,
        }
    }
}

/// Manual Debug so the API key can never leak into a log/panic message.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field(
                "api_key",
                &if self.api_key.is_empty() {
                    "<empty>"
                } else {
                    "<redacted>"
                },
            )
            .field("own_ign", &self.own_ign)
            .field("log_path", &self.log_path)
            .field("opacity", &self.opacity)
            .field("mode", &self.mode)
            .field("threat_threshold", &self.threat_threshold)
            .field("always_on_top", &self.always_on_top)
            .field("antisniper_url_set", &!self.antisniper_url.is_empty())
            .finish_non_exhaustive()
    }
}

/// Directory REFLAY keeps config/session/crash files in.
/// Windows: %LOCALAPPDATA%\REFLAY ; elsewhere dirs::data_local_dir()/REFLAY.
pub fn config_dir() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("REFLAY")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn session_path() -> PathBuf {
    config_dir().join("session.json")
}

impl Config {
    pub fn load() -> Config {
        let path = config_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("config dir: {e}"))?;
        let text = serde_json::to_string_pretty(self).map_err(|e| format!("config json: {e}"))?;
        // Write-then-rename so a crash mid-save cannot corrupt the file
        // (and the key inside it).
        let tmp = dir.join("config.json.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("config write: {e}"))?;
        std::fs::rename(&tmp, config_path()).map_err(|e| format!("config rename: {e}"))?;
        Ok(())
    }

    pub fn custom_tag_for(&self, name: &str) -> Option<&str> {
        self.custom_tags
            .get(&name.to_ascii_lowercase())
            .map(|s| s.as_str())
    }
}

/// Parse the settings-panel tag editor text: one `name=TAG` per line.
/// Blank lines and lines without '=' are ignored; names are lowercased.
pub fn parse_custom_tags(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some((name, tag)) = line.split_once('=') {
            let name = name.trim().to_ascii_lowercase();
            let tag = tag.trim().to_string();
            if !name.is_empty() && !tag.is_empty() {
                out.insert(name, tag);
            }
        }
    }
    out
}

pub fn format_custom_tags(tags: &HashMap<String, String>) -> String {
    let mut lines: Vec<String> = tags.iter().map(|(n, t)| format!("{n}={t}")).collect();
    lines.sort();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_key_redaction() {
        let mut cfg = Config::default();
        cfg.api_key = "super-secret-key-1234".to_string();
        cfg.own_ign = "refrased".to_string();
        cfg.always_on_top = false;
        cfg.hide_when_not_in_minecraft = false;
        cfg.custom_tags
            .insert("someone".to_string(), "SNIPER".to_string());

        // Debug output must never contain the key.
        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("super-secret-key-1234"), "key leaked: {dbg}");
        assert!(dbg.contains("<redacted>"));

        // JSON round-trip (this is the on-disk local file, key included
        // there by design so the user pastes it only once).
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.api_key, "super-secret-key-1234");
        assert_eq!(back.own_ign, "refrased");
        assert!(!back.always_on_top);
        assert!(!back.hide_when_not_in_minecraft);
        assert_eq!(back.custom_tag_for("SomeOne"), Some("SNIPER"));
        assert_eq!(back.custom_tag_for("nobody"), None);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let cfg: Config = serde_json::from_str(r#"{"own_ign":"abc"}"#).unwrap();
        assert_eq!(cfg.own_ign, "abc");
        assert!(cfg.api_key.is_empty());
        assert!(cfg.opacity > 0.0);
        // Old config.json without the newer fields defaults both on.
        assert!(cfg.always_on_top);
        assert!(cfg.hide_when_not_in_minecraft);
        assert_eq!(Config::default().own_ign, "obfuscating");
    }

    #[test]
    fn custom_tags_editor_parse_format() {
        let tags = parse_custom_tags("Steve=SNIPER\n\nalex = FRIEND\nno-equals-line\n=BAD\n");
        assert_eq!(tags.get("steve").map(|s| s.as_str()), Some("SNIPER"));
        assert_eq!(tags.get("alex").map(|s| s.as_str()), Some("FRIEND"));
        assert_eq!(tags.len(), 2);
        let text = format_custom_tags(&tags);
        assert_eq!(parse_custom_tags(&text), tags);
    }
}
