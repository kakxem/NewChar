use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub theme: ThemeConfig,
    pub chars: BTreeMap<String, Vec<String>>,
    /// Extra variants appended to existing keys (without replacing defaults).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub chars_add: BTreeMap<String, Vec<String>>,
    /// Specific variants removed from existing keys (without replacing the rest).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub chars_remove: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    /// How long (in ms) a key must be held before triggering the picker.
    pub hold_ms: u64,
    /// Delay (in ms) between synthetic Backspace and committing the replacement char.
    pub replace_delay_ms: u64,
    /// If true, keys with only a single variant (e.g. ? -> ¿) commit immediately on hold without showing a popup.
    pub auto_commit_single: bool,
    /// If true, `[chars]` entries merge on top of the built-in macOS-style defaults instead of replacing the whole table.
    pub inherit_default_chars: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PopupLayout {
    Horizontal,
    Numpad,
}

impl PopupLayout {
    pub fn uses_numpad(self, count: usize) -> bool {
        self == Self::Numpad && count <= 9
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub layout: PopupLayout,
    pub background: String,
    /// Override the background color's alpha without fading text or selection.
    pub background_opacity: Option<f64>,
    pub border: String,
    pub text: String,
    pub number: String,
    pub selected_background: String,
    pub selected_text: String,
    pub selected_number: String,
    pub font: String,
    pub font_size: f64,
    pub number_font_size: f64,
    pub border_radius: f64,
    /// Integer buffer scale (0 = auto from Wayland preferred_buffer_scale, 1/2/3 = forced).
    pub scale: i32,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            hold_ms: 280,
            replace_delay_ms: 12,
            auto_commit_single: false,
            inherit_default_chars: true,
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        // Ayu dark defaults matching kakxem's palette
        Self {
            layout: PopupLayout::Horizontal,
            background: "#0b0e14f5".into(),
            background_opacity: None,
            border: "#1f2430e6".into(),
            text: "#e6e1cf".into(),
            number: "#5c6773".into(),
            selected_background: "#ffb454".into(),
            selected_text: "#0b0e14".into(),
            selected_number: "#0b0e14cc".into(),
            font: "Sans".into(),
            font_size: 17.0,
            number_font_size: 9.0,
            border_radius: 10.0,
            scale: 0,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let mut chars = BTreeMap::new();
        let pairs: &[(&str, &[&str])] = &[
            ("a", &["á", "à", "ä", "â", "ã", "å", "æ", "ā"]),
            ("c", &["ç", "ć", "č"]),
            ("d", &["ð", "ď"]),
            ("e", &["é", "è", "ë", "ê", "ē", "ė", "ę"]),
            ("g", &["ğ", "ġ"]),
            ("i", &["í", "ì", "ï", "î", "ī", "į"]),
            ("l", &["ł", "ľ", "ĺ"]),
            ("n", &["ñ", "ń", "ň", "ņ"]),
            ("o", &["ó", "ò", "ö", "ô", "õ", "ø", "œ", "ō"]),
            ("r", &["ř", "ŕ"]),
            ("s", &["ß", "ś", "š", "ş"]),
            ("t", &["þ", "ť", "ț"]),
            ("u", &["ú", "ù", "ü", "û", "ū", "ů"]),
            ("y", &["ý", "ÿ"]),
            ("z", &["ž", "ź", "ż"]),
            ("?", &["¿"]),
            ("!", &["¡"]),
            ("-", &["—", "–", "•"]),
            ("$", &["€", "£", "¥", "¢"]),
        ];
        for (k, vs) in pairs {
            chars.insert(
                (*k).to_string(),
                vs.iter().map(|s| (*s).to_string()).collect(),
            );
        }
        Self {
            general: GeneralConfig::default(),
            theme: ThemeConfig::default(),
            chars,
            chars_add: BTreeMap::new(),
            chars_remove: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawConfig {
    general: GeneralConfig,
    theme: ThemeConfig,
    chars: BTreeMap<String, Vec<String>>,
    chars_add: BTreeMap<String, Vec<String>>,
    chars_remove: BTreeMap<String, Vec<String>>,
}

impl Config {
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("newchar").join("config.toml"))
    }

    pub fn from_toml(raw: &str) -> Result<Self, toml::de::Error> {
        let parsed: RawConfig = toml::from_str(raw)?;
        let mut chars = if parsed.general.inherit_default_chars {
            Config::default().chars
        } else {
            BTreeMap::new()
        };

        // 1. Per-key overrides (`key = []` disables the key)
        for (k, vs) in parsed.chars {
            if vs.is_empty() {
                chars.remove(&k);
            } else {
                chars.insert(k, vs);
            }
        }

        // 2. Append extra variants without losing existing ones
        for (k, add_vs) in &parsed.chars_add {
            let entry = chars.entry(k.clone()).or_default();
            for v in add_vs {
                if !entry.contains(v) {
                    entry.push(v.clone());
                }
            }
        }

        // 3. Remove specific variants without losing the rest
        for (k, rem_vs) in &parsed.chars_remove {
            if let Some(entry) = chars.get_mut(k) {
                entry.retain(|v| !rem_vs.contains(v));
                if entry.is_empty() {
                    chars.remove(k);
                }
            }
        }

        let mut cfg = Config {
            general: parsed.general,
            theme: parsed.theme,
            chars,
            chars_add: parsed.chars_add,
            chars_remove: parsed.chars_remove,
        };
        cfg.expand_uppercase_variants();
        Ok(cfg)
    }

    pub fn load(path_override: Option<&Path>) -> Self {
        let path = path_override
            .map(PathBuf::from)
            .or_else(Self::default_path);

        match path {
            Some(ref p) if p.exists() => match std::fs::read_to_string(p) {
                Ok(raw) => match Self::from_toml(&raw) {
                    Ok(parsed) => {
                        eprintln!("[newchar] Loaded config from {}", p.display());
                        parsed
                    }
                    Err(e) => {
                        eprintln!(
                            "[newchar] Warning: failed to parse {}: {e}. Using defaults.",
                            p.display()
                        );
                        let mut d = Config::default();
                        d.expand_uppercase_variants();
                        d
                    }
                },
                Err(e) => {
                    eprintln!(
                        "[newchar] Warning: failed to read {}: {e}. Using defaults.",
                        p.display()
                    );
                    let mut d = Config::default();
                    d.expand_uppercase_variants();
                    d
                }
            },
            _ => {
                let mut d = Config::default();
                d.expand_uppercase_variants();
                d
            }
        }
    }

    /// Automatically adds uppercase entries for any lowercase single-char key
    /// that does not already have an explicit uppercase entry.
    pub fn expand_uppercase_variants(&mut self) {
        let mut extra = Vec::new();
        for (k, vs) in &self.chars {
            let mut it = k.chars();
            if let (Some(ch), None) = (it.next(), it.next()) {
                if ch.is_lowercase() {
                    let upper_key: String = ch.to_uppercase().collect();
                    if !self.chars.contains_key(&upper_key) {
                        let upper_vs: Vec<String> =
                            vs.iter().map(|v| v.to_uppercase()).collect();
                        extra.push((upper_key, upper_vs));
                    }
                }
            }
        }
        for (k, vs) in extra {
            self.chars.insert(k, vs);
        }
    }

    pub fn variants_for(&self, ch: char) -> Option<&[String]> {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        self.chars
            .get(s)
            .filter(|v| !v.is_empty())
            .map(|v| v.as_slice())
    }

    pub fn hold_duration(&self) -> Duration {
        Duration::from_millis(self.general.hold_ms)
    }

    pub fn replace_delay(&self) -> Duration {
        Duration::from_millis(self.general.replace_delay_ms)
    }

    pub fn default_toml() -> String {
        toml::to_string_pretty(&Config::default()).expect("serialize default config")
    }
}

/// Parses `#RGB`, `#RRGGBB`, or `#RRGGBBAA` into normalized `(r, g, b, a)` floats in `0.0..=1.0`.
pub fn parse_hex_color(hex: &str) -> Option<(f64, f64, f64, f64)> {
    let s = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    match s.len() {
        3 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
            Some((r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0))
        }
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some((r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0))
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            let a = u8::from_str_radix(&s[6..8], 16).ok()?;
            Some((
                r as f64 / 255.0,
                g as f64 / 255.0,
                b as f64 / 255.0,
                a as f64 / 255.0,
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colors() {
        assert_eq!(parse_hex_color("#ffffff"), Some((1.0, 1.0, 1.0, 1.0)));
        assert_eq!(parse_hex_color("#000"), Some((0.0, 0.0, 0.0, 1.0)));
        let (r, g, b, a) = parse_hex_color("#ffb45480").unwrap();
        assert!((r - 1.0).abs() < 1e-6);
        assert!((g - 0xb4 as f64 / 255.0).abs() < 1e-6);
        assert!((b - 0x54 as f64 / 255.0).abs() < 1e-6);
        assert!((a - 0x80 as f64 / 255.0).abs() < 1e-6);
        assert_eq!(parse_hex_color("invalid"), None);
    }

    #[test]
    fn expands_uppercase_variants() {
        let mut cfg = Config::default();
        cfg.expand_uppercase_variants();
        assert_eq!(cfg.variants_for('n').unwrap()[0], "ñ");
        assert_eq!(cfg.variants_for('N').unwrap()[0], "Ñ");
        assert_eq!(cfg.variants_for('A').unwrap()[0], "Á");
        assert_eq!(cfg.variants_for('?').unwrap(), &["¿"]);
    }

    #[test]
    fn roundtrips_default_toml() {
        let raw = Config::default_toml();
        let parsed = Config::from_toml(&raw).expect("parse generated toml");
        assert_eq!(parsed.general.hold_ms, 280);
        assert_eq!(parsed.theme.selected_background, "#ffb454");
    }

    #[test]
    fn merges_add_remove_and_disable_on_defaults() {
        let raw = r#"
[chars]
d = []
z = ["ž"]

[chars_add]
s = ["¯\\_(ツ)_/¯"]

[chars_remove]
a = ["å", "æ", "ā"]
"#;
        let cfg = Config::from_toml(raw).unwrap();
        // Disabled key is removed
        assert!(cfg.variants_for('d').is_none());
        // Overridden key keeps only custom list
        assert_eq!(cfg.variants_for('z').unwrap(), &["ž"]);
        // Unmentioned defaults are preserved
        assert_eq!(cfg.variants_for('n').unwrap()[0], "ñ");
        // Added variant appended without removing existing defaults
        let s = cfg.variants_for('s').unwrap();
        assert!(s.contains(&"ß".to_string()));
        assert!(s.contains(&"¯\\_(ツ)_/¯".to_string()));
        // Removed variants are gone while keeping the rest
        let a = cfg.variants_for('a').unwrap();
        assert!(a.contains(&"á".to_string()));
        assert!(!a.contains(&"å".to_string()));
        assert!(!a.contains(&"æ".to_string()));
    }

    #[test]
    fn inherit_default_chars_false_starts_clean() {
        let raw = r#"
[general]
inherit_default_chars = false

[chars]
n = ["ñ"]
"#;
        let cfg = Config::from_toml(raw).unwrap();
        assert_eq!(cfg.variants_for('n').unwrap(), &["ñ"]);
        assert!(cfg.variants_for('a').is_none());
    }
}
